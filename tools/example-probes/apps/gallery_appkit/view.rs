//! Cocoa responder traffic, normalized into the production retained frame.
use super::quartz::Image;
use objc2::{
    ClassType, DeclaredClass, declare_class, msg_send, msg_send_id, mutability,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject, Sel},
    sel,
};
use objc2_app_kit::{
    NSApplication, NSDragOperation, NSDraggingDestination, NSDraggingInfo, NSEvent,
    NSEventModifierFlags as Mods, NSEventType, NSPasteboardTypeFileURL, NSResponder,
    NSTextInputClient, NSTrackingArea, NSTrackingAreaOptions as Track, NSView,
};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSAttributedString, NSAttributedStringKey, NSNotFound, NSObject,
    NSObjectProtocol, NSPoint, NSRange, NSRect, NSSize, NSString,
};
use pixelui::{
    desktop::{FileEvent, NativeWidgetFrame, SceneAppError},
    input::{Input, Key, Phase, PointerButton, Shortcut},
    raster::ExtentPx,
    scene::{FocusDirection, PointPx},
    text::Utf16Range,
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    time::Instant,
};

pub(super) type Result<T> = std::result::Result<T, SceneAppError>;

pub(super) struct State {
    pub frame: RefCell<Box<NativeWidgetFrame>>,
    image: RefCell<Option<Image>>,
    pub closed: Cell<bool>,
    pub failure: RefCell<Option<SceneAppError>>,
    pub files: RefCell<VecDeque<FileEvent>>,
    pub ax: RefCell<Option<accesskit_macos::Adapter>>,
    pub modal: Cell<bool>,
    hovering: Cell<bool>,
    discarding: Cell<bool>,
    repeating: Cell<bool>,
}

const SHIFT: Mods = Mods::NSEventModifierFlagShift;
const COMMAND: Mods = Mods::NSEventModifierFlagCommand;
const CONTROL: Mods = Mods::NSEventModifierFlagControl;
const OPTION: Mods = Mods::NSEventModifierFlagOption;
const NONE_RANGE: NSRange = NSRange {
    location: NSNotFound as usize,
    length: 0,
};

pub(super) const WAKE: i16 = 5061;

// All native delegates can post the same synthetic wake event.
pub(super) fn wake(mtm: MainThreadMarker) {
    // SAFETY: the event has no native payload or target window. It wakes the
    // AppKit pump when a CFRunLoop callback (AX action, native close) ran.
    unsafe {
        if let Some(event) = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
            NSEventType::ApplicationDefined, NSPoint::new(0., 0.), Mods::empty(), 0., 0, None, WAKE, 0, 0,
        ) {
            NSApplication::sharedApplication(mtm).postEvent_atStart(&event, false);
        }
    }
}

