//! Native desktop adapter. The retained scene and renderer do not depend on this module.

use std::{error::Error, fmt, num::NonZeroU32};

use softbuffer::Context;
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop, OwnedDisplayHandle},
    keyboard::{Key as NativeKey, ModifiersState, NamedKey},
    window::{Window, WindowId},
};

use crate::{
    WindowOptions,
    damage::DamageJournal,
    input::{Input, InputState, Key, Phase, PointerButton},
    layout::{LayoutError, MeasuredLayout, Scale},
    raster::{Canvas, ExtentPx, Pixel, RasterError, Rgb},
    scene::{FocusDirection, PointPx, RectPx, Rgba, Scene, SceneError},
};

use crate::widgets::{TextPainter, WidgetError, WidgetEvent, WidgetMessage, Widgets};

mod chooser;
mod delivery;
mod direct_cache;

mod event_loop;
#[cfg(all(feature = "perf-tools", target_os = "macos"))]
mod footprint;
mod native_surface;
use native_surface::NativeSurface;
mod presentation;
mod ui_sender;
pub use ui_sender::{UiEvent, UiSendError, UiSender, run_interactive_windows_with_messages};
mod window_input;

mod services;
pub use services::{
    Capabilities, DesktopAccess, DesktopError, DesktopEvent, DialogId, FileChoice, FileDialog,
    FileDialogMode, FileEvent, FileFilter, ScreenColorChoice,
};

mod text_input;

#[cfg(any(all(target_os = "linux", target_env = "gnu"), target_os = "macos"))]
mod native_widget_frame;
#[cfg(any(all(target_os = "linux", target_env = "gnu"), target_os = "macos"))]
#[doc(hidden)]
pub use native_widget_frame::NativeWidgetFrame;

#[cfg(any(all(target_os = "linux", target_env = "gnu"), target_os = "macos"))]
#[doc(hidden)]
pub use native_widget_frame::{NativeDesktopHost, NativeInitialFrames};

#[cfg(feature = "perf-tools")]
#[doc(hidden)]
pub mod pan_v1;

fn tick_widgets(
    widgets: &mut Widgets,
    scene: &mut Scene,
    scale: f64,
    now: std::time::Instant,
    visible: bool,
    input: &InputState,
) -> (Option<std::time::Instant>, bool) {
    let (tooltip, tip_dirty) = widgets.tooltip_tick(scene, scale, now, visible && input.focused());
    let (toast, toast_dirty) =
        widgets.toast_tick(scene, scale, now, visible, input.focused(), input.pointer());
    let spin = widgets.animate_spinners(scene, now, visible);
    let deadline = tooltip
        .into_iter()
        .chain(toast)
        .chain(spin.map(|(deadline, _)| deadline))
        .min();
    (
        deadline,
        tip_dirty || toast_dirty || spin.is_some_and(|(_, changed)| changed),
    )
}

/// Owns one retained scene. Window dimensions are logical; arranged scene bounds are physical.
pub struct SceneWindow {
    pub options: WindowOptions,
    pub scene: Scene,
    /// All leaves must belong to `scene` at window creation. Removing a leaf
    /// later leaves an empty slot in the already-measured layout.
    pub layout: Option<MeasuredLayout>,
    pub background: Rgb,
}

impl SceneWindow {
    fn validate_layout(&self) -> Result<(), SceneError> {
        if let Some(layout) = &self.layout
            && let Some(node) = layout
                .leaf_nodes()
                .find(|&node| !self.scene.contains_node(node))
        {
            return Err(SceneError::UnknownNode { node });
        }
        Ok(())
    }
}

pub struct WidgetWindow {
    pub view: SceneWindow,
    pub widgets: Widgets,
}

impl WidgetWindow {
    /// Check initial scene membership and measured geometry ownership without
    /// opening a native window. Runners perform the same check on startup.
    /// Use [`Widgets::bind_managed`] for ordinary input-role checks at binding.
    pub fn validate(&self) -> Result<(), WidgetError> {
        self.widgets.verify_nodes(&self.view.scene)?;
        self.view.validate_layout().map_err(WidgetError::Scene)?;
        self.widgets
            .validate_layout_owners(&self.view.scene, self.view.layout.as_ref())
    }
}

