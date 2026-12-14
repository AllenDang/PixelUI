//! Call the real NSTextInputClient selector from a disposable main-thread consumer.
use crate::{
    WindowOptions,
    desktop::{NativeWidgetFrame, SceneWindow, WidgetWindow},
    input::Input,
    raster::ExtentPx,
    scene::{NodeSpec, RectPx, Rgba, Scene},
    text::{TextMode, TextOptions},
    widgets::{TextField, Theme, Widget, Widgets},
};
use objc2::{DeclaredClass, msg_send};
use objc2_app_kit::{NSApplication, NSBackingStoreType, NSView, NSWindow, NSWindowStyleMask};
use objc2_foundation::{MainThreadMarker, NSNotFound, NSPoint, NSRange, NSRect, NSSize};
use std::error::Error;

fn first_rect(view: &NSView, requested: NSRange, actual: *mut NSRange) -> NSRect {
    // SAFETY: the receiver is our live main-thread View subclass. The optional
    // out pointer is either null or a mutable NSRange for the synchronous call.
    unsafe { msg_send![view, firstRectForCharacterRange: requested, actualRange: actual] }
}

pub fn verify() -> Result<(), Box<dyn Error>> {
    let mtm = MainThreadMarker::new().ok_or("the text geometry probe requires the main thread")?;
    let _app = NSApplication::sharedApplication(mtm);
    let viewport = RectPx {
        left: 0,
        top: 0,
        right: 512,
        bottom: 288,
    };
    let theme = Theme::default();
    let mut scene = Scene::new(viewport)?;
    let mut widgets = Widgets::new(theme)?;
    let mut add = |top, bottom, field| -> Result<_, Box<dyn Error>> {
        let node = scene.insert(NodeSpec {
            parent: None,
            bounds: RectPx {
                top,
                bottom,
                ..viewport
            },
            visible: true,
            hit_testable: true,
            focusable: true,
            fill: Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            },
        })?;
        widgets.bind(&scene, node, Widget::TextField(Box::new(field)))?;
        Ok(node)
    };
    let body = add(
        8,
        190,
        TextField::new(
            TextOptions {
                mode: TextMode::MultiLine,
                ..TextOptions::default()
            },
            "A😀\nZ".into(),
        )?,
    )?;
    add(198, 282, TextField::password(64, "private".into())?)?;
    scene.set_focus(Some(body))?;
    let mut frame = Box::new(NativeWidgetFrame::new(WidgetWindow {
        view: SceneWindow {
            options: WindowOptions {
                title: "AppKit range fixture".into(),
                width: 256,
                height: 144,
            },
            scene,
            layout: None,
            background: theme.workspace,
        },
        widgets,
    })?);
    frame.resize(
        ExtentPx {
            width: 512,
            height: 288,
        },
        2.,
    )?;
    frame.input(Input::WindowFocused { focused: true }, false)?;
    let content = NSRect::new(NSPoint::new(41., 79.), NSSize::new(256., 144.));
    let view = super::view::View::new(mtm, frame, NSRect::new(NSPoint::default(), content.size));
    // SAFETY: AppKit construction and teardown are on the process main thread.
    // The hidden window is never activated, and does not retain any responder
    // or callback after it is closed and its last Rust reference goes away.
    let window = unsafe {
        let window = NSWindow::initWithContentRect_styleMask_backing_defer(
            mtm.alloc(),
            content,
            NSWindowStyleMask::Titled,
            NSBackingStoreType::NSBackingStoreBuffered,
            false,
        );
        window.setReleasedWhenClosed(false);
        window.setContentView(Some(&view));
        window
    };
    let missing = NSRange::new(NSNotFound as usize, 0);
    let mut actual = missing;
    let first = first_rect(&view, NSRange::new(0, 5), &mut actual);
    let coverage = actual;
    let second = first_rect(&view, NSRange::new(4, 1), &mut actual);
    let second_coverage = actual;
    let caret = first_rect(&view, NSRange::new(0, 0), &mut actual);
    let caret_coverage = actual;
    let probe = first_rect(&view, NSRange::new(0, 0), std::ptr::null_mut());
    let invalid = first_rect(&view, NSRange::new(2, 1), &mut actual);
    let invalid_coverage = actual;
    super::text_accessibility::verify(&view)?;
    // Change focus within the *same* retained frame via its normal key path.
    let state = view.ivars();
    state.modal.set(true);
    let modal = first_rect(&view, NSRange::new(0, 1), &mut actual);
    let modal_coverage = actual;
    state.modal.set(false);
    state.frame.borrow_mut().input(
        Input::Key {
            key: crate::input::Key::Tab(crate::scene::FocusDirection::Forward),
            phase: crate::input::Phase::Pressed,
        },
        false,
    )?;
    let password = first_rect(&view, NSRange::new(0, 0), &mut actual);
    let password_coverage = actual;
    let focused_password = state.frame.borrow_mut().type_character('x');
    window.close();
    if !(coverage == NSRange::new(0, 4)
        && second_coverage == NSRange::new(4, 1)
        && first.size.width > 0.
        && second.size.width > 0.
        && first.origin.y > second.origin.y
        && first.origin.x >= content.origin.x
        && first.origin.y >= content.origin.y
        && caret_coverage == NSRange::new(0, 0)
        && caret.size.width == 0.
        && caret.size.height > 0.
        && caret.origin == first.origin
        && probe == caret
        && invalid == NSRect::default()
        && invalid_coverage == missing
        && modal == NSRect::default()
        && modal_coverage == missing
        && focused_password
        && password == NSRect::default()
        && password_coverage == missing)
    {
        return Err(format!("wrong AppKit fragment: {coverage:?} {first:?}, {second_coverage:?} {second:?}, caret {caret_coverage:?} {caret:?}, invalid {invalid_coverage:?}, password {password_coverage:?}").into());
    }
    println!(
        "AppKit firstRect: screen-space wrapping, caret, surrogate rejection and password isolation verified"
    );
    Ok(())
}
