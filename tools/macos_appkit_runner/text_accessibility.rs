//! A main-thread selector probe, not an external VoiceOver/T4 fixture.
use crate::text::Edit;
use crate::view::View;
use objc2::{ClassType, DeclaredClass, msg_send, msg_send_id, rc::Retained, runtime::Bool, sel};
use objc2_foundation::{NSArray, NSObject, NSString};
use std::error::Error;

fn find(
    parent: &NSObject,
    depth: u8,
    test: &impl Fn(&NSObject) -> bool,
) -> Option<Retained<NSObject>> {
    if depth == 0 {
        return None;
    }
    // SAFETY: the parent is the fixture NSView or an element it exposed using
    // AppKit's accessibility protocol on the process main thread.
    let children: Option<Retained<NSArray<NSObject>>> =
        unsafe { msg_send_id![parent, accessibilityChildren] };
    let children = children?;
    for i in 0..children.count() {
        // SAFETY: i is within the retained immutable array's count.
        let child = unsafe { children.objectAtIndex(i) };
        if test(&child) {
            return Some(child);
        }
        if let Some(element) = find(&child, depth - 1, test) {
            return Some(element);
        }
    }
    None
}

fn value(element: &NSObject) -> Option<String> {
    // SAFETY: this is a live accessibility element. The return type may be
    // non-string, so use its actual Objective-C class before borrowing it.
    unsafe {
        let value: Option<Retained<NSObject>> = msg_send_id![element, accessibilityValue];
        let value = value?;
        let is_string: Bool = msg_send![&*value, isKindOfClass: NSString::class()];
        is_string.as_bool().then(|| {
            let ptr = Retained::as_ptr(&value).cast::<NSString>();
            (&*ptr).to_string()
        })
    }
}

fn secure(element: &NSObject) -> bool {
    // SAFETY: queried on a live main-thread accessibility element.
    let subrole: Option<Retained<NSString>> =
        unsafe { msg_send_id![element, accessibilitySubrole] };
    subrole.is_some_and(|text| text.to_string() == "AXSecureTextField")
}

fn writable(element: &NSObject) -> bool {
    // SAFETY: the accessibility object accepts this selector-policy query.
    let allowed: Bool =
        unsafe { msg_send![element, isAccessibilitySelectorAllowed: sel!(setAccessibilityValue:)] };
    allowed.as_bool()
}

fn set_value(element: &NSObject, text: &str) {
    // SAFETY: the fixture deliberately invokes the AX setter even when its
    // policy denies it. The retained adapter must reject such writes too.
    unsafe { msg_send![element, setAccessibilityValue: &*NSString::from_str(text)] }
}

pub(super) fn verify(view: &Retained<View>) -> Result<(), Box<dyn Error>> {
    let state = view.ivars();
    let original = state
        .frame
        .borrow()
        .editor()
        .ok_or("plain editor not focused")?
        .text()
        .to_owned();
    super::ax::attach(view);
    let body = find(view, 6, &|element| {
        value(element).as_deref() == Some(&original)
    })
    .ok_or("missing native AX editor")?;
    let password = find(view, 6, &secure).ok_or("missing native secure text field")?;
    if !writable(&body) || writable(&password) || value(&password).as_deref() == Some("private") {
        return Err("wrong AX SetValue policy for ordinary or password field".into());
    }

    let marked = "未確定😀";
    state.frame.borrow_mut().appkit_mark(marked, None, None)?;
    super::ax::update(view, true, None);
    set_value(&body, "must not replace a native mark");
    let preserved_mark = state
        .frame
        .borrow()
        .appkit_snapshot()
        .is_some_and(|snapshot| snapshot.marked.is_some() && snapshot.text.contains(marked));
    if writable(&body) || value(&body).as_deref() != Some(&original) || !preserved_mark {
        return Err("AX exposed or replaced provisional text".into());
    }
    state.frame.borrow_mut().appkit_cancel();
    super::ax::update(view, true, None);

    state.modal.set(true);
    set_value(&body, "must not edit the modal parent");
    state.modal.set(false);
    set_value(&password, "must not edit a password");
    if state
        .frame
        .borrow()
        .editor()
        .is_none_or(|editor| editor.text() != original)
    {
        return Err("a prohibited AX request changed the plain editor".into());
    }

    let replacement = "前橋 東京 😀\nשלום";
    set_value(&body, replacement);
    super::ax::update(view, true, None);
    if value(&body).as_deref() != Some(replacement) {
        return Err("native AX setter did not publish the exact Unicode value".into());
    }
    let mut frame = state.frame.borrow_mut();
    if !frame.edit(Edit::Undo)?
        || frame
            .editor()
            .is_none_or(|editor| editor.text() != original)
        || frame.edit(Edit::Undo)?
    {
        return Err("native AX replacement was not a single undo unit".into());
    }
    drop(frame);
    super::ax::update(view, true, None);
    if value(&body).as_deref() != Some(&original) {
        return Err("native AX value did not reflect the undo".into());
    }
    println!(
        "AppKit AX: Unicode SetValue and undo verified; provisional, modal and password edits rejected"
    );
    Ok(())
}
