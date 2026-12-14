//! Connect the known NSView subclass to AccessKit without dynamic subclassing.
use super::view::{View, wake};
use accesskit::{ActionHandler, ActionRequest, ActivationHandler, TreeUpdate};
use accesskit_macos::Adapter;
use objc2::{
    DeclaredClass,
    rc::{Retained, WeakId},
};
use objc2_foundation::{MainThreadMarker, NSArray, NSObject, NSPoint};

struct Snapshot<'a>(&'a View);
impl ActivationHandler for Snapshot<'_> {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        self.0
            .ivars()
            .frame
            .try_borrow_mut()
            .ok()?
            .accessibility_tree()
    }
}

struct Requests(WeakId<View>);
impl ActionHandler for Requests {
    fn do_action(&mut self, request: ActionRequest) {
        if let Some(view) = self.0.load()
            && !view.ivars().closed.get()
            && !view.ivars().modal.get()
            && let Ok(mut frame) = view.ivars().frame.try_borrow_mut()
        {
            let before = frame.text_node();
            frame.accessibility_action(request);
            let lost_ime_owner = before.is_some() && before != frame.text_node();
            drop(frame);
            if lost_ime_owner {
                view.discard_native();
            }
            if let Some(mtm) = MainThreadMarker::new() {
                wake(mtm);
            }
        }
    }
}

pub(super) fn attach(view: &Retained<View>) {
    let pointer = Retained::as_ptr(view).cast_mut().cast();
    // SAFETY: the already initialized main-thread NSView will own its adapter.
    // The adapter retains only weak references back to the view.
    view.ivars().ax.replace(Some(unsafe {
        Adapter::new(pointer, false, Requests(WeakId::from_id(view)))
    }));
}

pub(super) fn children(view: &View) -> *mut NSArray<NSObject> {
    query(view, |adapter, snapshot| adapter.view_children(snapshot))
}

pub(super) fn focused(view: &View) -> *mut NSObject {
    query(view, |adapter, snapshot| adapter.focus(snapshot))
}

pub(super) fn hit(view: &View, point: NSPoint) -> *mut NSObject {
    query(view, |adapter, snapshot| adapter.hit_test(point, snapshot))
}

fn query<T: Default>(view: &View, get: impl FnOnce(&mut Adapter, &mut Snapshot<'_>) -> T) -> T {
    let state = view.ivars();
    // The view may still be retained by AppKit after windowWillClose. End
    // publication at logical close rather than at the last native reference.
    if state.closed.get() {
        return T::default();
    }
    state
        .ax
        .try_borrow_mut()
        .ok()
        .and_then(|mut slot| Some(get(slot.as_mut()?, &mut Snapshot(view))))
        .unwrap_or_default()
}

pub(super) fn update(view: &View, dirty: bool, focus: Option<bool>) {
    if view.ivars().closed.get() {
        return;
    }
    let events = {
        let mut adapter = view.ivars().ax.borrow_mut();
        let Some(adapter) = adapter.as_mut() else {
            return;
        };
        let tree_events = if dirty {
            adapter.update_if_active(|| {
                Snapshot(view)
                    .request_initial_tree()
                    .expect("arranged AX tree")
            })
        } else {
            None
        };
        (
            tree_events,
            focus.and_then(|focused| adapter.update_view_focus_state(focused)),
        )
    };
    // AppKit notifications can make synchronous AX queries. No adapter/frame
    // borrow is held when raising either batch.
    for events in [events.0, events.1].into_iter().flatten() {
        if view.ivars().closed.get() {
            break;
        }
        events.raise();
    }
}
