use std::{
    cell::{Cell, RefCell},
    io::{self, Write},
    ptr::NonNull,
};

use objc2::{
    ClassType, DeclaredClass, declare_class, msg_send, msg_send_id, mutability,
    rc::Retained,
    runtime::{AnyObject, Bool, ProtocolObject, Sel},
    sel,
};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSColor, NSEvent,
    NSEventModifierFlags, NSFont, NSFontAttributeName, NSRectFill, NSResponder, NSStringDrawing,
    NSTextInputClient, NSView, NSWindow, NSWindowDelegate, NSWindowStyleMask,
};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSAttributedString, NSAttributedStringKey, NSDictionary, NSNotFound,
    NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRange, NSRect, NSSize, NSString,
};
use pixelui::text::{
    ByteRange, Direction, Edit, Selection, TextEditor, TextError, TextOptions, Utf16Range,
    appkit::Client, utf16_to_bytes,
};

const ORIGINAL: &str = "前【橋】後";
const ALTERNATE: &str = "前【箸】後";
const X: f64 = 22.;
const Y: f64 = 70.;
const HEIGHT: f64 = 35.;

type Attrs = NSDictionary<NSAttributedStringKey, AnyObject>;

const COMMAND: NSEventModifierFlags = NSEventModifierFlags::NSEventModifierFlagCommand;
const SHIFT: NSEventModifierFlags = NSEventModifierFlags::NSEventModifierFlagShift;
const OPTION: NSEventModifierFlags = NSEventModifierFlags::NSEventModifierFlagOption;
const CONTROL: NSEventModifierFlags = NSEventModifierFlags::NSEventModifierFlagControl;

struct State {
    client: RefCell<Client>,
    discarding: Cell<bool>,
}

