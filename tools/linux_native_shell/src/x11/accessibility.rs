use super::*;
use crate::gallery_ax::Mailbox;
use accesskit::Rect;

#[link(name = "libX11.so.6", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    fn XTranslateCoordinates(
        display: Ptr,
        source: Window,
        dest: Window,
        x: c_int,
        y: c_int,
        dest_x: *mut c_int,
        dest_y: *mut c_int,
        child: *mut Window,
    ) -> c_int;
}

impl ProbeWindow<'_> {
    pub(super) fn attach_accessibility(&mut self, mailbox: &mut Mailbox) {
        if let Some(frame) = self.frame.widget_mut() {
            let width = f64::from(frame.options().width);
            let height = f64::from(frame.options().height);
            self.ax = Some(mailbox.attach());
            self.accessibility_bounds(width, height);
        }
    }

    pub(super) fn accessibility_bounds(&mut self, width: f64, height: f64) {
        let Some(ax) = &mut self.ax else {
            return;
        };
        let mut x = 0;
        let mut y = 0;
        let mut child = 0;
        let dpy = self.display.0.as_ptr();
        // SAFETY: initialized outputs on the display thread. An asynchronously
        // destroyed toplevel returns a failed translation/BadWindow.
        let success = unsafe {
            XTranslateCoordinates(
                dpy,
                self.window,
                XDefaultRootWindow(dpy),
                0,
                0,
                &mut x,
                &mut y,
                &mut child,
            )
        };
        if success != 0 {
            let (x, y) = (f64::from(x), f64::from(y));
            ax.bounds(Rect::new(x, y, x + width, y + height));
        }
    }
}