#[derive(Debug)]
pub enum SceneAppError {
    NoWindows,
    WindowSizeZero {
        index: usize,
    },
    EventLoop(Box<dyn Error>),
    OpenWindow(Box<dyn Error>),
    Surface(Box<dyn Error>),
    FrameAllocation,
    Raster(RasterError),
    Layout(LayoutError),
    Scene(SceneError),
    Widget(WidgetError),
    #[cfg(feature = "perf-tools")]
    Benchmark(String),
    Desktop(DesktopError),
}

impl fmt::Display for SceneAppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl Error for SceneAppError {}

/// Presents each scene in a native window until all windows have been closed.
/// Call once, from the main thread. An optional measured layout is reapplied on resize/DPI change.
pub fn run_scene_windows(windows: Vec<SceneWindow>) -> Result<(), SceneAppError> {
    for window in &windows {
        window.validate_layout().map_err(SceneAppError::Scene)?;
    }
    App::new(windows.into_iter().map(Panel::from).collect()).run()
}

/// Runs managed windows with a **control-only** callback. Text edits, list
/// activation, canvas picks and dialog outcomes are not delivered here.
/// For ordinary apps use [`run_interactive_windows`].
pub fn run_widget_windows(
    windows: Vec<WidgetWindow>,
    on_event: impl FnMut(WidgetEvent) + 'static,
) -> Result<(), SceneAppError> {
    run_interactive_windows(windows, delivery::control_only(on_event))
}

/// Dispatches typed widget events with local access to the originating window's retained model.
/// This runner does not provide system clipboard, file chooser or drop callbacks;
/// use [`run_desktop_windows`] for those services.
pub fn run_interactive_windows(
    windows: Vec<WidgetWindow>,
    on_event: impl FnMut(WidgetMessage, &mut Scene, &mut Widgets) -> Result<(), WidgetError> + 'static,
) -> Result<(), SceneAppError> {
    let mut app = App::new(widget_panels(windows)?);
    app.widget_events = Some(Box::new(on_event));
    app.run()
}

/// Runs interactive windows with a clipboard owner, parented file dialogs and native file drops.
/// Initial windows share this callback; each invocation borrows the originating
/// window's scene and widgets, and a later opened window has its own callback.
pub fn run_desktop_windows(
    windows: Vec<WidgetWindow>,
    on_event: impl FnMut(
        DesktopEvent,
        &mut Scene,
        &mut Widgets,
        &mut DesktopAccess<'_>,
    ) -> Result<(), DesktopError>
    + 'static,
) -> Result<(), SceneAppError> {
    let mut app = App::new(widget_panels(windows)?);
    app.desktop_events = Some(Box::new(on_event));
    app.run()
}

fn widget_panels(windows: Vec<WidgetWindow>) -> Result<Vec<Panel>, SceneAppError> {
    windows
        .into_iter()
        .map(widget_panel)
        .collect::<Result<_, _>>()
        .map_err(SceneAppError::Widget)
}

fn widget_panel(window: WidgetWindow) -> Result<Panel, WidgetError> {
    window.validate()?;
    Ok(Panel::from_verified_widget(window))
}

#[cfg(any(target_os = "macos", all(target_os = "linux", target_env = "gnu")))]
fn widget_parts(window: WidgetWindow) -> Result<(SceneWindow, WidgetPanel), WidgetError> {
    window.validate()?;
    Ok(verified_widget_parts(window))
}

fn verified_widget_parts(mut window: WidgetWindow) -> (SceneWindow, WidgetPanel) {
    window.widgets.attach_layout(window.view.layout.as_ref());
    (
        window.view,
        WidgetPanel {
            widgets: window.widgets,
            text: None,
            pending: None,
            occluded: false,
            ime: text_input::BasicIme::default(),
            cut: None,
        },
    )
}

fn validate_window_options<'a>(
    mut windows: impl ExactSizeIterator<Item = &'a WindowOptions>,
) -> Result<(), SceneAppError> {
    if windows.len() == 0 {
        return Err(SceneAppError::NoWindows);
    }
    if let Some(index) = windows.position(|options| options.width == 0 || options.height == 0) {
        return Err(SceneAppError::WindowSizeZero { index });
    }
    Ok(())
}

impl App {
    fn new(panels: Vec<Panel>) -> Self {
        Self {
            panels,
            error: None,
            widget_events: None,
            ui_events: None,
            desktop_events: None,
            clipboard: None,
            #[cfg(target_os = "macos")]
            screen_sampler: None,
            #[cfg(target_os = "linux")]
            wayland: None,
            event_proxy: None,
        }
    }

