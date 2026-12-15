//! Ordinary runner's parented file selector. The future lives with its window;
//! a wake carries no result and cannot deliver it to a different window.

use super::*;
use std::{
    future::Future,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll, Wake, Waker},
};

pub(super) type ChoiceFuture = Pin<Box<dyn Future<Output = FileChoice>>>;

pub(super) struct FilePicker {
    pub(super) id: DialogId,
    pub(super) future: ChoiceFuture,
}

impl FilePicker {
    pub(super) fn new(id: DialogId, request: FileDialog, window: &Window) -> Self {
        let picker = rfd::AsyncFileDialog::new().set_parent(window);
        let future = Box::pin(async move {
            let result = match request {
                FileDialog::Open { title } => picker.set_title(title).pick_file().await,
                FileDialog::Save {
                    title,
                    suggested_name,
                } => {
                    picker
                        .set_title(title)
                        .set_file_name(suggested_name)
                        .save_file()
                        .await
                }
            };
            result.map_or(FileChoice::NoSelection, |file| {
                FileChoice::Selected(file.path().to_owned())
            })
        });
        Self { id, future }
    }
}

struct PickerWake(winit::event_loop::EventLoopProxy<NativeEvent>, WindowId);
impl Wake for PickerWake {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        let _ = self.0.send_event(NativeEvent::PollFilePicker(self.1));
    }
}

impl Panel {
    pub(super) fn start_file_picker(
        &mut self,
        id: DialogId,
        request: FileDialog,
        make: impl FnOnce(&Self, DialogId, FileDialog) -> FilePicker,
    ) -> Result<(), SceneAppError> {
        debug_assert!(self.file_picker.is_none());
        self.modifiers = ModifiersState::empty();
        self.apply_input(Input::WindowFocused { focused: false })?;
        self.file_picker = Some(make(self, id, request));
        Ok(())
    }
    pub(super) fn poll_file_picker(&mut self, waker: &Waker) -> Option<(DialogId, FileChoice)> {
        let picker = self.file_picker.as_mut()?;
        match picker.future.as_mut().poll(&mut Context::from_waker(waker)) {
            Poll::Pending => None,
            Poll::Ready(choice) => {
                let id = picker.id;
                self.file_picker = None;
                Some((id, choice))
            }
        }
    }
}

impl App {
    pub(super) fn poll_file_picker(
        &mut self,
        event_loop: &ActiveEventLoop,
        id: WindowId,
    ) -> Result<(), SceneAppError> {
        let Some(index) = self.panels.iter().position(|panel| {
            panel
                .native
                .as_ref()
                .is_some_and(|surface| surface.window().id() == id)
        }) else {
            return Ok(());
        };
        let waker = Waker::from(Arc::new(PickerWake(
            self.event_proxy.as_ref().expect("event loop proxy").clone(),
            id,
        )));
        if let Some(complete) = self.panels[index].poll_file_picker(&waker) {
            self.deliver_desktop_event(event_loop, index, Some(complete))?;
        }
        Ok(())
    }
}
