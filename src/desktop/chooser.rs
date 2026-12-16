//! Parented file selection. Closing a panel drops its result receiver, not
//! the native resources still needed by a backend worker.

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
    #[cfg(target_os = "macos")]
    pub(super) fn new(
        id: DialogId,
        request: FileDialog,
        window: &Arc<Window>,
        _display: OwnedDisplayHandle,
    ) -> Self {
        let picker = rfd::AsyncFileDialog::new().set_parent(&**window);
        let future = Box::pin(async move {
            let (title, mode, directory, filters) = request.into_parts();
            let mut picker = picker.set_title(title);
            if let Some(directory) = directory {
                picker = picker.set_directory(directory);
            }
            for filter in filters {
                picker = picker.add_filter(filter.name, &filter.extensions);
            }
            match mode {
                FileDialogMode::Open => picker
                    .pick_file()
                    .await
                    .map_or(FileChoice::NoSelection, |file| {
                        FileChoice::Selected(file.path().to_owned())
                    }),
                FileDialogMode::Save { suggested_name } => picker
                    .set_file_name(suggested_name)
                    .save_file()
                    .await
                    .map_or(FileChoice::NoSelection, |file| {
                        FileChoice::Selected(file.path().to_owned())
                    }),
                FileDialogMode::OpenMultiple => {
                    FileChoice::files(picker.pick_files().await.map(|files| {
                        files
                            .into_iter()
                            .map(|file| file.path().to_owned())
                            .collect()
                    }))
                }
                FileDialogMode::Folder => picker
                    .pick_folder()
                    .await
                    .map_or(FileChoice::NoSelection, |file| {
                        FileChoice::SelectedFolder(file.path().to_owned())
                    }),
            }
        });
        Self { id, future }
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn new(
        id: DialogId,
        request: FileDialog,
        window: &Arc<Window>,
        display: OwnedDisplayHandle,
    ) -> Self {
        let parent = window.clone();
        let future = Box::pin(async move {
            // The synchronous rfd call's raw handles never outlive these
            // owned handles, even if the panel drops its receiver or exits.
            worker(move || {
                let _display = display;
                let choice = request.choose(&*parent);
                drop(parent);
                choice
            })
            .await
        });
        Self { id, future }
    }
}

#[cfg(any(not(target_os = "macos"), test))]
fn worker(run: impl FnOnce() -> FileChoice + Send + 'static) -> impl Future<Output = FileChoice> {
    use std::{
        panic::{AssertUnwindSafe, catch_unwind},
        sync::Mutex,
    };
    #[derive(Default)]
    struct State {
        result: Option<FileChoice>,
        waker: Option<Waker>,
    }
    let state = Arc::new(Mutex::new(State::default()));
    let sender = state.clone();
    if std::thread::Builder::new()
        .name("pixelui-file-picker".into())
        .spawn(move || {
            let choice = catch_unwind(AssertUnwindSafe(run)).unwrap_or(FileChoice::NoSelection);
            let wake = {
                let mut state = sender.lock().expect("file picker result");
                state.result = Some(choice);
                state.waker.take()
            };
            if let Some(wake) = wake {
                wake.wake();
            }
        })
        .is_err()
    {
        state.lock().expect("file picker result").result = Some(FileChoice::NoSelection);
    }
    std::future::poll_fn(move |cx| {
        let mut state = state.lock().expect("file picker result");
        if let Some(result) = state.result.take() {
            Poll::Ready(result)
        } else {
            state.waker = Some(cx.waker().clone());
            Poll::Pending
        }
    })
}

#[test]
fn dropping_a_picker_result_does_not_release_the_workers_parent() {
    use std::{sync::mpsc, time::Duration};
    let parent = Arc::new(());
    let retained = parent.clone();
    let witness = Arc::downgrade(&parent);
    let (resume, wait) = mpsc::channel();
    let (done, finished) = mpsc::channel();
    let receiver = worker(move || {
        wait.recv().unwrap();
        drop(retained);
        done.send(()).unwrap();
        FileChoice::NoSelection
    });
    drop(receiver);
    drop(parent);
    assert!(witness.upgrade().is_some());
    resume.send(()).unwrap();
    finished.recv_timeout(Duration::from_secs(3)).unwrap();
    assert!(witness.upgrade().is_none());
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
        if let Some((id, choice)) = self.panels[index].poll_file_picker(&waker) {
            self.deliver_desktop_event(
                event_loop,
                index,
                Some(DesktopEvent::DialogComplete { id, choice }),
            )?;
        }
        Ok(())
    }
}