    fn run(mut self) -> Result<(), SceneAppError> {
        validate_window_options(self.panels.iter().map(|panel| &panel.model.options))?;
        let event_loop = EventLoop::<NativeEvent>::with_user_event()
            .build()
            .map_err(|error| SceneAppError::EventLoop(Box::new(error)))?;
        {
            self.event_proxy = Some(event_loop.create_proxy());
        }
        event_loop
            .run_app(&mut self)
            .map_err(|error| SceneAppError::EventLoop(Box::new(error)))?;
        self.error.map_or(Ok(()), Err)
    }
}

struct App {
    panels: Vec<Panel>,
    error: Option<SceneAppError>,
    widget_events: Option<Box<WidgetCallback>>,
    ui_events: Option<Box<ui_sender::Callback>>,
    desktop_events: Option<Box<DesktopCallback>>,
    clipboard: Option<arboard::Clipboard>,
    #[cfg(target_os = "macos")]
    screen_sampler: Option<services::screen_color::macos::Active>,
    #[cfg(target_os = "linux")]
    wayland: Option<services::wayland::WaylandServices>,
    event_proxy: Option<winit::event_loop::EventLoopProxy<NativeEvent>>,
}

enum NativeEvent {
    UiMessage(ui_sender::Envelope),
    Accessibility(accesskit_winit::Event),
    PollFilePicker(WindowId),
    #[cfg(target_os = "macos")]
    ScreenColorComplete(WindowId, DialogId, ScreenColorChoice),
}

impl From<accesskit_winit::Event> for NativeEvent {
    fn from(event: accesskit_winit::Event) -> Self {
        Self::Accessibility(event)
    }
}

type WidgetCallback = dyn FnMut(WidgetMessage, &mut Scene, &mut Widgets) -> Result<(), WidgetError>;

type DesktopCallback = dyn FnMut(
    DesktopEvent,
    &mut Scene,
    &mut Widgets,
    &mut DesktopAccess<'_>,
) -> Result<(), DesktopError>;

struct Panel {
    model: SceneWindow,
    ax: Option<accesskit_winit::Adapter>,
    ax_dirty: bool,
    // A native worker may own a separate lease after we drop this result receiver.
    file_picker: Option<chooser::FilePicker>,
    native: Option<NativeSurface>,
    extent: Option<ExtentPx>,
    arrangement: Option<(ExtentPx, Scale)>,
    pixels: Vec<Pixel>,
    direct_cache: direct_cache::DirectCache,
    painted_scale: Option<f64>,
    #[cfg(target_os = "macos")]
    raster_idle_at: Option<std::time::Instant>,
    damage: DamageJournal,
    input: InputState,
    modifiers: ModifiersState,
    widgets: Option<WidgetPanel>,
    ui_inbox: Option<ui_sender::Inbox>,
    file_event: Option<FileEvent>,
    desktop_events: Option<Box<DesktopCallback>>,
    #[cfg(feature = "perf-tools")]
    benchmark: Option<pan_v1::Benchmark>,
}

struct WidgetPanel {
    widgets: Widgets,
    text: Option<TextPainter>,
    pending: Option<WidgetMessage>,
    occluded: bool,
    ime: text_input::BasicIme,
    cut: Option<services::clipboard_cut::DeferredCut>,
}

impl From<SceneWindow> for Panel {
    fn from(model: SceneWindow) -> Self {
        Self {
            model,
            ax: None,
            ax_dirty: false,
            file_picker: None,
            native: None,
            extent: None,
            arrangement: None,
            pixels: Vec::new(),
            direct_cache: direct_cache::DirectCache::default(),
            painted_scale: None,
            #[cfg(target_os = "macos")]
            raster_idle_at: None,
            damage: DamageJournal::default(),
            input: InputState::default(),
            modifiers: ModifiersState::empty(),
            #[cfg(feature = "perf-tools")]
            benchmark: None,
            widgets: None,
            ui_inbox: None,
            file_event: None,
            desktop_events: None,
        }
    }
}

