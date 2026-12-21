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

#[cfg(feature = "widgets")]
use crate::widgets::{TextPainter, WidgetError, WidgetEvent, WidgetMessage, Widgets};

#[cfg(feature = "desktop-services")]
mod chooser;
#[cfg(feature = "widgets")]
mod delivery;
mod direct_cache;

mod event_loop;
#[cfg(all(feature = "perf-tools", target_os = "macos"))]
mod footprint;
mod native_surface;
use native_surface::NativeSurface;
mod presentation;
#[cfg(feature = "widgets")]
mod ui_sender;
#[cfg(feature = "widgets")]
pub use ui_sender::{UiEvent, UiSendError, UiSender, run_interactive_windows_with_messages};
mod window_input;

#[cfg(feature = "desktop-services")]
mod services;
#[cfg(feature = "desktop-services")]
pub use services::{
    Capabilities, DesktopAccess, DesktopError, DesktopEvent, DialogId, FileChoice, FileDialog,
    FileDialogMode, FileEvent, FileFilter, ScreenColorChoice,
};

#[cfg(all(
    feature = "desktop-services",
    feature = "linux-native-shell-experiment",
    target_os = "linux",
    target_env = "gnu"
))]
#[doc(hidden)]
pub use services::wayland::{
    NativeWaylandSurface, NativeWaylandTransfer, shared_queue as wayland_queue,
};

#[cfg(all(
    feature = "desktop-services",
    feature = "linux-native-shell-experiment",
    target_os = "linux",
    target_env = "gnu"
))]
#[doc(hidden)]
pub use services::{native_portal_file_uri, native_x11_drop_paths};

#[cfg(feature = "text-widgets")]
mod text_input;

#[cfg(any(
    all(
        feature = "linux-native-shell-experiment",
        target_os = "linux",
        target_env = "gnu"
    ),
    all(feature = "macos-native-shell-experiment", target_os = "macos"),
))]
mod native_widget_frame;
#[cfg(any(
    all(
        feature = "linux-native-shell-experiment",
        target_os = "linux",
        target_env = "gnu"
    ),
    all(feature = "macos-native-shell-experiment", target_os = "macos"),
))]
#[doc(hidden)]
pub use native_widget_frame::NativeWidgetFrame;

#[cfg(all(
    feature = "desktop-services",
    any(
        all(
            feature = "linux-native-shell-experiment",
            target_os = "linux",
            target_env = "gnu"
        ),
        all(feature = "macos-native-shell-experiment", target_os = "macos"),
    )
))]
#[doc(hidden)]
pub use native_widget_frame::{NativeDesktopHost, NativeInitialFrames};

#[cfg(all(
    feature = "desktop-services",
    feature = "linux-native-shell-experiment",
    target_os = "linux",
    target_env = "gnu"
))]
#[doc(hidden)]
pub use native_widget_frame::NativeX11SystemClipboard;

#[cfg(feature = "perf-tools")]
#[doc(hidden)]
pub mod pan_v1;

#[cfg(feature = "widgets")]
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

#[cfg(feature = "widgets")]
pub struct WidgetWindow {
    pub view: SceneWindow,
    pub widgets: Widgets,
}

#[cfg(feature = "widgets")]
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
    #[cfg(feature = "widgets")]
    Widget(WidgetError),
    #[cfg(feature = "perf-tools")]
    Benchmark(String),
    #[cfg(feature = "desktop-services")]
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
#[cfg(feature = "widgets")]
pub fn run_widget_windows(
    windows: Vec<WidgetWindow>,
    on_event: impl FnMut(WidgetEvent) + 'static,
) -> Result<(), SceneAppError> {
    run_interactive_windows(windows, delivery::control_only(on_event))
}

/// Dispatches typed widget events with local access to the originating window's retained model.
/// Enable `text-widgets` for editable fields. This runner does not provide the
/// managed system clipboard, file chooser or drop callbacks; use
/// `run_desktop_windows` with `desktop-services` for those services.
#[cfg(feature = "widgets")]
pub fn run_interactive_windows(
    windows: Vec<WidgetWindow>,
    on_event: impl FnMut(WidgetMessage, &mut Scene, &mut Widgets) -> Result<(), WidgetError> + 'static,
) -> Result<(), SceneAppError> {
    let mut app = App::new(widget_panels(windows)?);
    app.widget_events = Some(Box::new(on_event));
    app.run()
}

/// Runs interactive windows with a clipboard owner, parented file dialogs and native file drops.
/// Enable `text-widgets` as well if the app uses retained editors. Initial
/// windows share this callback; each invocation borrows the originating
/// window's scene and widgets, and a later opened window has its own callback.
#[cfg(feature = "desktop-services")]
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

#[cfg(feature = "widgets")]
fn widget_panels(windows: Vec<WidgetWindow>) -> Result<Vec<Panel>, SceneAppError> {
    windows
        .into_iter()
        .map(widget_panel)
        .collect::<Result<_, _>>()
        .map_err(SceneAppError::Widget)
}

#[cfg(feature = "widgets")]
fn widget_panel(window: WidgetWindow) -> Result<Panel, WidgetError> {
    window.validate()?;
    Ok(Panel::from_verified_widget(window))
}

#[cfg(any(
    all(target_os = "macos", feature = "macos-native-shell-experiment"),
    all(
        target_os = "linux",
        target_env = "gnu",
        feature = "linux-native-shell-experiment"
    ),
))]
fn widget_parts(window: WidgetWindow) -> Result<(SceneWindow, WidgetPanel), WidgetError> {
    window.validate()?;
    Ok(verified_widget_parts(window))
}

