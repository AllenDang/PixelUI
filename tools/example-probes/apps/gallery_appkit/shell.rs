//! Main-thread AppKit top-levels, with no separate widget state.
use super::{
    ax,
    chooser::Sheet,
    clipboard::Pasteboard,
    view::{Result, View, WAKE, wake},
};
use objc2::{
    ClassType, DeclaredClass, declare_class, msg_send_id, mutability,
    rc::{Retained, autoreleasepool},
    runtime::ProtocolObject,
};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSEventMask, NSEventType,
    NSWindow, NSWindowDelegate, NSWindowOcclusionState, NSWindowStyleMask,
};
use objc2_foundation::{
    MainThreadMarker, NSDate, NSDefaultRunLoopMode, NSNotification, NSObject, NSObjectProtocol,
    NSPoint, NSRect, NSSize, NSString,
};
use pixelui::desktop::{NativeDesktopHost, NativeWidgetFrame, SceneAppError};
use std::{collections::VecDeque, time::Instant};

declare_class!(
    struct Delegate;
    unsafe impl ClassType for Delegate {
        type Super = NSObject;
        type Mutability = mutability::MainThreadOnly;
        const NAME: &'static str = "PixeluiGalleryNativeWindowDelegate";
    }
    impl DeclaredClass for Delegate { type Ivars = Retained<View>; }
    unsafe impl NSObjectProtocol for Delegate {}
    unsafe impl NSWindowDelegate for Delegate {
        #[method(windowWillClose:)]
        fn close(&self, _: &NSNotification) {
            self.ivars().ivars().closed.set(true);
            if let Some(mtm) = MainThreadMarker::new() { wake(mtm); }
        }
        #[method(windowDidBecomeKey:)]
        fn become_key(&self, _: &NSNotification) { self.ivars().focus(true); }
        #[method(windowDidResignKey:)]
        fn resign_key(&self, _: &NSNotification) { self.ivars().focus(false); }
        #[method(windowDidResize:)]
        fn resize(&self, _: &NSNotification) {
            if let Some(mtm) = MainThreadMarker::new() { wake(mtm); }
        }
        #[method(windowDidChangeBackingProperties:)]
        fn change_backing(&self, _: &NSNotification) {
            if let Some(mtm) = MainThreadMarker::new() { wake(mtm); }
        }
        #[method(windowDidChangeOcclusionState:)]
        fn change_occlusion(&self, _: &NSNotification) {
            if let Some(mtm) = MainThreadMarker::new() { wake(mtm); }
        }
    }
);

struct Slot {
    window: Retained<NSWindow>,
    view: Retained<View>,
    _delegate: Retained<Delegate>,
    focused: bool,
    backing: Option<(NSRect, f64)>,
    sheet: Option<Sheet>,
}

