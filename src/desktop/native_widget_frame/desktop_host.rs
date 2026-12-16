//! Experimental driver for the same application callbacks as the winit runner.
use super::*;
use crate::text::TextClipboard;

/// The application owns one callback for its initial windows; newly opened
/// windows carry only their own scoped callback.
#[derive(Default)]
pub struct NativeDesktopHost {
    initial_handler: Option<Box<DesktopCallback>>,
}

#[doc(hidden)]
pub struct NativeInitialFrames(std::vec::IntoIter<WidgetWindow>);

impl Iterator for NativeInitialFrames {
    type Item = Box<NativeWidgetFrame>;

    fn next(&mut self) -> Option<Self::Item> {
        let (model, widgets) = verified_widget_parts(self.0.next()?);
        let mut frame = Box::new(NativeWidgetFrame::from_parts(model, widgets));
        frame.initial_callback = true;
        Some(frame)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }
}

impl ExactSizeIterator for NativeInitialFrames {}

#[cfg(target_os = "linux")]
#[derive(Default)]
pub struct NativeX11SystemClipboard(Option<arboard::Clipboard>);

#[cfg(target_os = "linux")]
impl TextClipboard for NativeX11SystemClipboard {
    type Error = DesktopError;

    fn read_text(&mut self) -> Result<Option<String>, Self::Error> {
        services::SystemClipboard(&mut self.0).read_text()
    }

    fn write_text(&mut self, text: &str) -> Result<(), Self::Error> {
        services::SystemClipboard(&mut self.0).write_text(text)
    }
}

#[cfg(target_os = "macos")]
pub struct AppKitOutcome {
    pub window: Option<Box<NativeWidgetFrame>>,
    pub sheet: Option<(DialogId, FileDialog)>,
}

#[cfg(target_os = "macos")]
enum AppKitDispatch {
    Pending(Option<FileEvent>),
    Complete(DialogId, FileChoice),
}

impl NativeDesktopHost {
    pub fn open(
        window: WidgetWindow,
        handler: impl FnMut(
            DesktopEvent,
            &mut Scene,
            &mut Widgets,
            &mut DesktopAccess<'_>,
        ) -> Result<(), DesktopError>
        + 'static,
    ) -> Result<Box<NativeWidgetFrame>, SceneAppError> {
        let mut frame = Box::new(NativeWidgetFrame::new(window)?);
        frame.handler = Some(Box::new(handler));
        Ok(frame)
    }

    /// Prepare the same initial window set and shared callback as the ordinary
    /// desktop runner. Validate the entire set before attaching any native window.
    pub fn initial_windows(
        windows: Vec<WidgetWindow>,
        handler: Box<DesktopCallback>,
    ) -> Result<(Self, NativeInitialFrames), SceneAppError> {
        // Match the ordinary runner's error order: verify widget bindings for
        // every window before validating sizes. Box each validated frame only
        // as the shell consumes it rather than allocating a second window list.
        for window in &windows {
            window.validate().map_err(SceneAppError::Widget)?;
        }
        validate_window_options(windows.iter().map(|window| &window.view.options))?;
        Ok((
            Self {
                initial_handler: Some(handler),
            },
            NativeInitialFrames(windows.into_iter()),
        ))
    }

    #[cfg(target_os = "macos")]
    pub fn appkit_windows(
        windows: Vec<WidgetWindow>,
        handler: Box<DesktopCallback>,
    ) -> Result<(Self, impl ExactSizeIterator<Item = Box<NativeWidgetFrame>>), SceneAppError> {
        Self::initial_windows(windows, handler)
    }

    /// The shell retains the parent through the synchronous native chooser.
    #[cfg(target_os = "linux")]
    pub fn choose_file(
        request: FileDialog,
        parent: &(impl raw_window_handle::HasWindowHandle + raw_window_handle::HasDisplayHandle),
    ) -> FileChoice {
        request.choose(parent)
    }

    /// Consumes only a pending event, not raw native input. A requested window
    /// is returned as validated retained data so the shell can attach it later.
    #[cfg(target_os = "linux")]
    pub fn dispatch_x11(
        &mut self,
        frame: &mut NativeWidgetFrame,
        file: Option<FileEvent>,
        clipboard: &mut dyn TextClipboard<Error = DesktopError>,
        choose: impl FnOnce(FileDialog) -> (FileChoice, bool),
    ) -> Result<Option<Box<NativeWidgetFrame>>, SceneAppError> {
        self.dispatch_wayland(frame, file, Some(clipboard), choose)
    }

    #[cfg(target_os = "macos")]
    pub fn dispatch_appkit(
        &mut self,
        frame: &mut NativeWidgetFrame,
        file: Option<FileEvent>,
        clipboard: &mut dyn TextClipboard<Error = DesktopError>,
    ) -> Result<AppKitOutcome, SceneAppError> {
        self.deliver_appkit(frame, AppKitDispatch::Pending(file), clipboard)
    }

    #[cfg(target_os = "macos")]
    pub fn complete_appkit(
        &mut self,
        frame: &mut NativeWidgetFrame,
        id: DialogId,
        choice: FileChoice,
        clipboard: &mut dyn TextClipboard<Error = DesktopError>,
    ) -> Result<Option<Box<NativeWidgetFrame>>, SceneAppError> {
        self.deliver_appkit(frame, AppKitDispatch::Complete(id, choice), clipboard)
            .map(|outcome| outcome.window)
    }