declare_class!(
    pub(super) struct View;
    unsafe impl ClassType for View {
        type Super = NSView;
        type Mutability = mutability::MainThreadOnly;
        const NAME: &'static str = "PixeluiGalleryNativeView";
    }
    impl DeclaredClass for View { type Ivars = State; }
    unsafe impl NSObjectProtocol for View {}

    unsafe impl View {
        #[method(acceptsFirstResponder)]
        fn accepts_first_responder(&self) -> bool { true }

        #[method(isOpaque)]
        fn is_opaque(&self) -> bool { true }

        #[method(accessibilityChildren)]
        fn ax_children(&self) -> *mut NSArray<NSObject> { super::ax::children(self) }
        #[method(accessibilityFocusedUIElement)]
        fn ax_focus(&self) -> *mut NSObject { super::ax::focused(self) }
        #[method(accessibilityHitTest:)]
        fn ax_hit(&self, point: NSPoint) -> *mut NSObject { super::ax::hit(self, point) }

        #[method(resignFirstResponder)]
        fn resign(&self) -> bool {
            self.focus(false);
            true
        }

        #[method(drawRect:)]
        fn draw_rect(&self, _dirty: NSRect) {
            if let Some(image) = self.ivars().image.borrow().as_ref() {
                image.draw(self.bounds());
            }
        }

        #[method(mouseDown:)]
        fn mouse_down(&self, e: &NSEvent) { self.button(e, PointerButton::Primary, Phase::Pressed); }
        #[method(mouseUp:)]
        fn mouse_up(&self, e: &NSEvent) { self.button(e, PointerButton::Primary, Phase::Released); }
        #[method(rightMouseDown:)]
        fn right_down(&self, e: &NSEvent) { self.button(e, PointerButton::Secondary, Phase::Pressed); }
        #[method(rightMouseUp:)]
        fn right_up(&self, e: &NSEvent) { self.button(e, PointerButton::Secondary, Phase::Released); }
        #[method(otherMouseDown:)]
        fn other_down(&self, e: &NSEvent) { self.button(e, PointerButton::Middle, Phase::Pressed); }
        #[method(otherMouseUp:)]
        fn other_up(&self, e: &NSEvent) { self.button(e, PointerButton::Middle, Phase::Released); }
        #[method(mouseMoved:)]
        fn moved(&self, e: &NSEvent) { self.motion(e); }
        #[method(mouseEntered:)]
        fn entered(&self, e: &NSEvent) { self.motion(e); }
        #[method(mouseExited:)]
        fn exited(&self, _: &NSEvent) { self.input(Input::PointerLeft, false); }
        #[method(mouseDragged:)]
        fn dragged(&self, e: &NSEvent) { self.motion(e); }
        #[method(rightMouseDragged:)]
        fn right_dragged(&self, e: &NSEvent) { self.motion(e); }
        #[method(otherMouseDragged:)]
        fn other_dragged(&self, e: &NSEvent) { self.motion(e); }

        #[method(scrollWheel:)]
        fn scroll(&self, e: &NSEvent) {
            self.motion(e);
            let scale = self.window().map_or(1., |w| w.backingScaleFactor());
            // SAFETY: this override receives only scroll events.
            unsafe {
                let factor = scale * if e.hasPreciseScrollingDeltas() { 1. } else { 32. };
                self.input(Input::Scroll {
                    delta_x_px: (-e.scrollingDeltaX() * factor).round() as i32,
                    delta_y_px: (-e.scrollingDeltaY() * factor).round() as i32,
                }, false);
            }
        }

        #[method(keyDown:)]
        fn key_down(&self, e: &NSEvent) {
            if !self.can_mutate() { return; }
            let state = self.ivars();
            let Ok(frame) = state.frame.try_borrow() else { return; };
            let active = frame.text_node().is_some();
            drop(frame);
            // SAFETY: this override receives a key event. AppKit may synchronously
            // call the plain-text client; no frame borrow may survive interpretation.
            unsafe {
                let repeat = e.isARepeat();
                if active {
                    let was_repeating = state.repeating.replace(repeat);
                    self.interpretKeyEvents(&NSArray::arrayWithObject(e));
                    state.repeating.set(was_repeating);
                } else if let Some(key) = navigation(e).filter(|key| !matches!(key, Key::Space | Key::ZoomIn | Key::ZoomOut)) {
                    self.pressed(key, shifted(e), repeat);
                } else {
                    let mut typed = false;
                    if !e.modifierFlags().intersects(COMMAND | CONTROL) && let Some(text) = e.characters() {
                        let Ok(mut frame) = state.frame.try_borrow_mut() else { return; };
                        for ch in text.to_string().chars().filter(|ch| !ch.is_control() && !('\u{f700}'..='\u{f8ff}').contains(ch)) {
                            typed |= frame.type_character(ch);
                        }
                    }
                    if !typed && let Some(key) = navigation(e) {
                        self.pressed(key, shifted(e), repeat);
                    }
                }
            }
        }

        #[method(keyUp:)]
        fn key_up(&self, e: &NSEvent) {
            if !self.can_mutate() { return; }
            if let Some(key) = navigation(e) {
                self.input(Input::Key { key, phase: Phase::Released }, shifted(e));
            }
        }

        #[method(performKeyEquivalent:)]
        fn equivalent(&self, e: &NSEvent) -> bool {
            if !self.can_mutate() { return false.into(); }
            // SAFETY: AppKit supplies a key equivalent. Only bind plain Command letters.
            unsafe {
                let flags = e.modifierFlags();
                if flags.contains(COMMAND) && !flags.intersects(CONTROL | OPTION)
                    && let Some(text) = e.charactersIgnoringModifiers()
                    && let Some(letter) = text.to_string().chars().next()
                    && let Some(shortcut) = Shortcut::new(letter, flags.contains(SHIFT))
                {
                    self.pressed(Key::Command(shortcut), false, e.isARepeat());
                    true
                } else { false }
            }
        }
    }

    unsafe impl NSTextInputClient for View {
        #[method(insertText:replacementRange:)]
        fn insert(&self, value: &AnyObject, replacement: NSRange) {
            if !self.can_mutate() { return; }
            if let Some(value) = native_string(value) && let Ok(mut frame) = self.ivars().frame.try_borrow_mut() {
                let _ = frame.appkit_insert(&value, optional_range(replacement));
            }
        }

        #[method(setMarkedText:selectedRange:replacementRange:)]
        fn mark(&self, value: &AnyObject, selection: NSRange, replacement: NSRange) {
            if !self.can_mutate() { return; }
            if let Some(value) = native_string(value) && let Ok(mut frame) = self.ivars().frame.try_borrow_mut() {
                let _ = frame.appkit_mark(&value, optional_range(selection), optional_range(replacement));
            }
        }

        #[method(unmarkText)]
        fn unmark(&self) {
            if !self.can_mutate() { return; }
            if let Ok(mut frame) = self.ivars().frame.try_borrow_mut() {
                let _ = frame.appkit_unmark();
            }
        }

        #[method(doCommandBySelector:)]
        fn command(&self, cmd: Sel) {
            if !self.can_mutate() { return; }
            let (key, extend) = if cmd == sel!(deleteBackward:) { (Key::Backspace, false) }
                else if cmd == sel!(deleteForward:) { (Key::Delete, false) }
                else if cmd == sel!(moveLeft:) { (Key::Left, false) }
                else if cmd == sel!(moveRight:) { (Key::Right, false) }
                else if cmd == sel!(moveUp:) { (Key::Up, false) }
                else if cmd == sel!(moveDown:) { (Key::Down, false) }
                else if cmd == sel!(moveLeftAndModifySelection:) { (Key::Left, true) }
                else if cmd == sel!(moveRightAndModifySelection:) { (Key::Right, true) }
                else if cmd == sel!(moveUpAndModifySelection:) { (Key::Up, true) }
                else if cmd == sel!(moveDownAndModifySelection:) { (Key::Down, true) }
                else if cmd == sel!(insertTab:) { (Key::Tab(FocusDirection::Forward), false) }
                else if cmd == sel!(insertBacktab:) { (Key::Tab(FocusDirection::Backward), false) }
                else if cmd == sel!(insertNewline:) { (Key::Enter, false) }
                else if cmd == sel!(cancelOperation:) {
                    if self.discard_mark() { return; }
                    (Key::Escape, false)
                } else if let Some((end, extend)) = line_edge(cmd) {
                    if let Ok(mut frame) = self.ivars().frame.try_borrow_mut() {
                        frame.local_text_line_edge(end, extend);
                    }
                    return;
                } else { return; };
            self.pressed(key, extend, self.ivars().repeating.get());
        }

        #[method(hasMarkedText)]
        fn has_mark(&self) -> bool { self.range(true) != NONE_RANGE }
        #[method(markedRange)]
        fn marked_range(&self) -> NSRange { self.range(true) }
        #[method(selectedRange)]
        fn selected_range(&self) -> NSRange { self.range(false) }

        #[method_id(validAttributesForMarkedText)]
        fn attribute_types(&self) -> Retained<NSArray<NSAttributedStringKey>> { NSArray::new() }

        #[method_id(attributedSubstringForProposedRange:actualRange:)]
        fn substring(&self, proposed: NSRange, actual: *mut NSRange) -> Option<Retained<NSAttributedString>> {
            let result = self.ivars().frame.try_borrow().ok().and_then(|frame| frame.appkit_substring(optional_range(proposed)?));
            write_range(actual, native_range(result.as_ref().map(|(_, range)| *range)));
            result.map(|(text, _)| NSAttributedString::initWithString(NSAttributedString::alloc(), &NSString::from_str(&text)))
        }

        #[method(firstRectForCharacterRange:actualRange:)]
        fn candidate_rect(&self, proposed: NSRange, actual: *mut NSRange) -> NSRect {
            write_range(actual, NONE_RANGE);
            let state = self.ivars();
            if state.closed.get() || state.modal.get() || state.discarding.get() { return NSRect::default(); }
            let range = state.frame.try_borrow_mut().ok().and_then(|mut frame| frame.appkit_first_rect(optional_range(proposed)));
            let Some((rect, scale, covered)) = range else { return NSRect::default(); };
            let Some(window) = self.window() else { return NSRect::default(); };
            write_range(actual, native_range(covered));
            let bounds = self.bounds();
            let logical = NSRect::new(
                NSPoint::new(bounds.origin.x + f64::from(rect.left) / scale, bounds.origin.y + bounds.size.height - f64::from(rect.bottom) / scale),
                NSSize::new(f64::from(rect.right - rect.left) / scale, f64::from(rect.bottom - rect.top) / scale),
            );
            window.convertRectToScreen(self.convertRect_toView(logical, None))
        }

        #[method(characterIndexForPoint:)]
        fn character_index(&self, point: NSPoint) -> usize {
            let Some(window) = self.window() else { return NSNotFound as usize; };
            let point = self.point_px(window.convertPointFromScreen(point));
            self.ivars().frame.try_borrow_mut().ok().and_then(|mut frame| frame.appkit_index_at(point)).unwrap_or(NSNotFound as usize)
        }
    }

    unsafe impl NSDraggingDestination for View {
        #[method(draggingEntered:)]
        fn drag_entered(&self, sender: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            if let Some(path) = super::drops::paths(sender).into_iter().next() {
                self.ivars().hovering.set(true);
                self.ivars().files.borrow_mut().push_back(FileEvent::Hovered(path));
                NSDragOperation::Copy
            } else { NSDragOperation::None }
        }

        #[method(draggingExited:)]
        fn drag_exited(&self, _: Option<&ProtocolObject<dyn NSDraggingInfo>>) {
            self.end_hover();
        }

        #[method(performDragOperation:)]
        fn drag_drop(&self, sender: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            self.end_hover();
            let files = super::drops::paths(sender);
            let accepted = !files.is_empty();
            self.ivars().files.borrow_mut().extend(files.into_iter().map(FileEvent::Dropped));
            accepted
        }
    }
);