impl Slot {
    fn new(mtm: MainThreadMarker, model: Box<NativeWidgetFrame>) -> Result<Self> {
        let rect = NSRect::new(
            NSPoint::new(0., 0.),
            NSSize::new(
                f64::from(model.options().width),
                f64::from(model.options().height),
            ),
        );
        let title = NSString::from_str(&model.options().title);
        let view = View::new(mtm, model, rect);
        // SAFETY: all top-level and view objects are created on the main thread.
        let (window, delegate) = unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                mtm.alloc(),
                rect,
                NSWindowStyleMask::Titled
                    | NSWindowStyleMask::Closable
                    | NSWindowStyleMask::Miniaturizable
                    | NSWindowStyleMask::Resizable,
                NSBackingStoreType::NSBackingStoreBuffered,
                false,
            );
            window.setReleasedWhenClosed(false);
            window.setTitle(&title);
            let delegate: Retained<Delegate> =
                msg_send_id![super(mtm.alloc::<Delegate>().set_ivars(view.clone())), init];
            window.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            ax::attach(&view);
            window.setContentView(Some(&view));
            window.setAcceptsMouseMovedEvents(true);
            window.makeFirstResponder(Some(&view));
            window.center();
            view.raster(window.backingScaleFactor(), None)?;
            (window, delegate)
        };
        Ok(Self {
            window,
            view,
            _delegate: delegate,
            focused: false,
            backing: None,
            sheet: None,
        })
    }

    fn show(&self) {
        self.window.makeKeyAndOrderFront(None);
    }

    fn step(
        &mut self,
        host: &mut NativeDesktopHost,
        mtm: MainThreadMarker,
        now: Instant,
        opened: &mut VecDeque<Box<NativeWidgetFrame>>,
    ) -> Result<Option<Instant>> {
        let view = &self.view;
        let state = view.ivars();
        if let Some(error) = state.failure.take() {
            return Err(error);
        }
        let completed = self.sheet.as_ref().and_then(Sheet::take);
        if completed.is_some() {
            self.sheet = None;
            state.modal.set(false);
        }
        let focused = view.owns_input();
        let focus_changed = self.focused != focused;
        if focus_changed {
            view.focus(focused);
            self.focused = focused;
        }
        let next = self
            .window
            .occlusionState()
            .contains(NSWindowOcclusionState::Visible);
        let geometry = (view.bounds(), self.window.backingScaleFactor());
        let geometry_changed = self.backing != Some(geometry);
        self.backing = Some(geometry);
        let (mut deadline, update, sheet, lost_owner) = {
            let mut frame = state.frame.borrow_mut();
            let previous = frame.appkit_text_epoch();
            let mut clipboard = Pasteboard(mtm);
            if let Some((id, choice)) = completed {
                opened.extend(host.complete_appkit(&mut frame, id, choice, &mut clipboard)?);
            }
            let mut sheet = None;
            if self.sheet.is_none() {
                loop {
                    let file = state.files.borrow_mut().pop_front();
                    let last = file.is_none();
                    let result = host.dispatch_appkit(&mut frame, file, &mut clipboard)?;
                    opened.extend(result.window);
                    sheet = result.sheet;
                    if sheet.is_some() || last {
                        break;
                    }
                }
            }
            // A geometry change will tick after resize in raster, so hover
            // and timer deadlines are based on the new backing bounds.
            let deadline = if geometry_changed {
                None
            } else {
                frame.tick(now, next).0
            };
            (
                deadline,
                geometry_changed || focus_changed || frame.needs_redraw(),
                sheet,
                previous.is_some() && previous != frame.appkit_text_epoch(),
            )
        };
        if lost_owner {
            view.discard_native();
        }
        let started_sheet = sheet.is_some();
        if let Some((id, request)) = sheet {
            view.focus(false);
            state.modal.set(true);
            self.focused = false;
            self.sheet = Some(Sheet::begin(mtm, &self.window, id, request));
        }
        if update || started_sheet {
            deadline = view.raster(geometry.1, Some((now, next)))?;
            if let Some(context) = view.inputContext() {
                context.invalidateCharacterCoordinates();
            }
        }
        ax::update(
            view,
            update || started_sheet,
            (focus_changed || started_sheet).then_some(self.focused),
        );
        Ok(deadline)
    }
}

pub(super) fn run(
    mut host: NativeDesktopHost,
    frames: impl IntoIterator<Item = Box<NativeWidgetFrame>>,
) -> Result<()> {
    let mtm = MainThreadMarker::new().ok_or_else(|| {
        SceneAppError::EventLoop("AppKit requires the process main thread".into())
    })?;
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    // SAFETY: this is the single application on the main thread. AppKit still
    // owns sending native events and native modal loops; we pump its default mode.
    unsafe {
        app.finishLaunching();
    }
    let mut slots = autoreleasepool(|_| -> Result<_> {
        let slots = frames
            .into_iter()
            .map(|frame| Slot::new(mtm, frame))
            .collect::<Result<Vec<_>>>()?;
        for slot in &slots {
            slot.show();
        }
        Ok(slots)
    })?;
    while !slots.is_empty() {
        autoreleasepool(|_| -> Result<()> {
            let now = Instant::now();
            let mut deadline: Option<Instant> = None;
            let mut opened = VecDeque::new();
            for slot in &mut slots {
                if slot.view.ivars().closed.get() {
                    continue;
                }
                let next = slot.step(&mut host, mtm, now, &mut opened)?;
                deadline = deadline.into_iter().chain(next).min();
            }
            slots.retain(|slot| !slot.view.ivars().closed.get());
            for child in opened {
                let slot = Slot::new(mtm, child)?;
                slot.show();
                slots.push(slot);
            }
            if slots.is_empty() {
                return Ok(());
            }
            // SAFETY: all Objective-C event and run-loop objects are main-thread
            // local. No frame/AX borrow is held while sending the event.
            unsafe {
                app.updateWindows();
                let until = if let Some(deadline) = deadline {
                    NSDate::dateWithTimeIntervalSinceNow(
                        deadline
                            .saturating_duration_since(Instant::now())
                            .as_secs_f64(),
                    )
                } else {
                    NSDate::distantFuture()
                };
                if let Some(event) = app.nextEventMatchingMask_untilDate_inMode_dequeue(
                    NSEventMask::Any,
                    Some(&until),
                    NSDefaultRunLoopMode,
                    true,
                ) && (event.r#type() != NSEventType::ApplicationDefined
                    || event.subtype().0 != WAKE)
                {
                    app.sendEvent(&event);
                }
            }
            Ok(())
        })?;
    }
    Ok(())
}