declare_class!(
    struct ProbeView;

    unsafe impl ClassType for ProbeView {
        type Super = NSView;
        type Mutability = mutability::MainThreadOnly;
        const NAME: &'static str = "PixeluiReconversionProbeView";
    }
    impl DeclaredClass for ProbeView { type Ivars = State; }
    unsafe impl NSObjectProtocol for ProbeView {}

    unsafe impl ProbeView {
        #[method(acceptsFirstResponder)]
        fn accepts_first_responder(&self) -> bool { true }

        #[method(resignFirstResponder)]
        fn resign_first_responder(&self) -> bool {
            self.discard();
            true
        }

        #[method(keyDown:)]
        fn key_down(&self, event: &NSEvent) {
            // Interpret Cocoa key bindings and dispatch to this view's NSTextInputClient.
            // Do not keep a RefCell borrow across AppKit calls (may call back synchronously).
            unsafe { self.interpretKeyEvents(&NSArray::arrayWithObject(event)); }
        }

        #[method(performKeyEquivalent:)]
        fn perform_key_equivalent(&self, event: &NSEvent) -> bool {
            let modifiers = unsafe { event.modifierFlags() }.intersection(COMMAND | SHIFT | OPTION | CONTROL);
            if (modifiers == COMMAND || modifiers == (COMMAND | SHIFT))
                && unsafe { event.charactersIgnoringModifiers() }.is_some_and(|text| text.to_string().eq_ignore_ascii_case("z"))
                && self.can_mutate()
            {
                let redo = modifiers.contains(SHIFT);
                let result = self.ivars().client.borrow_mut().edit(if redo { Edit::Redo } else { Edit::Undo });
                self.changed(if redo { "redo" } else { "undo" }, result);
                true
            } else {
                unsafe { msg_send![super(self), performKeyEquivalent: event] }
            }
        }

        #[method(drawRect:)]
        fn draw_rect(&self, dirty: NSRect) {
            let snapshot = self.ivars().client.borrow().snapshot();
            let attrs = attrs(26.);
            unsafe {
                NSColor::whiteColor().set();
                NSRectFill(dirty);
                if let Ok(bytes) = utf16_to_bytes(&snapshot.text, snapshot.selected) && bytes.start < bytes.end {
                    NSColor::selectedTextBackgroundColor().set();
                    NSRectFill(text_rect(&snapshot.text, bytes, &attrs));
                }
                if let Some(mark) = snapshot.marked && let Ok(bytes) = utf16_to_bytes(&snapshot.text, mark) {
                    NSColor::grayColor().set();
                    let mut rect = text_rect(&snapshot.text, bytes, &attrs);
                    rect.size.height = 1.;
                    NSRectFill(rect);
                }
                NSColor::blackColor().set();
                NSString::from_str(&snapshot.text).drawAtPoint_withAttributes(NSPoint::new(X, Y), Some(&attrs));
                if snapshot.selected.length == 0 && let Some(caret) = snapshot.caret_byte {
                    NSRectFill(text_rect(&snapshot.text, ByteRange { start: caret, end: caret }, &attrs));
                }
                let instructions = NSString::from_str("Apple Japanese: Control–Shift–R, choose 箸, then Cmd–Z");
                instructions.drawAtPoint_withAttributes(NSPoint::new(X, 22.), None);
            }
        }
    }

    unsafe impl NSTextInputClient for ProbeView {
        #[method(insertText:replacementRange:)]
        fn insert_text(&self, text: &AnyObject, replacement: NSRange) {
            if !self.can_mutate() { return; }
            let Some(text) = string(text) else { return; };
            let range = optional(replacement);
            let result = self.ivars().client.borrow_mut().insert(&text, range);
            self.changed(if range.is_some() { "insert explicit" } else { "insert implicit" }, result);
        }

        #[method(setMarkedText:selectedRange:replacementRange:)]
        fn set_marked(&self, text: &AnyObject, selected: NSRange, replacement: NSRange) {
            if !self.can_mutate() { return; }
            let Some(text) = string(text) else { return; };
            let range = optional(replacement);
            let result = self.ivars().client.borrow_mut().set_marked(&text, optional(selected), range);
            report(format_args!("set_marked active={} explicit_replacement={} accepted={}", !text.is_empty(), range.is_some(), result.is_ok()));
            unsafe { self.setNeedsDisplay(true); }
        }

        #[method(unmarkText)]
        fn unmark(&self) {
            if !self.can_mutate() { return; }
            let result = self.ivars().client.borrow_mut().unmark();
            self.changed("unmark", result);
        }

        #[method(doCommandBySelector:)]
        fn command(&self, command: Sel) {
            if !self.can_mutate() { return; }
            let edit = if command == sel!(deleteBackward:) { Edit::Delete(Direction::Backward) }
                else if command == sel!(deleteForward:) { Edit::Delete(Direction::Forward) }
                else if command == sel!(moveLeft:) { Edit::Move { direction: Direction::Backward, extend: false } }
                else if command == sel!(moveRight:) { Edit::Move { direction: Direction::Forward, extend: false } }
                else if command == sel!(moveLeftAndModifySelection:) { Edit::Move { direction: Direction::Backward, extend: true } }
                else if command == sel!(moveRightAndModifySelection:) { Edit::Move { direction: Direction::Forward, extend: true } }
                else if command == sel!(cancelOperation:) { self.discard(); return; }
                else { return; };
            let result = self.ivars().client.borrow_mut().edit(edit);
            self.changed("key_binding", result);
        }

        #[method(hasMarkedText)]
        fn has_marked(&self) -> bool { self.ivars().client.borrow().snapshot().marked.is_some() }
        #[method(markedRange)]
        fn marked_range(&self) -> NSRange { native(self.ivars().client.borrow().snapshot().marked) }
        #[method(selectedRange)]
        fn selected_range(&self) -> NSRange { native(Some(self.ivars().client.borrow().snapshot().selected)) }

        #[method_id(validAttributesForMarkedText)]
        fn attributes(&self) -> Retained<NSArray<NSAttributedStringKey>> { NSArray::new() }

        #[method_id(attributedSubstringForProposedRange:actualRange:)]
        fn substring(&self, range: NSRange, actual: *mut NSRange) -> Option<Retained<NSAttributedString>> {
            let result = optional(range).and_then(|range| self.ivars().client.borrow().substring(range).ok());
            write_range(actual, result.as_ref().map(|(_, range)| *range));
            result.map(|(value, _)| {
                report(format_args!("context_query nonempty={}", !value.is_empty()));
                NSAttributedString::initWithString(NSAttributedString::alloc(), &NSString::from_str(&value))
            })
        }

        #[method(firstRectForCharacterRange:actualRange:)]
        fn first_rect(&self, range: NSRange, actual: *mut NSRange) -> NSRect {
            let snapshot = self.ivars().client.borrow().snapshot();
            let document_len = snapshot.text.encode_utf16().count();
            let matched = optional(range).filter(|range| range.location <= document_len).map(|range| Utf16Range { length: (document_len - range.location).min(range.length), ..range });
            let valid = matched.filter(|range| utf16_to_bytes(&snapshot.text, *range).is_ok());
            let bytes = valid.or(Some(snapshot.selected)).and_then(|range| utf16_to_bytes(&snapshot.text, range).ok()).unwrap_or(ByteRange { start: 0, end: 0 });
            write_range(actual, valid);
            let rect = text_rect(&snapshot.text, bytes, &attrs(26.));
            let rect = self.convertRect_toView(rect, None);
            self.window().map_or(rect, |window| window.convertRectToScreen(rect))
        }

        #[method(characterIndexForPoint:)]
        fn character_index(&self, point: NSPoint) -> usize {
            let Some(window) = self.window() else { return NSNotFound as usize; };
            let local = self.convertPoint_fromView(window.convertPointFromScreen(point), None);
            let snapshot = self.ivars().client.borrow().snapshot();
            let x = local.x - X;
            if x < 0. || local.y < Y || local.y > Y + HEIGHT { return NSNotFound as usize; }
            let attrs = attrs(26.);
            for (byte, ch) in snapshot.text.char_indices() {
                if x < width(&snapshot.text[..byte + ch.len_utf8()], &attrs) {
                    return snapshot.text[..byte].encode_utf16().count();
                }
            }
            NSNotFound as usize
        }
    }
);

