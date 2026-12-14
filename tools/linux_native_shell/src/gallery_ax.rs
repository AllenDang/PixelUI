//! Measure the upstream Unix adapter with the native shell before replacing its transport.
use accesskit::{ActionHandler, ActionRequest, Rect};
#[cfg(not(feature = "gallery-gio-probe"))]
use accesskit::{ActivationHandler, DeactivationHandler, TreeUpdate};
#[cfg(not(feature = "gallery-gio-probe"))]
use accesskit_unix::Adapter;
#[cfg(feature = "gallery-gio-probe")]
mod gio;
use crate::wake::Wake;
use pixelui::desktop::NativeWidgetFrame;
use std::{
    collections::VecDeque,
    io,
    os::fd::{AsRawFd, RawFd},
    sync::{Arc, Mutex, Weak},
};

pub(crate) enum Event {
    Snapshot,
    Action(ActionRequest),
}

type Inbox = Mutex<VecDeque<(u64, Event)>>;

pub(crate) struct Mailbox {
    inbox: Arc<Inbox>,
    wake: Wake,
    next_id: u64,
    #[cfg(feature = "gallery-gio-probe")]
    gio: gio::Transport,
}

impl Mailbox {
    pub(crate) fn new() -> io::Result<Self> {
        Ok(Self {
            inbox: Arc::default(),
            wake: Wake::new()?,
            next_id: 0,
            #[cfg(feature = "gallery-gio-probe")]
            gio: gio::Transport::new("PixelUI Gallery"),
        })
    }

    pub(crate) fn fd(&self) -> RawFd {
        self.wake.as_raw_fd()
    }

    pub(crate) fn take(&mut self) -> io::Result<Option<(u64, Event)>> {
        self.wake.drain()?;
        Ok(self.inbox.lock().unwrap().pop_front())
    }

    fn route(&mut self) -> Route {
        self.next_id = self
            .next_id
            .checked_add(1)
            .expect("AX window identity exhausted");
        Route {
            id: self.next_id,
            inbox: Arc::downgrade(&self.inbox),
            wake: self.wake.clone(),
        }
    }

    pub(crate) fn attach(&mut self) -> WindowAdapter {
        let route = self.route();
        let id = route.id;
        #[cfg(feature = "gallery-gio-probe")]
        let adapter = self.gio.window(route, |route| route.send(Event::Snapshot));
        #[cfg(not(feature = "gallery-gio-probe"))]
        let adapter = Adapter::new(route.clone(), route, NoDeactivationCache);
        WindowAdapter {
            id,
            adapter,
            #[cfg(not(feature = "gallery-gio-probe"))]
            focused: false,
        }
    }
}

pub(crate) struct WindowAdapter {
    pub(crate) id: u64,
    #[cfg(feature = "gallery-gio-probe")]
    adapter: gio::Window<Route>,
    #[cfg(not(feature = "gallery-gio-probe"))]
    adapter: Adapter,
    #[cfg(not(feature = "gallery-gio-probe"))]
    focused: bool,
}

impl WindowAdapter {
    pub(crate) fn bounds(&mut self, rect: Rect) {
        // This shell only reports client bounds (no foreign WM frame extents).
        #[cfg(feature = "gallery-gio-probe")]
        self.adapter.bounds(rect);
        #[cfg(not(feature = "gallery-gio-probe"))]
        self.adapter.set_root_window_bounds(rect, rect);
    }

    #[cfg(feature = "gallery-gio-probe")]
    pub(crate) fn update(&mut self, frame: &mut NativeWidgetFrame, initial: bool) {
        self.adapter.update(
            frame.accessibility_focused(),
            initial || frame.accessibility_changed(),
            || frame.accessibility_tree(),
        );
    }

    #[cfg(not(feature = "gallery-gio-probe"))]
    pub(crate) fn update(&mut self, frame: &mut NativeWidgetFrame, initial: bool) {
        let focused = frame.accessibility_focused();
        if initial || frame.accessibility_changed() || focused != self.focused {
            self.adapter
                .update_if_active(|| frame.accessibility_tree().expect("arranged AX frame"));
        }
        if focused != self.focused {
            self.focused = focused;
            self.adapter.update_window_focus_state(focused);
        }
    }
}

#[derive(Clone)]
struct Route {
    id: u64,
    inbox: Weak<Inbox>,
    wake: Wake,
}

impl Route {
    fn send(&self, event: Event) {
        let Some(inbox) = self.inbox.upgrade() else {
            return;
        };
        inbox.lock().unwrap().push_back((self.id, event));
        let _ = self.wake.notify();
    }
}

#[cfg(not(feature = "gallery-gio-probe"))]
impl ActivationHandler for Route {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        self.send(Event::Snapshot);
        None
    }
}

impl ActionHandler for Route {
    fn do_action(&mut self, request: ActionRequest) {
        self.send(Event::Action(request));
    }
}

#[cfg(not(feature = "gallery-gio-probe"))]
struct NoDeactivationCache;
#[cfg(not(feature = "gallery-gio-probe"))]
impl DeactivationHandler for NoDeactivationCache {
    fn deactivate_accessibility(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_wake_counter_never_loses_a_request_or_aliases_window_ids() {
        let mut mailbox = Mailbox::new().unwrap();
        let closed = mailbox.route();
        let survivor = mailbox.route();
        assert_ne!(closed.id, survivor.id);
        survivor.wake.fill_for_test().unwrap();
        for _ in 0..1024 {
            closed.send(Event::Snapshot);
        }
        survivor.send(Event::Snapshot);
        for _ in 0..1024 {
            assert!(
                matches!(mailbox.take().unwrap(), Some((id, Event::Snapshot)) if id == closed.id)
            );
        }
        assert!(
            matches!(mailbox.take().unwrap(), Some((id, Event::Snapshot)) if id == survivor.id)
        );
        assert!(mailbox.take().unwrap().is_none());
    }
}