impl Panel {
    // Initial windows and children acquire the same presentation state only
    // after their widget bindings have been checked.
    fn from_verified_widget(window: WidgetWindow) -> Self {
        let (model, widgets) = verified_widget_parts(window);
        let mut panel = Self::from(model);
        panel.widgets = Some(widgets);
        panel
    }

    fn deliver_desktop(
        &mut self,
        event_loop: &ActiveEventLoop,
        callback: &mut DesktopCallback,
        complete: Option<DesktopEvent>,
        clipboard: &mut Option<arboard::Clipboard>,
        screen_color: services::screen_color::ScreenAccess,
        #[cfg(target_os = "linux")] wayland: Option<&mut services::wayland::WaylandServices>,
    ) -> Result<services::DesktopReply, SceneAppError> {
        if complete.is_none()
            && self.file_event.is_none()
            && !self
                .widgets
                .as_ref()
                .is_some_and(WidgetPanel::has_desktop_event)
        {
            return Ok(services::DesktopReply::default());
        }
        let window = self.native.as_ref().expect("live panel").window();
        let capabilities = Capabilities::for_window(window);
        let mut system_clipboard = services::SystemClipboard(clipboard);
        let clipboard: services::Selection<'_> = &mut system_clipboard;
        #[cfg(target_os = "linux")]
        let (capabilities, mut selection) =
            if let Some(wayland) = wayland.filter(|service| service.supports(window.id())) {
                (
                    Capabilities {
                        text_clipboard: true,
                        file_drop: true,
                        file_dialog_options: capabilities.file_dialog_options,
                    },
                    Some(services::WaylandClipboard(wayland, window.id())),
                )
            } else {
                (capabilities, None)
            };
        #[cfg(target_os = "linux")]
        let clipboard = selection
            .as_mut()
            .map_or(clipboard, |service| service as services::Selection<'_>);
        let mut access = DesktopAccess {
            capabilities,
            clipboard: Some(clipboard),
            dialog: None,
            new_window: None,
            screen_color,
            can_request: true,
        };
        if complete.is_some() {
            let focused = window.has_focus();
            self.apply_input(Input::WindowFocused { focused })?;
        }
        let dispatched = self.dispatch_desktop(callback, &mut access, complete)?;
        if let Some((id, request)) = access.dialog.take() {
            self.start_file_picker(id, request, |panel, id, request| {
                let window = panel.native.as_ref().expect("live parent").window();
                chooser::FilePicker::new(id, request, window, event_loop.owned_display_handle())
            })?;
        }
        if dispatched && self.frame_pending() {
            self.native
                .as_ref()
                .expect("live panel")
                .window()
                .request_redraw();
        }
        Ok(services::DesktopReply {
            window: access.new_window,
            sample: access.screen_color.request,
        })
    }

    fn open(
        &mut self,
        event_loop: &ActiveEventLoop,
        context: &Context<OwnedDisplayHandle>,
    ) -> Result<(), SceneAppError> {
        let options = &self.model.options;
        let visible = self.widgets.is_none();
        let attributes = Window::default_attributes()
            .with_title(options.title.as_str())
            .with_visible(visible)
            .with_inner_size(LogicalSize::new(options.width, options.height));
        #[cfg(all(feature = "perf-tools", target_os = "macos"))]
        let attributes = if let Some(at) = footprint::position() {
            attributes
                .with_position(at)
                .with_visible(false)
                .with_resizable(false)
        } else {
            attributes
        };
        #[cfg(feature = "perf-tools")]
        let attributes = if let Some(benchmark) = &self.benchmark {
            benchmark.attributes(attributes, event_loop)
        } else {
            attributes
        };
        let window = event_loop
            .create_window(attributes)
            .map_err(|error| SceneAppError::OpenWindow(Box::new(error)))?;
        #[cfg(all(feature = "perf-tools", target_os = "macos"))]
        if let Some(at) = footprint::position() {
            // AppKit may constrain the initial frame to the main display. Move the
            // window before creating its surface so the first paint uses the target DPI.
            window.set_outer_position(at);
            window.set_visible(visible);
        }
        let surface = NativeSurface::open(context, std::sync::Arc::new(window))?;
        #[cfg(all(feature = "perf-tools", target_os = "macos"))]
        footprint::opened(surface.name());
        surface.window().request_redraw();
        self.native = Some(surface);
        Ok(())
    }
}

#[cfg(test)]
mod layout_tests;

#[cfg(test)]
mod tests;
