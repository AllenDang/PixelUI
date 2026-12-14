//! Native desktop adapter. The retained scene and renderer do not depend on this module.

use std::{error::Error, fmt, num::NonZeroU32};

use softbuffer::{Context, Surface};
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

mod direct_cache;

#[cfg(feature = "desktop-services")]
mod services;
#[cfg(feature = "desktop-services")]
pub use services::{
    Capabilities, DesktopAccess, DesktopError, DesktopEvent, DialogId, FileChoice, FileDialog,
    FileEvent,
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
    focused: bool,
) -> (Option<std::time::Instant>, bool) {
    let (tooltip, tip_dirty) = widgets.tooltip_tick(scene, scale, now, visible && focused);
    let spin = widgets.animate_spinners(scene, now, visible);
    let deadline = tooltip
        .into_iter()
        .chain(spin.map(|(deadline, _)| deadline))
        .min();
    (
        deadline,
        tip_dirty || spin.is_some_and(|(_, changed)| changed),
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
    fn validate(&self) -> Result<(), WidgetError> {
        self.widgets.verify_nodes(&self.view.scene)?;
        self.view.validate_layout().map_err(WidgetError::Scene)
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

/// Presents managed widget windows and delivers semantic changes to one app callback.
#[cfg(feature = "widgets")]
pub fn run_widget_windows(
    windows: Vec<WidgetWindow>,
    mut on_event: impl FnMut(WidgetEvent) + 'static,
) -> Result<(), SceneAppError> {
    run_interactive_windows(windows, move |event, _, _| {
        if let WidgetMessage::Control(event) = event {
            on_event(event);
        }
        Ok(())
    })
}

/// Dispatches typed widget events with local access to the originating window's retained model.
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
fn verified_widget_parts(window: WidgetWindow) -> (SceneWindow, WidgetPanel) {
    (
        window.view,
        WidgetPanel {
            widgets: window.widgets,
            text: None,
            pending: None,
            occluded: false,
            #[cfg(feature = "text-widgets")]
            ime: text_input::BasicIme::default(),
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
            #[cfg(feature = "desktop-services")]
            desktop_events: None,
            #[cfg(feature = "desktop-services")]
            clipboard: None,
            #[cfg(all(feature = "desktop-services", target_os = "linux"))]
            wayland: None,
            #[cfg(feature = "accessibility")]
            ax_proxy: None,
        }
    }

    fn run(mut self) -> Result<(), SceneAppError> {
        validate_window_options(self.panels.iter().map(|panel| &panel.model.options))?;
        let event_loop = EventLoop::<NativeEvent>::with_user_event()
            .build()
            .map_err(|error| SceneAppError::EventLoop(Box::new(error)))?;
        #[cfg(feature = "accessibility")]
        {
            self.ax_proxy = Some(event_loop.create_proxy());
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
    #[cfg(feature = "desktop-services")]
    desktop_events: Option<Box<DesktopCallback>>,
    #[cfg(feature = "desktop-services")]
    clipboard: Option<arboard::Clipboard>,
    #[cfg(all(feature = "desktop-services", target_os = "linux"))]
    wayland: Option<services::wayland::WaylandServices>,
    #[cfg(feature = "accessibility")]
    ax_proxy: Option<winit::event_loop::EventLoopProxy<NativeEvent>>,
}

#[cfg(feature = "accessibility")]
type NativeEvent = accesskit_winit::Event;
#[cfg(not(feature = "accessibility"))]
type NativeEvent = ();

#[cfg(feature = "widgets")]
type WidgetCallback = dyn FnMut(WidgetMessage, &mut Scene, &mut Widgets) -> Result<(), WidgetError>;

#[cfg(feature = "desktop-services")]
type DesktopCallback = dyn FnMut(
    DesktopEvent,
    &mut Scene,
    &mut Widgets,
    &mut DesktopAccess<'_>,
) -> Result<(), DesktopError>;

type NativeSurface = Surface<OwnedDisplayHandle, Window>;

struct Panel {
    model: SceneWindow,
    #[cfg(feature = "accessibility")]
    ax: Option<accesskit_winit::Adapter>,
    #[cfg(feature = "accessibility")]
    ax_dirty: bool,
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
}

impl From<SceneWindow> for Panel {
    fn from(model: SceneWindow) -> Self {
        Self {
            model,
            #[cfg(feature = "accessibility")]
            ax: None,
            #[cfg(feature = "accessibility")]
            ax_dirty: false,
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
            #[cfg(feature = "desktop-services")]
            file_event: None,
            #[cfg(feature = "desktop-services")]
            desktop_events: None,
        }
    }
}

impl ApplicationHandler<NativeEvent> for App {
    #[cfg(feature = "perf-tools")]
    fn new_events(&mut self, _: &ActiveEventLoop, _: winit::event::StartCause) {
        if let Some(panel) = self.panels.first() {
            pan_v1::on_wake(panel);
        }
    }
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.panels.iter().all(|panel| panel.native.is_some()) {
            return;
        }
        let result = (|| {
            let context = Context::new(event_loop.owned_display_handle())
                .map_err(|error| SceneAppError::Surface(Box::new(error)))?;
            #[cfg(all(feature = "desktop-services", target_os = "linux"))]
            if self.desktop_events.is_some() && self.wayland.is_none() {
                self.wayland =
                    services::wayland::WaylandServices::connect(event_loop.owned_display_handle());
            }
            for panel in &mut self.panels {
                if panel.native.is_none() {
                    panel.open(event_loop, &context)?;
                    #[cfg(all(feature = "desktop-services", target_os = "linux"))]
                    if let Some(wayland) = &mut self.wayland {
                        wayland.register(panel.native.as_ref().expect("opened panel").window());
                    }
                    #[cfg(feature = "accessibility")]
                    if panel.widgets.is_some() {
                        let window = panel.native.as_ref().expect("opened panel").window();
                        panel.ax = Some(accesskit_winit::Adapter::with_event_loop_proxy(
                            event_loop,
                            window,
                            self.ax_proxy.as_ref().expect("event loop proxy").clone(),
                        ));
                        window.set_visible(true);
                    }
                }
            }
            Ok(())
        })();
        if let Err(error) = result {
            self.error = Some(error);
            event_loop.exit();
        }
    }

    fn suspended(&mut self, _: &ActiveEventLoop) {
        #[cfg(all(feature = "desktop-services", target_os = "linux"))]
        {
            self.wayland = None;
        }
        for panel in &mut self.panels {
            let _ = panel.apply_input(Input::WindowFocused { focused: false });
            panel.modifiers = ModifiersState::empty();
            #[cfg(feature = "text-widgets")]
            if let Some(state) = &mut panel.widgets {
                state.ime = text_input::BasicIme::default();
            }
            #[cfg(feature = "accessibility")]
            {
                panel.ax = None;
                panel.ax_dirty = false;
            }
            panel.native = None;
            panel.extent = None;
            panel.damage.invalidate();
            panel.release_raster_storage();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        #[cfg(all(feature = "desktop-services", target_os = "linux"))]
        self.pump_data_device();
        let Some(index) = self.panels.iter().position(|panel| {
            panel
                .native
                .as_ref()
                .is_some_and(|surface| surface.window().id() == id)
        }) else {
            return;
        };
        #[cfg(feature = "accessibility")]
        {
            let panel = &mut self.panels[index];
            if let Some(adapter) = &mut panel.ax {
                adapter.process_event(panel.native.as_ref().expect("live panel").window(), &event);
            }
            if matches!(event, WindowEvent::ScaleFactorChanged { .. }) {
                panel.ax_dirty = true;
            }
        }
        if matches!(event, WindowEvent::CloseRequested | WindowEvent::Destroyed) {
            #[cfg(all(feature = "desktop-services", target_os = "linux"))]
            if let Some(wayland) = &mut self.wayland {
                wayland.unregister(
                    self.panels[index]
                        .native
                        .as_ref()
                        .expect("live panel")
                        .window(),
                );
            }
            self.panels.swap_remove(index);
            if self.panels.is_empty() {
                event_loop.exit();
            }
        } else if let Err(error) = self.panels[index].event(event) {
            self.error = Some(error);
            event_loop.exit();
        } else if let Err(error) = self.deliver_event(event_loop, index) {
            self.error = Some(error);
            event_loop.exit();
        } else {
            #[cfg(feature = "text-widgets")]
            self.panels[index].sync_text_focus();
        }
    }

    #[cfg(any(
        target_os = "macos",
        feature = "widgets",
        feature = "perf-tools",
        all(feature = "desktop-services", target_os = "linux")
    ))]
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        use winit::event_loop::ControlFlow;
        event_loop.set_control_flow(ControlFlow::Wait);
        #[cfg(target_os = "macos")]
        {
            let now = std::time::Instant::now();
            let next = self
                .panels
                .iter_mut()
                .filter_map(|panel| panel.reclaim_quiet_raster(now))
                .min();
            if let Some(next) = next {
                event_loop.set_control_flow(ControlFlow::WaitUntil(next));
            }
        }
        #[cfg(all(feature = "desktop-services", target_os = "linux"))]
        {
            self.pump_data_device();
            if let Some(wayland) = &mut self.wayland {
                // winit's Wayland loop suppresses wakes which only queued guest events.
                event_loop.set_control_flow(ControlFlow::WaitUntil(
                    std::time::Instant::now() + std::time::Duration::from_millis(33),
                ));
                for (id, mut drop) in wayland.take_drops() {
                    let Some(index) = self.panels.iter().position(|panel| {
                        panel
                            .native
                            .as_ref()
                            .is_some_and(|surface| surface.window().id() == id)
                    }) else {
                        continue;
                    };
                    for path in std::mem::take(&mut drop.paths) {
                        self.panels[index].file_event = Some(FileEvent::Dropped(path));
                        if let Err(error) = self.deliver_event(event_loop, index) {
                            self.error = Some(error);
                            event_loop.exit();
                            return;
                        }
                    }
                    drop.accept();
                }
            }
        }
        #[cfg(feature = "perf-tools")]
        if let Some(panel) = self.panels.first_mut()
            && let Err(error) = pan_v1::about_to_wait(panel, event_loop)
        {
            self.error = Some(error);
            event_loop.exit();
        }
        #[cfg(feature = "widgets")]
        {
            let now = std::time::Instant::now();
            let next = self
                .panels
                .iter_mut()
                .filter_map(|panel| {
                    let (Some(state), Some(surface)) = (&mut panel.widgets, &panel.native) else {
                        return None;
                    };
                    let visible = !state.occluded && panel.extent.is_some();
                    let (deadline, dirty) = tick_widgets(
                        &mut state.widgets,
                        &mut panel.model.scene,
                        surface.window().scale_factor(),
                        now,
                        visible,
                        panel.input.focused(),
                    );
                    if dirty {
                        surface.window().request_redraw();
                    }
                    deadline
                })
                .min();
            if let Some(next) = next {
                let flow = match event_loop.control_flow() {
                    ControlFlow::Poll => ControlFlow::Poll,
                    ControlFlow::Wait => ControlFlow::WaitUntil(next),
                    ControlFlow::WaitUntil(previous) => ControlFlow::WaitUntil(previous.min(next)),
                };
                event_loop.set_control_flow(flow);
            }
        }
    }

    #[cfg(feature = "accessibility")]
    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: NativeEvent) {
        let Some(index) = self.panels.iter().position(|panel| {
            panel.ax.is_some()
                && panel
                    .native
                    .as_ref()
                    .is_some_and(|surface| surface.window().id() == event.window_id)
        }) else {
            return;
        };
        let panel = &mut self.panels[index];
        let window = panel.native.as_ref().expect("live panel").window();
        match event.window_event {
            accesskit_winit::WindowEvent::InitialTreeRequested => {
                panel.ax_dirty = true;
                window.request_redraw();
            }
            accesskit_winit::WindowEvent::ActionRequested(request) => {
                let state = panel.widgets.as_mut().expect("accessible widget panel");
                state.pending =
                    state
                        .widgets
                        .ax_action(&mut panel.model.scene, request, window.scale_factor());
                if panel.model.scene.has_damage() {
                    window.request_redraw();
                }
                if let Err(error) = self.deliver_event(event_loop, index) {
                    self.error = Some(error);
                    event_loop.exit();
                }
            }
            accesskit_winit::WindowEvent::AccessibilityDeactivated => {
                panel.ax_dirty = false;
            }
        }
    }
}