    #[cfg(target_os = "macos")]
    fn deliver_appkit(
        &mut self,
        frame: &mut NativeWidgetFrame,
        source: AppKitDispatch,
        clipboard: &mut dyn TextClipboard<Error = DesktopError>,
    ) -> Result<AppKitOutcome, SceneAppError> {
        let previous = frame.text_node();
        let epoch = frame.appkit_text_epoch();
        let handler = if frame.initial_callback {
            &mut self.initial_handler
        } else {
            &mut frame.handler
        };
        let Some(handler) = handler.as_mut() else {
            return Ok(AppKitOutcome {
                window: None,
                sheet: None,
            });
        };
        let mut access = Self::access(
            Some(clipboard),
            Capabilities {
                text_clipboard: true,
                file_drop: true,
                file_dialog_options: false,
            },
        );
        let event = match source {
            AppKitDispatch::Pending(file) => {
                frame
                    .widgets
                    .desktop_event(&mut frame.model.scene, file, &mut access, true)
            }
            AppKitDispatch::Complete(id, choice) => {
                access.can_request = false;
                Some(DesktopEvent::DialogComplete { id, choice })
            }
        };
        if let Some(event) = event {
            let result = handler(
                event,
                &mut frame.model.scene,
                &mut frame.widgets.widgets,
                &mut access,
            );
            if let Some(node) = previous
                && previous == frame.text_node()
                && epoch != frame.appkit_text_epoch()
            {
                frame.widgets.cancel_text(&mut frame.model.scene, node);
            }
            frame.cancel_previous_mark(previous);
            result.map_err(SceneAppError::Desktop)?;
        }
        Ok(AppKitOutcome {
            window: Self::make_child(access.new_window),
            sheet: access.dialog,
        })
    }

    #[cfg(target_os = "linux")]
    pub fn dispatch_wayland(
        &mut self,
        frame: &mut NativeWidgetFrame,
        file: Option<FileEvent>,
        selection: Option<&mut dyn TextClipboard<Error = DesktopError>>,
        choose: impl FnOnce(FileDialog) -> (FileChoice, bool),
    ) -> Result<Option<Box<NativeWidgetFrame>>, SceneAppError> {
        let supported = selection.is_some();
        let access = Self::access(
            selection,
            Capabilities {
                text_clipboard: supported,
                file_drop: supported,
                file_dialog_options: false,
            },
        );
        // Preserve the shell's one-shot chooser without monomorphizing the
        // retained dispatch and completion for each window backend.
        let mut once = Some(choose);
        self.dispatch(frame, file, access, &mut |request| {
            once.take().expect("one chooser per dispatch")(request)
        })
    }

    #[cfg(target_os = "linux")]
    fn dispatch(
        &mut self,
        frame: &mut NativeWidgetFrame,
        file: Option<FileEvent>,
        access: DesktopAccess<'_>,
        choose: &mut dyn FnMut(FileDialog) -> (FileChoice, bool),
    ) -> Result<Option<Box<NativeWidgetFrame>>, SceneAppError> {
        if file.is_none() && !frame.widgets.has_desktop_event() {
            return Ok(None);
        }
        let initial = frame.initial_callback;
        let handler = if initial {
            &mut self.initial_handler
        } else {
            &mut frame.handler
        };
        let Some(mut callback) = handler.take() else {
            return Ok(None);
        };
        let result = Self::deliver(frame, &mut *callback, file, access, choose);
        if initial {
            self.initial_handler = Some(callback);
        } else {
            frame.handler = Some(callback);
        }
        result
    }

    fn access(
        clipboard: Option<services::Selection<'_>>,
        capabilities: Capabilities,
    ) -> DesktopAccess<'_> {
        DesktopAccess {
            capabilities,
            clipboard,
            dialog: None,
            new_window: None,
            screen_color: Default::default(),
            can_request: true,
        }
    }

    #[cfg(target_os = "linux")]
    fn deliver(
        frame: &mut NativeWidgetFrame,
        callback: &mut DesktopCallback,
        file: Option<FileEvent>,
        mut access: DesktopAccess<'_>,
        choose: &mut dyn FnMut(FileDialog) -> (FileChoice, bool),
    ) -> Result<Option<Box<NativeWidgetFrame>>, SceneAppError> {
        let Some(event) =
            frame
                .widgets
                .desktop_event(&mut frame.model.scene, file, &mut access, true)
        else {
            return Ok(None);
        };
        Self::invoke_callback(frame, callback, event, &mut access)?;
        if let Some((id, request)) = access.dialog.take() {
            frame.input(Input::WindowFocused { focused: false }, false)?;
            let (choice, focused) = choose(request);
            frame.input(Input::WindowFocused { focused }, false)?;
            access.can_request = false;
            Self::invoke_callback(
                frame,
                callback,
                DesktopEvent::DialogComplete { id, choice },
                &mut access,
            )?;
        }
        Ok(Self::make_child(access.new_window))
    }

    #[cfg(target_os = "linux")]
    fn invoke_callback(
        frame: &mut NativeWidgetFrame,
        callback: &mut DesktopCallback,
        event: DesktopEvent,
        access: &mut DesktopAccess<'_>,
    ) -> Result<(), SceneAppError> {
        let previous = frame.text_node();
        let result = callback(
            event,
            &mut frame.model.scene,
            &mut frame.widgets.widgets,
            access,
        );
        frame.cancel_previous_mark(previous);
        result.map_err(SceneAppError::Desktop)
    }

    fn make_child(request: Option<Box<services::PendingWindow>>) -> Option<Box<NativeWidgetFrame>> {
        request.map(|request| {
            let services::PendingWindow { window, handler } = *request;
            let (model, widgets) = verified_widget_parts(window);
            let mut child = Box::new(NativeWidgetFrame::from_parts(model, widgets));
            child.handler = Some(handler);
            child
        })
    }
}