declare_class!(
    struct ProbeDelegate;

    unsafe impl ClassType for ProbeDelegate {
        type Super = NSObject;
        type Mutability = mutability::MainThreadOnly;
        const NAME: &'static str = "PixeluiReconversionProbeDelegate";
    }
    impl DeclaredClass for ProbeDelegate { type Ivars = Retained<ProbeView>; }
    unsafe impl NSObjectProtocol for ProbeDelegate {}
    unsafe impl NSWindowDelegate for ProbeDelegate {
        #[method(windowDidResignKey:)]
        fn resign_key(&self, _: &NSNotification) { self.ivars().discard(); }

        #[method(windowWillClose:)]
        fn close(&self, _: &NSNotification) {
            if let Some(mtm) = MainThreadMarker::new() {
                NSApplication::sharedApplication(mtm).stop(None);
            }
        }
    }
);

impl ProbeView {
    fn can_mutate(&self) -> bool {
        let responder: &NSResponder = self;
        !self.ivars().discarding.get()
            && self.window().is_some_and(|window| {
                window.isKeyWindow()
                    && window
                        .firstResponder()
                        .is_some_and(|active| std::ptr::eq(&*active, responder))
            })
    }

    fn discard(&self) {
        if self.ivars().discarding.replace(true) {
            return;
        }
        self.ivars().client.borrow_mut().cancel();
        if let Some(context) = self.inputContext() {
            context.discardMarkedText();
        }
        self.ivars().discarding.set(false);
        unsafe {
            self.setNeedsDisplay(true);
        }
    }

    fn changed(&self, kind: &str, result: Result<bool, TextError>) {
        let client = self.ivars().client.borrow();
        report(format_args!(
            "{kind} accepted={} changed={} original_fixture={} alternate_fixture={}",
            result.is_ok(),
            result == Ok(true),
            client.committed() == ORIGINAL,
            client.committed() == ALTERNATE
        ));
        drop(client);
        unsafe {
            self.setNeedsDisplay(true);
        }
    }
}

fn report(args: std::fmt::Arguments<'_>) {
    let _ = writeln!(io::stderr().lock(), "{args}");
}