impl View {
    pub(super) fn new(
        mtm: MainThreadMarker,
        frame: Box<NativeWidgetFrame>,
        rect: NSRect,
    ) -> Retained<Self> {
        let allocated = mtm.alloc::<Self>().set_ivars(State {
            frame: RefCell::new(frame),
            image: RefCell::new(None),
            closed: Cell::new(false),
            failure: RefCell::new(None),
            files: RefCell::new(VecDeque::new()),
            ax: RefCell::new(None),
            modal: Cell::new(false),
            hovering: Cell::new(false),
            discarding: Cell::new(false),
            repeating: Cell::new(false),
        });
        // SAFETY: init the superclass on the main thread, then install tracking
        // for the content's visible rect. AppKit owns the attached tracking area.
        unsafe {
            let view: Retained<Self> = msg_send_id![super(allocated), initWithFrame: rect];
            let area = NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                rect,
                Track::NSTrackingActiveInKeyWindow
                    | Track::NSTrackingInVisibleRect
                    | Track::NSTrackingMouseEnteredAndExited
                    | Track::NSTrackingMouseMoved,
                Some(&view),
                None,
            );
            view.addTrackingArea(&area);
            view.registerForDraggedTypes(&NSArray::arrayWithObject(NSPasteboardTypeFileURL));
            view
        }
    }

    fn end_hover(&self) {
        if self.ivars().hovering.replace(false) {
            self.ivars()
                .files
                .borrow_mut()
                .push_back(FileEvent::HoverEnded);
        }
    }

    pub(super) fn raster(
        &self,
        scale: f64,
        tick: Option<(Instant, bool)>,
    ) -> Result<Option<Instant>> {
        let bounds = self.bounds();
        let extent = ExtentPx {
            width: (bounds.size.width * scale).round() as u32,
            height: (bounds.size.height * scale).round() as u32,
        };
        if extent.width == 0 || extent.height == 0 {
            return Ok(None);
        }
        let mut frame = self.ivars().frame.borrow_mut();
        let previous = frame.appkit_text_epoch();
        frame.resize(extent, scale)?;
        let deadline = tick.and_then(|(now, visible)| frame.tick(now, visible).0);
        let mut changed = false;
        frame.submit(None, |extent, pixels, _| {
            let image = Image::copy_from(extent, pixels).ok_or("create AppKit image")?;
            self.ivars().image.replace(Some(image));
            changed = true;
            Ok(())
        })?;
        let lost_owner = previous.is_some() && previous != frame.appkit_text_epoch();
        drop(frame);
        if lost_owner {
            self.discard_native();
        }
        if changed {
            // SAFETY: schedule drawing outside the retained frame borrow.
            unsafe {
                self.setNeedsDisplay(true);
            }
        }
        Ok(deadline)
    }

    pub(super) fn focus(&self, focused: bool) {
        self.input(
            Input::WindowFocused {
                focused: focused && self.owns_input(),
            },
            false,
        );
    }

    fn pressed(&self, key: Key, extend: bool, repeat: bool) {
        let Ok(mut frame) = self.ivars().frame.try_borrow_mut() else {
            return;
        };
        let handled = frame.appkit_editor_key(key, extend, repeat);
        drop(frame);
        if !(handled || repeat && key == Key::Space) {
            self.input(
                Input::Key {
                    key,
                    phase: Phase::Pressed,
                },
                extend,
            );
        }
    }

    fn input(&self, event: Input, extend: bool) {
        let state = self.ivars();
        if state.modal.get() && !matches!(event, Input::WindowFocused { focused: false }) {
            return;
        }
        let Ok(mut frame) = state.frame.try_borrow_mut() else {
            return;
        };
        let before = frame.appkit_text_epoch();
        if let Err(err) = frame.input(event, extend) {
            state.failure.replace(Some(err));
        }
        let changed_focus = before != frame.appkit_text_epoch();
        drop(frame);
        if before.is_some() && changed_focus {
            self.discard_native();
        }
    }

    fn discard_mark(&self) -> bool {
        let Ok(mut frame) = self.ivars().frame.try_borrow_mut() else {
            return false;
        };
        let marked = frame.appkit_cancel();
        drop(frame);
        if marked {
            self.discard_native();
        }
        marked
    }

    pub(super) fn discard_native(&self) {
        if self.ivars().discarding.replace(true) {
            return;
        }
        if let Some(context) = self.inputContext() {
            context.discardMarkedText();
        }
        self.ivars().discarding.set(false);
    }

    fn motion(&self, e: &NSEvent) {
        // SAFETY: AppKit's mouse event carries a window-local point.
        let position = self.point_px(unsafe { e.locationInWindow() });
        self.input(Input::PointerMoved { position }, false);
    }

    fn point_px(&self, point: NSPoint) -> PointPx {
        let bounds = self.bounds();
        let scale = self.window().map_or(1., |w| w.backingScaleFactor());
        let point = self.convertPoint_fromView(point, None);
        PointPx {
            x: ((point.x - bounds.origin.x) * scale).floor() as i32,
            y: ((bounds.size.height + bounds.origin.y - point.y) * scale).floor() as i32,
        }
    }

    fn button(&self, e: &NSEvent, button: PointerButton, phase: Phase) {
        if phase == Phase::Pressed
            && let Some(window) = self.window()
        {
            let responder: &NSResponder = self;
            window.makeFirstResponder(Some(responder));
            self.focus(true);
        }
        self.motion(e);
        self.input(Input::PointerButton { button, phase }, shifted(e));
    }

    fn range(&self, marked: bool) -> NSRange {
        let snapshot = self
            .ivars()
            .frame
            .try_borrow()
            .ok()
            .and_then(|frame| frame.appkit_snapshot());
        native_range(snapshot.and_then(|snapshot| {
            if marked {
                snapshot.marked
            } else {
                Some(snapshot.selected)
            }
        }))
    }

    fn can_mutate(&self) -> bool {
        !self.ivars().discarding.get() && self.owns_input()
    }

    pub(super) fn owns_input(&self) -> bool {
        let responder: &NSResponder = self;
        !self.ivars().closed.get()
            && !self.ivars().modal.get()
            && self.window().is_some_and(|window| {
                window.isKeyWindow()
                    && window
                        .firstResponder()
                        .is_some_and(|first| std::ptr::eq(&*first, responder))
            })
    }
}

