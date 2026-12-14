//! The Gallery's real factories, with Xlib parenting for the existing picker.
use super::*;
use pixelui::desktop::NativeDesktopHost;
use pixelui::{desktop::DesktopError, text::TextClipboard};
#[cfg(not(feature = "gallery-gio-chooser-probe"))]
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawDisplayHandle,
    RawWindowHandle, WindowHandle, XlibDisplayHandle, XlibWindowHandle,
};

#[cfg(not(feature = "gallery-gio-chooser-probe"))]
struct Parent<'a> {
    display: &'a Display,
    screen: c_int,
    window: Window,
}
#[cfg(not(feature = "gallery-gio-chooser-probe"))]
impl HasDisplayHandle for Parent<'_> {
    fn display_handle(&self) -> std::result::Result<DisplayHandle<'_>, HandleError> {
        // SAFETY: the borrowed Display owns this display for the entire dialog.
        Ok(unsafe {
            DisplayHandle::borrow_raw(RawDisplayHandle::Xlib(XlibDisplayHandle::new(
                Some(self.display.0),
                self.screen,
            )))
        })
    }
}
#[cfg(not(feature = "gallery-gio-chooser-probe"))]
impl HasWindowHandle for Parent<'_> {
    fn window_handle(&self) -> std::result::Result<WindowHandle<'_>, HandleError> {
        // SAFETY: called only for the live top-level while dispatch is suspended.
        Ok(unsafe {
            WindowHandle::borrow_raw(RawWindowHandle::Xlib(XlibWindowHandle::new(self.window)))
        })
    }
}

pub(super) fn dispatch(
    entry: &mut ProbeWindow<'_>,
    host: &mut NativeDesktopHost,
    #[cfg(not(feature = "gallery-gio-chooser-probe"))] screen: c_int,
    file: Option<pixelui::desktop::FileEvent>,
    clipboard: &mut dyn TextClipboard<Error = DesktopError>,
) -> Result<Option<Contents>> {
    let Some(frame) = entry.frame.widget_mut() else {
        return Ok(None);
    };
    let window = entry.window;
    let display = entry.display;
    #[cfg(not(feature = "gallery-gio-chooser-probe"))]
    let parent = Parent {
        display: entry.display,
        screen,
        window: entry.window,
    };
    let child = host.dispatch_x11(frame, file, clipboard, |request| {
        if let Some(context) = entry.xim.as_mut() {
            context.focus(false);
        }
        #[cfg(not(feature = "gallery-gio-chooser-probe"))]
        let choice = NativeDesktopHost::choose_file(request, &parent);
        #[cfg(feature = "gallery-gio-chooser-probe")]
        let choice = {
            let parent = CString::new(format!("x11:{window:x}")).expect("numeric XID");
            crate::portal_chooser::choose(request, &parent)
        };
        let (mut focused, mut revert) = (0, 0);
        // SAFETY: the display and XGetInputFocus outputs are valid and local.
        unsafe {
            XGetInputFocus(display.0.as_ptr(), &mut focused, &mut revert);
        }
        (choice, focused == window)
    })?;
    Ok(child.map(Contents::Editor))
}