fn optional(range: NSRange) -> Option<Utf16Range> {
    (range.location != NSNotFound as usize).then_some(Utf16Range {
        location: range.location,
        length: range.length,
    })
}

fn native(range: Option<Utf16Range>) -> NSRange {
    range.map_or(NSRange::new(NSNotFound as usize, 0), |range| {
        NSRange::new(range.location, range.length)
    })
}

fn write_range(output: *mut NSRange, range: Option<Utf16Range>) {
    // AppKit passes either a valid out pointer or null for these synchronous queries.
    if let Some(output) = NonNull::new(output) {
        unsafe {
            output.as_ptr().write(native(range));
        }
    }
}

fn string(value: &AnyObject) -> Option<String> {
    unsafe {
        let attributed: bool = msg_send![value, isKindOfClass: NSAttributedString::class()];
        if attributed {
            let value: &NSAttributedString = &*(std::ptr::from_ref(value).cast());
            return Some(value.string().to_string());
        }
        let plain: bool = msg_send![value, isKindOfClass: NSString::class()];
        if plain {
            let value: &NSString = &*(std::ptr::from_ref(value).cast());
            return Some(value.to_string());
        }
    }
    None
}

fn attrs(size: f64) -> Retained<Attrs> {
    unsafe {
        let font = NSFont::systemFontOfSize(size);
        NSDictionary::dictionaryWithObject_forKey(
            &font,
            ProtocolObject::from_ref(NSFontAttributeName),
        )
    }
}

fn width(s: &str, attrs: &Attrs) -> f64 {
    unsafe { NSString::from_str(s).sizeWithAttributes(Some(attrs)).width }
}

fn text_rect(s: &str, range: ByteRange, attrs: &Attrs) -> NSRect {
    let start = width(&s[..range.start], attrs);
    let end = width(&s[..range.end], attrs);
    NSRect::new(
        NSPoint::new(X + start, Y),
        NSSize::new((end - start).max(1.), HEIGHT),
    )
}

pub fn run() {
    let mtm = MainThreadMarker::new().expect("main-thread AppKit entry");
    let app = NSApplication::sharedApplication(mtm);
    let frame = NSRect::new(NSPoint::new(0., 0.), NSSize::new(560., 170.));
    let mut client = Client::new(
        TextEditor::new(
            TextOptions {
                max_document_bytes: 256,
                ..TextOptions::default()
            },
            ORIGINAL.into(),
        )
        .unwrap(),
    );
    client
        .edit(Edit::Select(Selection {
            anchor: 6,
            caret: 9,
        }))
        .unwrap();
    unsafe {
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
        let window = NSWindow::initWithContentRect_styleMask_backing_defer(
            mtm.alloc(),
            frame,
            NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::Resizable,
            NSBackingStoreType::NSBackingStoreBuffered,
            false,
        );
        window.setReleasedWhenClosed(false);
        window.setTitle(&NSString::from_str("pixelui — Rust AppKit reconversion"));
        let allocated = mtm.alloc::<ProbeView>().set_ivars(State {
            client: RefCell::new(client),
            discarding: Cell::new(false),
        });
        let view: Retained<ProbeView> = msg_send_id![super(allocated), initWithFrame: frame];
        let delegate: Retained<ProbeDelegate> = msg_send_id![
            super(mtm.alloc::<ProbeDelegate>().set_ivars(view.clone())),
            init
        ];
        window.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        window.setContentView(Some(&view));
        window.center();
        window.makeKeyAndOrderFront(None);
        let focused = window.makeFirstResponder(Some(&view));
        // SAFETY: AppKit's current activation entry point needs macOS 14. The
        // 13.x compatibility branch sends the documented legacy selector
        // (void return and ObjC BOOL argument), only when `activate` is absent.
        if app.respondsToSelector(sel!(activate)) {
            app.activate();
        } else {
            let _: () = msg_send![&*app, activateIgnoringOtherApps: Bool::YES];
        }
        report(format_args!(
            "ready focused={focused} context={} selected_fixture={}",
            view.inputContext().is_some(),
            view.selectedRange() == NSRange::new(2, 1)
        ));
        app.run();
        drop(delegate);
    }
}