fn optional_range(range: NSRange) -> Option<Utf16Range> {
    (range.location != NONE_RANGE.location).then_some(Utf16Range {
        location: range.location,
        length: range.length,
    })
}

fn native_range(range: Option<Utf16Range>) -> NSRange {
    range.map_or(NONE_RANGE, |range| {
        NSRange::new(range.location, range.length)
    })
}

fn native_string(value: &AnyObject) -> Option<String> {
    // SAFETY: NSTextInputClient can receive plain or attributed text. Check
    // the dynamic Objective-C class before borrowing either representation.
    unsafe {
        if msg_send![value, isKindOfClass: NSString::class()] {
            Some((&*std::ptr::from_ref(value).cast::<NSString>()).to_string())
        } else if msg_send![value, isKindOfClass: NSAttributedString::class()] {
            Some(
                (&*std::ptr::from_ref(value).cast::<NSAttributedString>())
                    .string()
                    .to_string(),
            )
        } else {
            None
        }
    }
}

fn write_range(target: *mut NSRange, result: NSRange) {
    if !target.is_null() {
        // SAFETY: NSTextInputClient's optional out pointer is live for this call.
        unsafe {
            target.write(result);
        }
    }
}

fn shifted(e: &NSEvent) -> bool {
    // SAFETY: modifierFlags can be read on any NSEvent.
    unsafe { e.modifierFlags().contains(SHIFT) }
}