impl App {
    #[cfg(all(feature = "desktop-services", target_os = "linux"))]
    fn pump_data_device(&mut self) {
        if self
            .wayland
            .as_mut()
            .is_some_and(|service| service.pump().is_err())
        {
            self.wayland = None;
        }
    }

    fn deliver_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _index: usize,
    ) -> Result<(), SceneAppError> {
        #[cfg(feature = "desktop-services")]
        if self.desktop_events.is_some() {
            let panel = &mut self.panels[_index];
            let mut local = panel.desktop_events.take();
            let callback = local
                .as_deref_mut()
                .or(self.desktop_events.as_deref_mut())
                .expect("desktop handler");
            let reply = panel.deliver_desktop(
                callback,
                &mut self.clipboard,
                #[cfg(target_os = "linux")]
                self.wayland.as_mut(),
            );
            panel.desktop_events = local;
            if let Some(next) = reply? {
                let services::PendingWindow { window, handler } = *next;
                let mut panel = Panel::from_verified_widget(window);
                panel.desktop_events = Some(handler);
                self.panels.push(panel);
                self.resumed(_event_loop);
            }
            return Ok(());
        }
        #[cfg(feature = "widgets")]
        if let Some(callback) = &mut self.widget_events {
            let panel = &mut self.panels[_index];
            if let Some(state) = &mut panel.widgets
                && let Some(event) = state.pending.take()
            {
                callback(event, &mut panel.model.scene, &mut state.widgets)
                    .map_err(SceneAppError::Widget)?;
                if panel.model.scene.has_damage()
                    && let Some(surface) = &panel.native
                {
                    surface.window().request_redraw();
                }
            }
        }
        Ok(())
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
        callback: &mut DesktopCallback,
        clipboard: &mut Option<arboard::Clipboard>,
        #[cfg(target_os = "linux")] wayland: Option<&mut services::wayland::WaylandServices>,
    ) -> Result<Option<Box<services::PendingWindow>>, SceneAppError> {
        if self.file_event.is_none()
            && !self
                .widgets
                .as_ref()
                .is_some_and(WidgetPanel::has_desktop_event)
        {
            return Ok(None);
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
            can_request: true,
        };
        let state = self.widgets.as_mut().expect("desktop widget panel");
        let Some(event) =
            state.desktop_event(&mut self.model.scene, self.file_event.take(), &mut access)
        else {
            return Ok(None);
        };
        callback(
            event,
            &mut self.model.scene,
            &mut self.widgets.as_mut().expect("desktop widget panel").widgets,
            &mut access,
        )
        .map_err(SceneAppError::Desktop)?;
        if let Some((id, request)) = access.dialog.take() {
            // Reset capture/modifiers before the platform's nested modal loop. Never
            // invoke application callbacks while that loop is active.
            self.modifiers = ModifiersState::empty();
            self.apply_input(Input::WindowFocused { focused: false })?;
            let window = self.native.as_ref().expect("live panel").window();
            let choice = request.choose(window);
            let focused = window.has_focus();
            self.apply_input(Input::WindowFocused { focused })?;
            access.can_request = false;
            callback(
                DesktopEvent::DialogComplete { id, choice },
                &mut self.model.scene,
                &mut self.widgets.as_mut().expect("desktop widget panel").widgets,
                &mut access,
            )
            .map_err(SceneAppError::Desktop)?;
        }
        if self.model.scene.has_damage() {
            self.native
                .as_ref()
                .expect("live panel")
                .window()
                .request_redraw();
        }
        Ok(access.new_window)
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
        #[cfg(feature = "perf-tools")]
        let attributes = if let Some(benchmark) = &self.benchmark {
            benchmark.attributes(attributes, event_loop)
        } else {
            attributes
        };
        let window = event_loop
            .create_window(attributes)
            .map_err(|error| SceneAppError::OpenWindow(Box::new(error)))?;
        let surface = Surface::new(context, window)
            .map_err(|error| SceneAppError::Surface(Box::new(error)))?;
        surface.window().request_redraw();
        self.native = Some(surface);
        Ok(())
    }

    fn event(&mut self, event: WindowEvent) -> Result<(), SceneAppError> {
        #[cfg(feature = "perf-tools")]
        if let Some(bench) = &mut self.benchmark {
            match event {
                WindowEvent::Occluded(value) => bench.occluded = value,
                WindowEvent::Focused(_) if bench.passive() => return Ok(()),
                WindowEvent::CursorMoved { .. }
                | WindowEvent::CursorLeft { .. }
                | WindowEvent::KeyboardInput { .. }
                | WindowEvent::MouseInput { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::Ime(_) => return Ok(()),
                _ => {}
            }
        }
        let surface = self
            .native
            .as_mut()
            .expect("events are routed by a live window ID");
        #[cfg(feature = "text-widgets")]
        let was_redraw = matches!(event, WindowEvent::RedrawRequested);
        let input = match event {
            WindowEvent::Resized(size) => {
                if size.width == 0 || size.height == 0 {
                    self.damage.invalidate();
                }
                surface.window().request_redraw();
                None
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                self.damage.invalidate();
                surface.window().request_redraw();
                None
            }
            WindowEvent::RedrawRequested => {
                self.present()?;
                None
            }
            #[cfg(feature = "widgets")]
            WindowEvent::Occluded(value) => {
                if let Some(state) = &mut self.widgets {
                    state.occluded = value;
                }
                None
            }
            WindowEvent::Focused(focused) => {
                if !focused {
                    self.modifiers = ModifiersState::empty();
                }
                Some(Input::WindowFocused { focused })
            }
            WindowEvent::CursorMoved { position, .. }
                if position.x.is_finite() && position.y.is_finite() =>
            {
                Some(Input::PointerMoved {
                    position: PointPx {
                        x: position.x.floor() as i32,
                        y: position.y.floor() as i32,
                    },
                })
            }
            WindowEvent::CursorLeft { .. } => Some(Input::PointerLeft),
            WindowEvent::MouseInput { state, button, .. } => {
                let button = match button {
                    MouseButton::Left => PointerButton::Primary,
                    MouseButton::Right => PointerButton::Secondary,
                    MouseButton::Middle => PointerButton::Middle,
                    _ => return Ok(()),
                };
                Some(Input::PointerButton {
                    button,
                    phase: phase(state),
                })
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let unit = 32. * surface.window().scale_factor();
                let (x, y) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (f64::from(x) * unit, f64::from(y) * unit),
                    MouseScrollDelta::PixelDelta(p) => (p.x, p.y),
                };
                let round = |v: f64| {
                    if v == 0. || !v.is_finite() {
                        0
                    } else {
                        (-v).round().abs().max(1.).copysign(-v) as i32
                    }
                };
                Some(Input::Scroll {
                    delta_x_px: round(x),
                    delta_y_px: round(y),
                })
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers.state();
                None
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => {
                #[cfg(feature = "text-widgets")]
                if self.editor_key(&event) {
                    if self.model.scene.has_damage() {
                        self.native
                            .as_ref()
                            .expect("live window")
                            .window()
                            .request_redraw();
                        self.update_ime_anchor();
                    }
                    return Ok(());
                }
                #[cfg(feature = "widgets")]
                if let Some(shortcut) = command_key(&event, self.modifiers) {
                    if event.state == ElementState::Pressed && !event.repeat {
                        self.apply_input(Input::Key {
                            key: Key::Command(shortcut),
                            phase: Phase::Pressed,
                        })?;
                    }
                    return Ok(());
                }
                normalize_key(event.logical_key, self.modifiers, event.repeat).map(|key| {
                    Input::Key {
                        key,
                        phase: phase(event.state),
                    }
                })
            }
            #[cfg(feature = "text-widgets")]
            WindowEvent::Ime(event) => {
                self.editor_ime(event);
                None
            }
            #[cfg(feature = "desktop-services")]
            WindowEvent::HoveredFile(path) => {
                self.file_event = Some(FileEvent::Hovered(path));
                None
            }
            #[cfg(feature = "desktop-services")]
            WindowEvent::DroppedFile(path) => {
                self.file_event = Some(FileEvent::Dropped(path));
                None
            }
            #[cfg(feature = "desktop-services")]
            WindowEvent::HoveredFileCancelled => {
                self.file_event = Some(FileEvent::HoverEnded);
                None
            }
            _ => None,
        };
        if let Some(input) = input {
            self.apply_input(input)?;
        }
        #[cfg(feature = "text-widgets")]
        {
            self.sync_text_focus();
            if was_redraw || self.model.scene.has_damage() {
                self.update_ime_anchor();
            }
            if self.model.scene.has_damage() {
                self.native
                    .as_ref()
                    .expect("live window")
                    .window()
                    .request_redraw();
            }
        }
        Ok(())
    }

    fn apply_input(&mut self, input: Input) -> Result<(), SceneAppError> {
        #[cfg(feature = "widgets")]
        let scale = self
            .native
            .as_ref()
            .map_or(1., |surface| surface.window().scale_factor());
        let redraw = dispatch_input(
            &mut self.model.scene,
            &mut self.input,
            #[cfg(feature = "widgets")]
            self.widgets.as_mut(),
            input,
            #[cfg(feature = "widgets")]
            scale,
            #[cfg(feature = "text-widgets")]
            self.modifiers.shift_key(),
        )?;
        #[cfg(feature = "text-widgets")]
        self.sync_text_focus();
        if redraw && let Some(surface) = &self.native {
            surface.window().request_redraw();
        }
        Ok(())
    }

    fn present(&mut self) -> Result<(), SceneAppError> {
        let window = self
            .native
            .as_ref()
            .expect("drawing requires a surface")
            .window();
        let size = window.inner_size();
        let extent = ExtentPx {
            width: size.width,
            height: size.height,
        };
        let viewport = extent.bounds().map_err(SceneAppError::Raster)?;
        let (Some(width), Some(height)) =
            (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
        else {
            self.damage.invalidate();
            self.arrangement = None;
            self.model
                .scene
                .set_viewport(viewport)
                .map_err(SceneAppError::Scene)?;
            #[cfg(feature = "widgets")]
            if let Some(state) = &mut self.widgets {
                state.widgets.reconcile_overlay(&mut self.model.scene);
            }
            return Ok(());
        };
        let scale = window.scale_factor();
        arrange_frame(
            &mut self.model,
            &mut self.arrangement,
            #[cfg(feature = "widgets")]
            self.widgets.as_mut(),
            extent,
            viewport,
            scale,
        )?;
        #[cfg(feature = "perf-tools")]
        let diag_frame = pan_v1::before_frame(self, extent)?;
        let surface = self.native.as_mut().expect("drawing requires a surface");
        let stride = size.width as usize;
        let length = stride
            .checked_mul(size.height as usize)
            .ok_or(SceneAppError::FrameAllocation)?;
        if self.extent != Some(extent) {
            surface
                .resize(width, height)
                .map_err(|error| SceneAppError::Surface(Box::new(error)))?;
            self.damage.invalidate();
            self.painted_scale = None;
            self.extent = Some(extent);
        }
        surface.window().pre_present_notify();
        #[cfg(feature = "accessibility")]
        if (self.ax_dirty || self.model.scene.has_damage())
            && let Some(adapter) = &mut self.ax
            && let Some(state) = &self.widgets
        {
            self.ax_dirty = false;
            adapter.update_if_active(|| {
                state.widgets.ax_project(
                    &mut self.model.scene,
                    &self.model.options.title,
                    viewport,
                    scale,
                )
            });
        }
        let mut buffer = surface
            .buffer_mut()
            .map_err(|error| SceneAppError::Surface(Box::new(error)))?;
        let age = buffer.age();
        // AppKit's current presenter always acquires a fresh, exclusively borrowed buffer.
        // Paint it directly to avoid a second large resident frame. On platforms with aged
        // buffers keep the incremental CPU frame and repair only the required native area.
        let direct = cfg!(target_os = "macos") && age == 0;
        let scene_damage = self.model.scene.take_damage();
        let change = if self.painted_scale == Some(scale) {
            scene_damage
        } else {
            Some(viewport)
        };
        let plan = self
            .damage
            .plan(extent, age, change)
            .map_err(SceneAppError::Raster)?;
        #[cfg(feature = "perf-tools")]
        let started = self.benchmark.as_ref().map(|_| std::time::Instant::now());
        #[cfg(feature = "perf-tools")]
        let painted;
        if direct {
            self.pixels = Vec::new();
            self.painted_scale = None;
            let mut canvas = Canvas::new_native_words(&mut buffer, extent, stride)
                .map_err(SceneAppError::Raster)?;
            let restored = self
                .direct_cache
                .restore(&mut canvas, viewport, scale, scene_damage);
            let areas = restored
                .as_ref()
                .map_or(std::slice::from_ref(&viewport), |areas| areas.as_slice());
            for &area in areas {
                if area.intersect(viewport).is_some() {
                    paint_canvas(
                        &mut self.model.scene,
                        &mut canvas,
                        area,
                        #[cfg(feature = "widgets")]
                        self.widgets.as_mut().map(|widgets| (widgets, scale)),
                    )?;
                }
            }
            if restored.is_none() {
                self.direct_cache
                    .remember(&canvas, viewport, scale, scene_damage);
            }
            #[cfg(feature = "perf-tools")]
            {
                painted = started.map(|_| std::time::Instant::now());
            }
            canvas.finish_native_words(self.model.background);
        } else {
            self.direct_cache.release();
            resize_cpu_pixels(&mut self.pixels, length)?;
            if let Some(area) = change {
                repaint_pixels(
                    &mut self.model.scene,
                    &mut self.pixels,
                    extent,
                    area,
                    #[cfg(feature = "widgets")]
                    self.widgets.as_mut().map(|widgets| (widgets, scale)),
                )?;
                self.painted_scale = Some(scale);
            }
            #[cfg(feature = "perf-tools")]
            {
                painted = started.map(|_| std::time::Instant::now());
            }
            if let Some(area) = plan.repaint() {
                Canvas::new(&mut self.pixels, extent, stride)
                    .map_err(SceneAppError::Raster)?
                    .write_xrgb(area, self.model.background, &mut buffer, stride)
                    .map_err(SceneAppError::Raster)?;
            }
        }
        #[cfg(feature = "perf-tools")]
        if let Some(benchmark) = &mut self.benchmark {
            benchmark.compare_presented(diag_frame, &buffer)?;
        }
        #[cfg(feature = "perf-tools")]
        let submit = started.map(|_| std::time::Instant::now());
        // In softbuffer's supported desktop backends, present() either
        // forwards a full-size damage rectangle or ignores damage. Use one
        // submit path on those targets, even when no CPU repair was needed.
        let full_submit = cfg!(any(
            target_os = "linux",
            target_os = "macos",
            target_os = "windows"
        ))
        .then_some(viewport);
        if let Some(area) = plan.repaint().or(full_submit) {
            buffer.present_with_damage(&[softbuffer::Rect {
                x: area.left as u32,
                y: area.top as u32,
                width: NonZeroU32::new(area.right.abs_diff(area.left)).unwrap(),
                height: NonZeroU32::new(area.bottom.abs_diff(area.top)).unwrap(),
            }])
        } else {
            buffer.present()
        }
        .map_err(|error| SceneAppError::Surface(Box::new(error)))?;
        #[cfg(feature = "perf-tools")]
        if let (Some(bench), Some(started), Some(painted), Some(submit)) =
            (&mut self.benchmark, started, painted, submit)
        {
            bench.submitted(
                diag_frame,
                painted - started,
                submit - painted,
                submit,
                std::time::Instant::now(),
            );
        }
        plan.confirm();
        #[cfg(target_os = "macos")]
        {
            self.raster_idle_at = (length >= BIG_RASTER_PIXELS)
                .then(|| std::time::Instant::now() + RASTER_IDLE_DELAY);
        }
        Ok(())
    }

    fn release_raster_storage(&mut self) {
        self.pixels = Vec::new();
        self.direct_cache.release();
        self.painted_scale = None;
        #[cfg(target_os = "macos")]
        {
            self.raster_idle_at = None;
            #[cfg(feature = "widgets")]
            if let Some(text) = self.widgets.as_mut().and_then(|state| state.text.as_mut()) {
                text.trim_raster_cache();
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn reclaim_quiet_raster(&mut self, now: std::time::Instant) -> Option<std::time::Instant> {
        let deadline = self.raster_idle_at?;
        if now < deadline {
            return Some(deadline);
        }
        // AppKit's CALayer already owns the displayed image. Free only local scratch;
        // the first later draw rebuilds the CPU frame, without causing a new present here.
        #[cfg(feature = "perf-tools")]
        if self.benchmark.is_some() {
            println!(
                "idle_cache_reclaim,{}",
                self.pixels.capacity() * std::mem::size_of::<Pixel>()
                    + self.direct_cache.resident_bytes()
            );
        }
        self.release_raster_storage();
        None
    }
}

const BIG_RASTER_PIXELS: usize = 4 * 1024 * 1024 / std::mem::size_of::<Pixel>();
#[cfg(target_os = "macos")]
const RASTER_IDLE_DELAY: std::time::Duration = std::time::Duration::from_secs(3);

// Shared by winit and the native experiment; neither function owns a window.
fn dispatch_input(
    scene: &mut Scene,
    input_state: &mut InputState,
    #[cfg(feature = "widgets")] widgets: Option<&mut WidgetPanel>,
    input: Input,
    #[cfg(feature = "widgets")] scale: f64,
    #[cfg(feature = "text-widgets")] extend: bool,
) -> Result<bool, SceneAppError> {
    #[cfg(feature = "widgets")]
    let routing = input_state.apply_filtered(scene, input, |scene, node| {
        widgets
            .as_ref()
            .is_none_or(|state| state.widgets.accepts_input_owner(scene, node))
    });
    #[cfg(not(feature = "widgets"))]
    let routing = input_state.apply(scene, input);
    let redraw = routing.focus_changed;
    #[cfg(feature = "widgets")]
    let redraw = if let Some(state) = widgets {
        if input_state.focused() || matches!(input, Input::WindowFocused { .. }) {
            let pointer = input_state.pointer();
            #[cfg(feature = "text-widgets")]
            let input = state.editor_wheel(scene, input, routing.target, scale);
            if let Some(message) = state
                .widgets
                .dispatch(scene, input, routing, pointer, scale)
                .map_err(SceneAppError::Widget)?
            {
                // A native dispatch batch can contain a press and its quiet
                // release before the application drains the semantic event.
                state.pending = Some(message);
            }
            #[cfg(feature = "text-widgets")]
            state.editor_pointer(scene, input, routing, pointer, scale, extend);
        } else {
            state.pending = None;
        }
        redraw || scene.has_damage()
    } else {
        redraw
    };
    Ok(redraw)
}

fn arrange_frame(
    model: &mut SceneWindow,
    arrangement: &mut Option<(ExtentPx, Scale)>,
    #[cfg(feature = "widgets")] mut widgets: Option<&mut WidgetPanel>,
    extent: ExtentPx,
    viewport: RectPx,
    factor: f64,
) -> Result<(), SceneAppError> {
    model.scene.reflow(|scene| -> Result<(), SceneAppError> {
        if let Some(layout) = &model.layout {
            let scale = Scale::new(factor).map_err(SceneAppError::Layout)?;
            if *arrangement != Some((extent, scale)) || layout.needs_arrangement() {
                let logical = scale.logical_size(extent).map_err(SceneAppError::Layout)?;
                let mut placements = layout
                    .arrange(logical, scale)
                    .map_err(SceneAppError::Layout)?;
                // A missing leaf was removed after the layout passed preflight.
                placements.retain(|item| scene.contains_node(item.node));
                scene
                    .apply_arrangement(
                        viewport,
                        placements.into_iter().map(|item| (item.node, item.bounds)),
                    )
                    .map_err(SceneAppError::Scene)?;
                *arrangement = Some((extent, scale));
            }
        } else {
            scene.set_viewport(viewport).map_err(SceneAppError::Scene)?;
        }
        #[cfg(feature = "widgets")]
        if let Some(state) = widgets.as_deref_mut() {
            state
                .widgets
                .reflow_scroll_areas(scene, factor)
                .map_err(SceneAppError::Widget)?;
            state
                .widgets
                .reflow_toolbars(scene, factor)
                .map_err(SceneAppError::Widget)?;
        }
        Ok(())
    })?;
    #[cfg(feature = "widgets")]
    if let Some(state) = widgets {
        state.widgets.reconcile_overlay(&mut model.scene);
        state
            .widgets
            .reflow_open_overlays(&mut model.scene, factor)
            .map_err(SceneAppError::Widget)?;
    }
    Ok(())
}

fn resize_cpu_pixels(pixels: &mut Vec<Pixel>, length: usize) -> Result<(), SceneAppError> {
    if pixels.capacity().saturating_sub(length) >= BIG_RASTER_PIXELS
        && length <= pixels.capacity() / 2
    {
        // A large shrink will require a full paint for the new extent anyway. Drop
        // instead of copying the old pixels into a smaller allocation.
        *pixels = Vec::new();
    }
    pixels
        .try_reserve_exact(length.saturating_sub(pixels.len()))
        .map_err(|_| SceneAppError::FrameAllocation)?;
    pixels.resize(length, Pixel::TRANSPARENT);
    Ok(())
}

fn repaint_pixels(
    scene: &mut Scene,
    pixels: &mut [Pixel],
    extent: ExtentPx,
    area: RectPx,
    #[cfg(feature = "widgets")] widgets: Option<(&mut WidgetPanel, f64)>,
) -> Result<(), SceneAppError> {
    let mut canvas =
        Canvas::new(&mut *pixels, extent, extent.width as usize).map_err(SceneAppError::Raster)?;
    canvas.clear(area);
    paint_canvas(
        scene,
        &mut canvas,
        area,
        #[cfg(feature = "widgets")]
        widgets,
    )
}

fn paint_canvas(
    scene: &mut Scene,
    canvas: &mut Canvas<'_>,
    area: RectPx,
    #[cfg(feature = "widgets")] mut widgets: Option<(&mut WidgetPanel, f64)>,
) -> Result<(), SceneAppError> {
    let focused = scene.focus();
    for item in scene.paint_commands() {
        let Some(clip) = area.intersect(item.bounds) else {
            continue;
        };
        canvas.fill(clip, item.color);
        let is_focused = focused == Some(item.node);
        #[cfg(feature = "widgets")]
        if let Some((state, scale)) = &mut widgets {
            state
                .widgets
                .paint(
                    item,
                    clip,
                    *scale,
                    canvas,
                    state.text.get_or_insert_with(TextPainter::new),
                    is_focused,
                )
                .map_err(SceneAppError::Widget)?;
            if is_focused {
                state
                    .widgets
                    .paint_focus(canvas, item.layout_bounds, clip, *scale);
            }
            continue;
        }
        if is_focused {
            focus_outline(canvas, item.layout_bounds, clip);
        }
    }
    Ok(())
}

fn phase(state: ElementState) -> Phase {
    match state {
        ElementState::Pressed => Phase::Pressed,
        ElementState::Released => Phase::Released,
    }
}

#[cfg(feature = "widgets")]
fn command_key(
    event: &winit::event::KeyEvent,
    modifiers: ModifiersState,
) -> Option<crate::input::Shortcut> {
    use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
    let primary = if cfg!(target_os = "macos") {
        modifiers.super_key() && !modifiers.control_key()
    } else {
        modifiers.control_key() && !modifiers.super_key()
    };
    if !primary || modifiers.alt_key() {
        return None;
    }
    let NativeKey::Character(letter) = event.key_without_modifiers() else {
        return None;
    };
    if letter.len() != 1 {
        return None;
    }
    crate::input::Shortcut::new(char::from(letter.as_bytes()[0]), modifiers.shift_key())
}

fn normalize_key(key: NativeKey, modifiers: ModifiersState, repeat: bool) -> Option<Key> {
    Some(match key {
        NativeKey::Named(NamedKey::Tab)
            if !modifiers.control_key() && !modifiers.super_key() && !modifiers.alt_key() =>
        {
            Key::Tab(if modifiers.shift_key() {
                FocusDirection::Backward
            } else {
                FocusDirection::Forward
            })
        }
        NativeKey::Named(NamedKey::Enter) => Key::Enter,
        NativeKey::Named(NamedKey::Escape) => Key::Escape,
        NativeKey::Named(NamedKey::F1) => Key::Help,
        NativeKey::Named(NamedKey::ContextMenu) => Key::Context,
        NativeKey::Named(NamedKey::F10) if modifiers.shift_key() => Key::Context,
        // Space arms activation on the physical press, not on an auto-repeat
        // that might arrive after a table header or other focus has changed.
        NativeKey::Named(NamedKey::Space) if !repeat => Key::Space,
        NativeKey::Named(NamedKey::Backspace) => Key::Backspace,
        NativeKey::Named(NamedKey::Delete) => Key::Delete,
        NativeKey::Named(NamedKey::ArrowLeft) => Key::Left,
        NativeKey::Named(NamedKey::ArrowRight) => Key::Right,
        NativeKey::Named(NamedKey::ArrowUp) => Key::Up,
        NativeKey::Named(NamedKey::ArrowDown) => Key::Down,
        NativeKey::Character(ref text) if text == "+" || text == "=" => Key::ZoomIn,
        NativeKey::Character(ref text) if text == "-" => Key::ZoomOut,
        _ => return None,
    })
}

fn focus_outline(canvas: &mut Canvas<'_>, bounds: RectPx, clip: RectPx) {
    let color = Rgba {
        red: 250,
        green: 250,
        blue: 250,
        alpha: 255,
    };
    for edge in [
        RectPx {
            bottom: bounds.top + 1,
            ..bounds
        },
        RectPx {
            top: bounds.bottom - 1,
            ..bounds
        },
        RectPx {
            right: bounds.left + 1,
            ..bounds
        },
        RectPx {
            left: bounds.right - 1,
            ..bounds
        },
    ] {
        if let Some(edge) = edge.intersect(clip) {
            canvas.fill(edge, color);
        }
    }
}

#[cfg(all(test, feature = "widgets"))]
mod layout_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_repeat_does_not_rearm_space_but_drives_navigation() {
        let modifiers = ModifiersState::empty();
        assert_eq!(
            normalize_key(NativeKey::Named(NamedKey::Space), modifiers, false),
            Some(Key::Space)
        );
        assert_eq!(
            normalize_key(NativeKey::Named(NamedKey::Space), modifiers, true),
            None
        );
        assert_eq!(
            normalize_key(NativeKey::Named(NamedKey::ArrowRight), modifiers, true),
            Some(Key::Right)
        );
    }

    #[test]
    fn large_window_shrink_releases_cpu_capacity() {
        let mut pixels = Vec::new();
        resize_cpu_pixels(&mut pixels, BIG_RASTER_PIXELS * 2).unwrap();
        let old_capacity = pixels.capacity();
        resize_cpu_pixels(&mut pixels, 100).unwrap();
        assert_eq!(pixels.len(), 100);
        assert!(pixels.capacity() < old_capacity / 2);
        assert!(pixels.iter().all(|&pixel| pixel == Pixel::TRANSPARENT));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn quiet_raster_reclaims_once_and_a_later_repaint_restores_the_frame() {
        let extent = ExtentPx {
            width: 32,
            height: 20,
        };
        let bounds = extent.bounds().unwrap();
        let color = Rgba {
            red: 13,
            green: 74,
            blue: 203,
            alpha: 255,
        };
        let mut scene = Scene::new(bounds).unwrap();
        scene
            .insert(crate::scene::NodeSpec {
                parent: None,
                bounds,
                fill: color,
                visible: true,
                hit_testable: false,
                focusable: false,
            })
            .unwrap();
        scene.take_damage();
        let mut panel = Panel::from(SceneWindow {
            options: WindowOptions::default(),
            scene,
            layout: None,
            background: Rgb {
                red: 0,
                green: 0,
                blue: 0,
            },
        });
        panel.extent = Some(extent);
        panel.painted_scale = Some(1.);
        panel.pixels = vec![Pixel::from_straight(color); 32 * 20];
        let expected = panel.pixels.clone();
        let start = std::time::Instant::now();
        let deadline = start + RASTER_IDLE_DELAY;
        panel.raster_idle_at = Some(deadline);
        assert_eq!(panel.reclaim_quiet_raster(start), Some(deadline));
        assert_eq!(panel.pixels, expected);
        assert_eq!(panel.reclaim_quiet_raster(deadline), None);
        assert_eq!(panel.raster_idle_at, None);
        assert_eq!(panel.extent, Some(extent));
        assert_eq!(panel.painted_scale, None);
        assert_eq!(panel.model.scene.take_damage(), None);
        assert_eq!(panel.pixels.capacity(), 0);
        resize_cpu_pixels(&mut panel.pixels, 32 * 20).unwrap();
        repaint_pixels(
            &mut panel.model.scene,
            &mut panel.pixels,
            extent,
            bounds,
            #[cfg(feature = "widgets")]
            None,
        )
        .unwrap();
        assert_eq!(panel.pixels, expected);
    }

    #[test]
    fn rejects_bad_window_configs_before_starting_event_loop() {
        assert!(matches!(
            run_scene_windows(Vec::new()),
            Err(SceneAppError::NoWindows)
        ));
        let scene = Scene::new(
            ExtentPx {
                width: 1,
                height: 1,
            }
            .bounds()
            .unwrap(),
        )
        .unwrap();
        let options = WindowOptions {
            width: 0,
            ..WindowOptions::default()
        };
        let background = Rgb {
            red: 0,
            green: 0,
            blue: 0,
        };
        let windows = vec![SceneWindow {
            options,
            scene,
            layout: None,
            background,
        }];
        assert!(matches!(
            run_scene_windows(windows),
            Err(SceneAppError::WindowSizeZero { index: 0 })
        ));
    }
}
