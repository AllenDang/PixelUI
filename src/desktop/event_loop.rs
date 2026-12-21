//! winit lifecycle, scheduling, and application callbacks.

use super::*;

// Native events name the window, not its current position in the panel Vec.
// An absent ID must never fall back to a different live panel.
pub(super) fn live_window_index(
    identities: impl IntoIterator<Item = Option<WindowId>>,
    id: WindowId,
) -> Option<usize> {
    identities.into_iter().position(|live| live == Some(id))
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
                            self.event_proxy.as_ref().expect("event loop proxy").clone(),
                        ));
                        window.set_visible(true);
                    }
                }
            }
            #[cfg(feature = "widgets")]
            if let Some(callback) = &mut self.ui_events {
                let proxy = self.event_proxy.as_ref().expect("event loop proxy");
                for panel in &mut self.panels {
                    if panel.ui_inbox.is_none() {
                        panel.ui_inbox = Some(ui_sender::Inbox::open(proxy.clone()));
                        panel.deliver_ui(callback, ui_sender::Incoming::Ready)?;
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
            #[cfg(feature = "widgets")]
            {
                panel.ui_inbox = None;
            }
            #[cfg(feature = "desktop-services")]
            {
                panel.file_picker = None;
            }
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
        let Some(index) = live_window_index(self.panels.iter().map(Panel::native_window_id), id)
        else {
            return;
        };
        #[cfg(all(feature = "perf-tools", target_os = "macos"))]
        footprint::event(&event);
        #[cfg(all(feature = "desktop-services", target_os = "linux"))]
        if let Some(wayland) = &mut self.wayland {
            wayland.begin_input(id, &event);
        }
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
        #[cfg(feature = "desktop-services")]
        let clipboard = self.desktop_events.is_some();
        #[cfg(not(feature = "desktop-services"))]
        let clipboard = false;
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
        } else if let Err(error) = self.panels[index].event(event, clipboard) {
            self.error = Some(error);
            event_loop.exit();
        } else if let Err(error) = self.deliver_event(event_loop, index) {
            self.error = Some(error);
            event_loop.exit();
        }
        #[cfg(all(feature = "desktop-services", target_os = "linux"))]
        if let Some(wayland) = &mut self.wayland {
            wayland.end_input();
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
                .filter_map(|panel| {
                    let idle = panel.reclaim_quiet_raster(now);
                    let retry = panel
                        .native
                        .as_mut()
                        .and_then(|surface| surface.next_retry(now));
                    idle.into_iter().chain(retry).min()
                })
                .min();
            if let Some(next) = next {
                event_loop.set_control_flow(ControlFlow::WaitUntil(next));
            }
        }
        #[cfg(all(feature = "desktop-services", target_os = "linux"))]
        {
            self.pump_data_device();
            if let Err(error) = self.deliver_ready_cuts(event_loop) {
                self.error = Some(error);
                event_loop.exit();
                return;
            }
            if let Some(wayland) = &mut self.wayland {
                wayland.finish_input_batch();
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
        // winit 0.30.13 treats even EAGAIN as fatal when it next flushes
        // this same display. Hand it a drained output queue after callbacks.
        #[cfg(all(feature = "desktop-services", target_os = "linux"))]
        if self.error.is_none()
            && let Some(wayland) = &self.wayland
            && let Err(error) = wayland.flush_before_host()
        {
            self.error = Some(SceneAppError::Desktop(error));
            event_loop.exit();
        }
    }

    #[cfg(feature = "widgets")]
    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: NativeEvent) {
        match event {
            NativeEvent::UiMessage(event) => {
                if self.error.is_none()
                    && let Some(callback) = &mut self.ui_events
                    && let Some(panel) = self.panels.iter_mut().find(|panel| {
                        panel
                            .ui_inbox
                            .as_ref()
                            .is_some_and(|inbox| inbox.accepts(&event))
                    })
                    && let Err(error) = panel.deliver_ui(callback, event.into_incoming())
                {
                    self.error = Some(error);
                    event_loop.exit();
                }
            }
            #[cfg(feature = "accessibility")]
            NativeEvent::Accessibility(event) => self.accessibility_event(event_loop, event),
            #[cfg(feature = "desktop-services")]
            NativeEvent::PollFilePicker(id) => {
                if let Err(error) = self.poll_file_picker(event_loop, id) {
                    self.error = Some(error);
                    event_loop.exit();
                }
            }
            #[cfg(all(target_os = "macos", feature = "screen-color"))]
            NativeEvent::ScreenColorComplete(window, id, choice) => {
                if self
                    .screen_sampler
                    .as_ref()
                    .is_some_and(|active| active.window == window && active.id == id)
                {
                    self.screen_sampler.take();
                    if self.error.is_none()
                        && let Some(index) = self
                            .panels
                            .iter()
                            .position(|panel| panel.native_window_id() == Some(window))
                        && let Err(error) = self.deliver_desktop_event(
                            event_loop,
                            index,
                            Some(DesktopEvent::ScreenColorComplete { id, choice }),
                        )
                    {
                        self.error = Some(error);
                        event_loop.exit();
                    }
                }
            }
        }
    }
}

#[cfg(feature = "accessibility")]
impl App {
    fn accessibility_event(&mut self, event_loop: &ActiveEventLoop, event: accesskit_winit::Event) {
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
                panel.apply_ax_action(request, window.scale_factor());
                if panel.frame_pending() {
                    panel
                        .native
                        .as_ref()
                        .expect("live panel")
                        .window()
                        .request_redraw();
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

impl Panel {
    fn native_window_id(&self) -> Option<WindowId> {
        self.native.as_ref().map(|surface| surface.window().id())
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

    #[cfg(all(feature = "desktop-services", target_os = "linux"))]
    fn deliver_ready_cuts(&mut self, event_loop: &ActiveEventLoop) -> Result<(), SceneAppError> {
        #[cfg(feature = "text-widgets")]
        for index in 0..self.panels.len() {
            let panel = &mut self.panels[index];
            if let Some(window) = panel.native_window_id()
                && let Some(state) = &mut panel.widgets
                && state.ready_clipboard_cut()
            {
                let wayland = self.wayland.as_ref();
                state.finish_clipboard_cut_checked(&mut panel.model.scene, |write| {
                    write.is_synchronous()
                        || wayland.is_some_and(|service| service.allows_cut(window, write))
                });
                self.deliver_desktop_event(event_loop, index, None)?;
            }
        }
        #[cfg(not(feature = "text-widgets"))]
        let _ = event_loop;
        Ok(())
    }

    fn deliver_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _index: usize,
    ) -> Result<(), SceneAppError> {
        #[cfg(feature = "desktop-services")]
        if self.desktop_events.is_some() {
            return self.deliver_desktop_event(_event_loop, _index, None);
        }
        #[cfg(feature = "widgets")]
        if let Some(callback) = &mut self.ui_events {
            let panel = &mut self.panels[_index];
            if let Some(event) = panel
                .widgets
                .as_mut()
                .and_then(|state| state.pending.take())
            {
                panel.deliver_ui(callback, ui_sender::Incoming::Widget(event))?;
            }
            return Ok(());
        }
        #[cfg(feature = "widgets")]
        if let Some(callback) = &mut self.widget_events {
            let panel = &mut self.panels[_index];
            if panel.dispatch_widget(callback)?
                && panel.frame_pending()
                && let Some(surface) = &panel.native
            {
                surface.window().request_redraw();
            }
        }
        Ok(())
    }

    #[cfg(feature = "desktop-services")]
    pub(super) fn deliver_desktop_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        index: usize,
        complete: Option<DesktopEvent>,
    ) -> Result<(), SceneAppError> {
        let screen_color = services::screen_color::ScreenAccess {
            #[cfg(all(target_os = "macos", feature = "screen-color"))]
            busy: self.screen_sampler.is_some(),
            available: cfg!(all(target_os = "macos", feature = "screen-color")),
            ..Default::default()
        };
        let panel = &mut self.panels[index];
        let was_pending = panel.file_picker.is_some();
        let mut local = panel.desktop_events.take();
        let callback = local
            .as_deref_mut()
            .or(self.desktop_events.as_deref_mut())
            .expect("desktop handler");
        let reply = panel.deliver_desktop(
            event_loop,
            callback,
            complete,
            &mut self.clipboard,
            screen_color,
            #[cfg(target_os = "linux")]
            self.wayland.as_mut(),
        );
        panel.desktop_events = local;
        let services::DesktopReply {
            window: next,
            sample,
        } = reply?;
        if !was_pending
            && panel.file_picker.is_some()
            && let Some(id) = panel.native_window_id()
        {
            let _ = self
                .event_proxy
                .as_ref()
                .expect("event loop proxy")
                .send_event(NativeEvent::PollFilePicker(id));
        }
        #[cfg(all(target_os = "macos", feature = "screen-color"))]
        if let Some(id) = sample
            && let Some(window) = panel.native_window_id()
        {
            panel.apply_input(Input::WindowFocused { focused: false })?;
            let proxy = self.event_proxy.as_ref().expect("event loop proxy").clone();
            self.screen_sampler = services::screen_color::macos::Active::start(window, id, proxy);
            if self.screen_sampler.is_none() {
                return self.deliver_desktop_event(
                    event_loop,
                    index,
                    Some(DesktopEvent::ScreenColorComplete {
                        id,
                        choice: ScreenColorChoice::NoSelection,
                    }),
                );
            }
        }
        #[cfg(not(all(target_os = "macos", feature = "screen-color")))]
        let _ = sample;
        if let Some(next) = next {
            let services::PendingWindow { window, handler } = *next;
            let mut panel = Panel::from_verified_widget(window);
            panel.desktop_events = Some(handler);
            self.panels.push(panel);
            self.resumed(event_loop);
        }
        Ok(())
    }
}
