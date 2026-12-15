//! Typed background messages for the native widget loop.

use std::{
    any::Any,
    marker::PhantomData,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use winit::event_loop::EventLoopProxy;

use super::*;

/// A notification delivered synchronously on the UI thread.
#[derive(Debug)]
pub enum UiEvent<T> {
    /// A window is ready. Start background work here; a resumed window gets a new sender.
    Ready,
    Widget(WidgetMessage),
    Message(T),
}

/// An undelivered message, returned intact to the caller.
#[derive(Debug, PartialEq, Eq)]
pub enum UiSendError<T> {
    Full(T),
    Closed(T),
}

/// A cloneable background sender scoped to one live window.
pub struct UiSender<T> {
    route: Route,
    marker: PhantomData<fn(T)>,
}

impl<T> Clone for UiSender<T> {
    fn clone(&self) -> Self {
        Self {
            route: self.route.clone(),
            marker: PhantomData,
        }
    }
}

impl<T: Send + 'static> UiSender<T> {
    /// Queue a message and wake the UI without waiting for the callback or queue space.
    /// Up to 64 messages may be pending per window. A concurrent close can discard an accepted message.
    pub fn try_send(&self, message: T) -> Result<(), UiSendError<T>> {
        post(&self.route.mailbox, message, |event| {
            self.route
                .proxy
                .send_event(NativeEvent::UiMessage(event))
                .map_err(|error| match error.0 {
                    NativeEvent::UiMessage(event) => event,
                    #[cfg(any(feature = "accessibility", feature = "desktop-services"))]
                    _ => unreachable!("sent a UI event"),
                })
        })
    }
}

/// Run widget windows with typed messages from threads or async runtimes.
/// Clone the sender supplied to `on_event` to move it into a background task.
/// This runner does not provide the managed desktop services.
pub fn run_interactive_windows_with_messages<T: Send + 'static>(
    windows: Vec<WidgetWindow>,
    mut on_event: impl FnMut(
        UiEvent<T>,
        &UiSender<T>,
        &mut Scene,
        &mut Widgets,
    ) -> Result<(), WidgetError>
    + 'static,
) -> Result<(), SceneAppError> {
    let mut app = App::new(widget_panels(windows)?);
    app.ui_events = Some(Box::new(move |event, route, scene, widgets| {
        let event = match event {
            Incoming::Ready => UiEvent::Ready,
            Incoming::Widget(event) => UiEvent::Widget(event),
            Incoming::Message(message) => UiEvent::Message(unpack(message)),
        };
        let sender = UiSender {
            route: route.clone(),
            marker: PhantomData,
        };
        on_event(event, &sender, scene, widgets)
    }));
    app.run()
}

const CAPACITY: usize = 64;
const CLOSED: usize = usize::MAX;
type Payload = Box<dyn Any + Send>;

fn unpack<T: Send + 'static>(message: Payload) -> T {
    *message
        .downcast::<T>()
        .expect("message belongs to the window's typed runner")
}

#[derive(Default)]
struct Mailbox(AtomicUsize);

impl Mailbox {
    fn close(&self) {
        self.0.store(CLOSED, Ordering::Release);
    }
}

// Every event owns exactly one reservation, released even if winit drops the
// event without delivery. A single atomic holds both the quota and close state.
struct Permit(Arc<Mailbox>);

impl Drop for Permit {
    fn drop(&mut self) {
        let _ = self
            .0
            .0
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                if count == CLOSED {
                    None
                } else {
                    Some(count - 1)
                }
            });
    }
}

pub(super) struct Envelope {
    permit: Permit,
    message: Payload,
}

impl Envelope {
    pub(super) fn into_incoming(self) -> Incoming {
        Incoming::Message(self.message)
    }
}

fn post<T: Send + 'static>(
    mailbox: &Arc<Mailbox>,
    message: T,
    enqueue: impl FnOnce(Envelope) -> Result<(), Envelope>,
) -> Result<(), UiSendError<T>> {
    match mailbox
        .0
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |count| {
            (count < CAPACITY).then(|| count + 1)
        }) {
        Err(CLOSED) => return Err(UiSendError::Closed(message)),
        Err(_) => return Err(UiSendError::Full(message)),
        Ok(_) => {}
    }
    let envelope = Envelope {
        permit: Permit(mailbox.clone()),
        message: Box::new(message),
    };
    enqueue(envelope).map_err(|event| {
        mailbox.close();
        UiSendError::Closed(unpack(event.message))
    })
}

#[derive(Clone)]
pub(super) struct Route {
    proxy: EventLoopProxy<NativeEvent>,
    mailbox: Arc<Mailbox>,
}

// Only the current window owns the inbox guard; a sender clone never keeps the
// destination alive. Arc identity also rejects stale events after native ID reuse.
pub(super) struct Inbox(Route);

impl Inbox {
    pub(super) fn open(proxy: EventLoopProxy<NativeEvent>) -> Self {
        Self(Route {
            proxy,
            mailbox: Arc::new(Mailbox::default()),
        })
    }

    pub(super) fn accepts(&self, event: &Envelope) -> bool {
        Arc::ptr_eq(&self.0.mailbox, &event.permit.0)
    }
}

impl Drop for Inbox {
    fn drop(&mut self) {
        self.0.mailbox.close();
    }
}

pub(super) enum Incoming {
    Ready,
    Widget(WidgetMessage),
    Message(Payload),
}

pub(super) type Callback =
    dyn FnMut(Incoming, &Route, &mut Scene, &mut Widgets) -> Result<(), WidgetError>;

impl Panel {
    pub(super) fn deliver_ui(
        &mut self,
        callback: &mut Callback,
        event: Incoming,
    ) -> Result<(), SceneAppError> {
        if let (Some(Inbox(route)), Some(widgets), Some(_)) =
            (&self.ui_inbox, &mut self.widgets, &self.native)
        {
            callback(event, route, &mut self.model.scene, &mut widgets.widgets)
                .map_err(SceneAppError::Widget)?;
            self.reconcile_model_input();
            if self.frame_pending()
                && let Some(surface) = &self.native
            {
                surface.window().request_redraw();
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
