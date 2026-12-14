//! Exercise Cocoa's text-client selectors on two hidden native winit windows.
use objc2::{
    AnyThread, msg_send,
    runtime::{AnyObject, Bool},
};
use objc2_foundation::{NSAttributedString, NSNotFound, NSRange, NSRect, NSString};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    ptr,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::{PhysicalPosition, PhysicalSize},
    event::{Ime, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    window::{Window, WindowAttributes, WindowId},
};

#[derive(Default)]
struct App {
    windows: Vec<Window>,
    observed: Vec<(WindowId, Ime)>,
    deadline: Option<Instant>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, target: &ActiveEventLoop) {
        if self.deadline.is_some() {
            return;
        }
        self.deadline = Some(Instant::now() + Duration::from_secs(5));
        for title in ["Text client fixture A", "Text client fixture B"] {
            let window = target
                .create_window(
                    WindowAttributes::default()
                        .with_visible(false)
                        .with_title(title)
                        .with_inner_size(PhysicalSize::new(320, 160)),
                )
                .unwrap();
            assert_eq!(window.title(), title);
            self.windows.push(window);
        }
        assert_ne!(self.windows[0].id(), self.windows[1].id());
        let window = &self.windows[0];
        window.set_ime_allowed(true);
        window.set_ime_cursor_area(PhysicalPosition::new(12, 30), PhysicalSize::new(2, 18));
        let handle = window.window_handle().unwrap();
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
            panic!("expected a native AppKit view")
        };
        // SAFETY: the borrowed handle identifies winit's own live main-thread
        // NSView. Exercise its NSTextInputClient methods with AppKit's ABI.
        unsafe {
            let view = handle.ns_view.cast::<AnyObject>().as_ref();
            let missing = NSRange::new(NSNotFound as usize, 0);
            let marked: NSRange = msg_send![view, markedRange];
            assert_eq!(marked, missing);
            let mark = NSString::from_str("前😀e");
            let _: () = msg_send![view, setMarkedText: &*mark, selectedRange: NSRange::new(1, 2), replacementRange: missing];
            let active: Bool = msg_send![view, hasMarkedText];
            assert!(active.as_bool());
            let marked: NSRange = msg_send![view, markedRange];
            assert_eq!(marked, NSRange::new(0, 4));
            let rect: NSRect = msg_send![view, firstRectForCharacterRange: marked, actualRange: ptr::null_mut::<NSRange>()];
            assert!(rect.origin.x.is_finite() && rect.origin.y.is_finite());
            assert!(rect.size.width > 0. && rect.size.height > 0.);
            // Commit through the attributed-string path, not another NSString.
            let commit = NSAttributedString::initWithString(
                NSAttributedString::alloc(),
                &NSString::from_str("界é"),
            );
            let _: () = msg_send![view, insertText: &*commit, replacementRange: missing];
        }
    }

    fn window_event(&mut self, target: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if let WindowEvent::Ime(ime) = event {
            let committed = matches!(ime, Ime::Commit(_));
            self.observed.push((id, ime));
            if committed {
                let first = self.windows[0].id();
                assert_eq!(
                    self.observed,
                    [
                        (first, Ime::Enabled),
                        (first, Ime::Preedit("前😀e".into(), Some((3, 7)))),
                        (first, Ime::Preedit(String::new(), None)),
                        (first, Ime::Commit("界é".into())),
                    ],
                );
                target.exit();
            }
        }
    }

    fn about_to_wait(&mut self, target: &ActiveEventLoop) {
        if let Some(deadline) = self.deadline {
            assert!(
                Instant::now() < deadline,
                "native text client did not dispatch the complete batch: {:?}",
                self.observed,
            );
            target.set_control_flow(ControlFlow::WaitUntil(deadline));
        }
    }
}

fn main() {
    let event_loop = EventLoop::new().unwrap();
    let mut app = App::default();
    event_loop.run_app(&mut app).unwrap();
    assert_eq!(app.observed.len(), 4);
    println!(
        "winit: two hidden native windows, Cocoa UTF-16 mark and anchor, Unicode commit to the original window only"
    );
}