#[cfg(feature = "widgets")]
fn verified_widget_parts(mut window: WidgetWindow) -> (SceneWindow, WidgetPanel) {
    window.widgets.attach_layout(window.view.layout.as_ref());
    (
        window.view,
        WidgetPanel {
            widgets: window.widgets,
            text: None,
            pending: None,
            occluded: false,
            #[cfg(feature = "text-widgets")]
            ime: text_input::BasicIme::default(),
            #[cfg(all(feature = "desktop-services", feature = "text-widgets"))]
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
            #[cfg(feature = "widgets")]
            widget_events: None,
            #[cfg(feature = "widgets")]
            ui_events: None,
            #[cfg(feature = "desktop-services")]
            desktop_events: None,
            #[cfg(feature = "desktop-services")]
            clipboard: None,
            #[cfg(all(target_os = "macos", feature = "screen-color"))]
            screen_sampler: None,
            #[cfg(all(feature = "desktop-services", target_os = "linux"))]
            wayland: None,
            #[cfg(feature = "widgets")]
            event_proxy: None,
        }
    }

    fn run(mut self) -> Result<(), SceneAppError> {
        validate_window_options(self.panels.iter().map(|panel| &panel.model.options))?;
        let event_loop = EventLoop::<NativeEvent>::with_user_event()
            .build()
            .map_err(|error| SceneAppError::EventLoop(Box::new(error)))?;
        #[cfg(feature = "widgets")]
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
    #[cfg(feature = "widgets")]
    widget_events: Option<Box<WidgetCallback>>,
    #[cfg(feature = "widgets")]
    ui_events: Option<Box<ui_sender::Callback>>,
    #[cfg(feature = "desktop-services")]
    desktop_events: Option<Box<DesktopCallback>>,
    #[cfg(feature = "desktop-services")]
    clipboard: Option<arboard::Clipboard>,
    #[cfg(all(target_os = "macos", feature = "screen-color"))]
    screen_sampler: Option<services::screen_color::macos::Active>,
    #[cfg(all(feature = "desktop-services", target_os = "linux"))]
    wayland: Option<services::wayland::WaylandServices>,
    #[cfg(feature = "widgets")]
    event_proxy: Option<winit::event_loop::EventLoopProxy<NativeEvent>>,
}

enum NativeEvent {
    #[cfg(feature = "widgets")]
    UiMessage(ui_sender::Envelope),
    #[cfg(feature = "accessibility")]
    Accessibility(accesskit_winit::Event),
    #[cfg(feature = "desktop-services")]
    PollFilePicker(WindowId),
    #[cfg(all(target_os = "macos", feature = "screen-color"))]
    ScreenColorComplete(WindowId, DialogId, ScreenColorChoice),
}

#[cfg(feature = "accessibility")]
impl From<accesskit_winit::Event> for NativeEvent {
    fn from(event: accesskit_winit::Event) -> Self {
        Self::Accessibility(event)
    }
}

#[cfg(feature = "widgets")]
type WidgetCallback = dyn FnMut(WidgetMessage, &mut Scene, &mut Widgets) -> Result<(), WidgetError>;

#[cfg(feature = "desktop-services")]
type DesktopCallback = dyn FnMut(
    DesktopEvent,
    &mut Scene,
    &mut Widgets,
    &mut DesktopAccess<'_>,
) -> Result<(), DesktopError>;

struct Panel {
    model: SceneWindow,
    #[cfg(feature = "accessibility")]
    ax: Option<accesskit_winit::Adapter>,
    #[cfg(feature = "accessibility")]
    ax_dirty: bool,
    // A native worker may own a separate lease after we drop this result receiver.
    #[cfg(feature = "desktop-services")]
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
    #[cfg(feature = "widgets")]
    widgets: Option<WidgetPanel>,
    #[cfg(feature = "widgets")]
    ui_inbox: Option<ui_sender::Inbox>,
    #[cfg(feature = "desktop-services")]
    file_event: Option<FileEvent>,
    #[cfg(feature = "desktop-services")]
    desktop_events: Option<Box<DesktopCallback>>,
    #[cfg(feature = "perf-tools")]
    benchmark: Option<pan_v1::Benchmark>,
}

#[cfg(feature = "widgets")]
struct WidgetPanel {
    widgets: Widgets,
    text: Option<TextPainter>,
    pending: Option<WidgetMessage>,
    occluded: bool,
    #[cfg(feature = "text-widgets")]
    ime: text_input::BasicIme,
    #[cfg(all(feature = "desktop-services", feature = "text-widgets"))]
    cut: Option<services::clipboard_cut::DeferredCut>,
}

impl From<SceneWindow> for Panel {
    fn from(model: SceneWindow) -> Self {
        Self {
            model,
            #[cfg(feature = "accessibility")]
            ax: None,
            #[cfg(feature = "accessibility")]
            ax_dirty: false,
            #[cfg(feature = "desktop-services")]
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
            #[cfg(feature = "widgets")]
            widgets: None,
            #[cfg(feature = "widgets")]
            ui_inbox: None,
            #[cfg(feature = "desktop-services")]
            file_event: None,
            #[cfg(feature = "desktop-services")]
            desktop_events: None,
        }
    }
}

impl Panel {
    // Initial windows and children acquire the same presentation state only
    // after their widget bindings have been checked.
    #[cfg(feature = "widgets")]
    fn from_verified_widget(window: WidgetWindow) -> Self {
        let (model, widgets) = verified_widget_parts(window);
        let mut panel = Self::from(model);
        panel.widgets = Some(widgets);
        panel
    }

    #[cfg(feature = "desktop-services")]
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
        #[cfg(feature = "accessibility")]
        let visible = self.widgets.is_none();
        #[cfg(not(feature = "accessibility"))]
        let visible = true;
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

#[cfg(all(test, feature = "widgets"))]
mod layout_tests;

#[cfg(test)]
mod tests;