fn navigation(e: &NSEvent) -> Option<Key> {
    // SAFETY: only invoked from keyDown:, keyUp: or a key equivalent.
    Some(match unsafe { e.keyCode() } {
        36 | 76 => Key::Enter,
        48 => Key::Tab(if shifted(e) {
            FocusDirection::Backward
        } else {
            FocusDirection::Forward
        }),
        49 => Key::Space,
        51 => Key::Backspace,
        53 => Key::Escape,
        67 | 24 => Key::ZoomIn,
        78 | 27 => Key::ZoomOut,
        117 => Key::Delete,
        122 => Key::Help,
        123 => Key::Left,
        124 => Key::Right,
        125 => Key::Down,
        126 => Key::Up,
        _ => return None,
    })
}

fn line_edge(cmd: Sel) -> Option<(bool, bool)> {
    if cmd == sel!(moveToBeginningOfLine:) || cmd == sel!(moveToLeftEndOfLine:) {
        Some((false, false))
    } else if cmd == sel!(moveToEndOfLine:) || cmd == sel!(moveToRightEndOfLine:) {
        Some((true, false))
    } else if cmd == sel!(moveToBeginningOfLineAndModifySelection:)
        || cmd == sel!(moveToLeftEndOfLineAndModifySelection:)
    {
        Some((false, true))
    } else if cmd == sel!(moveToEndOfLineAndModifySelection:)
        || cmd == sel!(moveToRightEndOfLineAndModifySelection:)
    {
        Some((true, true))
    } else {
        None
    }
}

#[cfg(test)]
#[test]
fn appkit_line_selectors_preserve_edge_and_extension() {
    assert_eq!(
        line_edge(sel!(moveToBeginningOfLine:)),
        Some((false, false))
    );
    assert_eq!(line_edge(sel!(moveToEndOfLine:)), Some((true, false)));
    assert_eq!(
        line_edge(sel!(moveToLeftEndOfLineAndModifySelection:)),
        Some((false, true))
    );
    assert_eq!(
        line_edge(sel!(moveToRightEndOfLineAndModifySelection:)),
        Some((true, true))
    );
    assert_eq!(line_edge(sel!(moveToEndOfDocument:)), None);
}
