//! Development-only XIM commit/undo probe using one native XIC per top-level.
//! The server owns preedit; this probe does not implement app-rendered marks.

use crate::{Result, contents::Contents};
use pixelui::text::Edit;
#[cfg(feature = "shell-fixtures")]
use pixelui::text::{TextEditor, TextOptions};
use std::{
    ffi::{c_char, c_int, c_long, c_ulong, c_void},
    marker::PhantomData,
    ptr::{NonNull, null, null_mut},
};

type Ptr = *mut c_void;

#[link(name = "libX11.so.6", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    fn XSupportsLocale() -> c_int;
    fn XSetLocaleModifiers(modifiers: *const c_char) -> *mut c_char;
    fn XOpenIM(display: Ptr, database: Ptr, res_name: *mut c_char, res_class: *mut c_char) -> Ptr;
    fn XCloseIM(method: Ptr) -> c_int;
    fn XCreateIC(method: Ptr, ...) -> Ptr;
    fn XGetICValues(context: Ptr, ...) -> *mut c_char;
    fn XDestroyIC(context: Ptr);
    fn XSetICFocus(context: Ptr);
    fn XUnsetICFocus(context: Ptr);
    fn Xutf8ResetIC(context: Ptr) -> *mut c_char;
    fn Xutf8LookupString(
        context: Ptr,
        event: Ptr,
        bytes: *mut c_char,
        capacity: c_int,
        symbol: *mut c_ulong,
        status: *mut c_int,
    ) -> c_int;
    fn XFree(ptr: Ptr) -> c_int;
}
unsafe extern "C" {
    fn setlocale(category: c_int, locale: *const c_char) -> *mut c_char;
}

pub struct Method(NonNull<c_void>);
impl Method {
    /// Only called on the standalone main thread, with the display kept live.
    pub unsafe fn open(display: Ptr) -> Result<Self> {
        // SAFETY: caller owns the display; all uses of glibc locale and Xlib
        // run on this thread. 0 is LC_CTYPE on the Linux glibc probe target.
        unsafe {
            if setlocale(0, c"".as_ptr()).is_null()
                || XSupportsLocale() == 0
                || XSetLocaleModifiers(c"".as_ptr()).is_null()
            {
                return Err("Xlib does not support the configured locale/modifiers".into());
            }
            Ok(Self(
                NonNull::new(XOpenIM(display, null_mut(), null_mut(), null_mut()))
                    .ok_or("XOpenIM failed: start the requested XIM server and set XMODIFIERS")?,
            ))
        }
    }

    pub fn context(
        &self,
        window: c_ulong,
        #[cfg(feature = "shell-fixtures")] title: Option<&'static str>,
        #[cfg(feature = "shell-fixtures")] standalone: bool,
    ) -> Result<WindowInput<'_>> {
        #[cfg(feature = "shell-fixtures")]
        let editor = standalone
            .then(|| TextEditor::new(TextOptions::default(), String::new()))
            .transpose()?;
        // SAFETY: method and top-level are live. Xlib varargs use unsigned
        // long for XIMStyle/Window and end at a null attribute pointer.
        let ic = unsafe {
            XCreateIC(
                self.0.as_ptr(),
                c"inputStyle".as_ptr(),
                0x408 as c_ulong,
                c"clientWindow".as_ptr(),
                window,
                c"focusWindow".as_ptr(),
                window,
                null::<c_char>(),
            )
        };
        Ok(WindowInput {
            ic: NonNull::new(ic).ok_or("XIM server rejected PreeditNothing/StatusNothing")?,
            #[cfg(feature = "shell-fixtures")]
            title,
            #[cfg(feature = "shell-fixtures")]
            editor,
            focused: false,
            method: PhantomData,
        })
    }
}
impl Drop for Method {
    fn drop(&mut self) {
        // SAFETY: the borrowing XICs drop before the method.
        unsafe {
            XCloseIM(self.0.as_ptr());
        }
    }
}

pub struct WindowInput<'a> {
    ic: NonNull<c_void>,
    #[cfg(feature = "shell-fixtures")]
    title: Option<&'static str>,
    #[cfg(feature = "shell-fixtures")]
    editor: Option<TextEditor>,
    focused: bool,
    method: PhantomData<&'a Method>,
}
impl WindowInput<'_> {
    pub fn filter_mask(&self) -> c_long {
        let mut mask = 0 as c_long;
        // SAFETY: live XIC and a correctly sized XNFilterEvents output.
        let unknown = unsafe {
            XGetICValues(
                self.ic.as_ptr(),
                c"filterEvents".as_ptr(),
                &mut mask as *mut c_long,
                null::<c_char>(),
            )
        };
        if unknown.is_null() { mask } else { 0 }
    }

    pub fn focus(&mut self, focused: bool) {
        if self.focused == focused {
            return;
        }
        self.focused = focused;
        // SAFETY: both calls use this window's live XIC on the event thread.
        unsafe {
            if focused {
                XSetICFocus(self.ic.as_ptr());
            } else {
                self.reset();
                XUnsetICFocus(self.ic.as_ptr());
            }
        }
    }

    pub fn reset(&mut self) {
        // SAFETY: Xlib returns either null or an owned client allocation.
        unsafe {
            let discarded = Xutf8ResetIC(self.ic.as_ptr());
            if !discarded.is_null() {
                XFree(discarded.cast());
            }
        }
    }

    /// `event` points to a complete XKeyEvent from XNextEvent after XFilterEvent.
    pub unsafe fn key(&mut self, event: Ptr, mods: u32, contents: &mut Contents) -> Result<bool> {
        if !self.focused {
            return Ok(false);
        }
        let mut bytes = [0_u8; 4096];
        let mut symbol = 0;
        let mut status = 0;
        // SAFETY: caller supplies a live XKeyEvent; buffer and outputs are
        // valid for all writes and the returned length is checked below.
        let n = unsafe {
            Xutf8LookupString(
                self.ic.as_ptr(),
                event,
                bytes.as_mut_ptr().cast(),
                bytes.len() as c_int,
                &mut symbol,
                &mut status,
            )
        };
        if status == -1 {
            return Err("XIM commit exceeded probe buffer".into());
        }
        let undo = mods & 4 != 0 && matches!(symbol, 0x5a | 0x7a);
        #[cfg(feature = "widget-probe")]
        if undo && contents.widget_mut().is_some() {
            // After native lookup the shell routes Ctrl+Z and Ctrl+Shift+Z
            // through the retained editor, preserving the distinction.
            return Ok(false);
        }
        let edit = if undo {
            Edit::Undo
        } else if matches!(status, 2 | 4) && n > 0 {
            let text =
                std::str::from_utf8(bytes.get(..n as usize).ok_or("invalid XIM string length")?)?;
            if text.chars().any(char::is_control) {
                return Ok(false);
            }
            Edit::Insert(text)
        } else {
            return Ok(false);
        };
        match contents {
            #[cfg(feature = "shell-fixtures")]
            Contents::Toggle(_) => {
                let editor = self
                    .editor
                    .as_mut()
                    .ok_or("missing standalone XIM editor")?;
                editor.apply(edit)?;
                if let Some(title) = self.title {
                    println!("XIM {title}: {:?}", editor.text());
                }
            }
            #[cfg(feature = "widget-probe")]
            Contents::Editor(frame) => {
                let changed = match edit {
                    Edit::Insert(value) => frame.commit(value),
                    edit => frame.edit(edit)?,
                };
                #[cfg(not(feature = "shell-fixtures"))]
                let _ = changed;
                #[cfg(feature = "shell-fixtures")]
                if changed
                    && let Some(title) = self.title
                    && let Some(editor) = frame.editor()
                {
                    println!("XIM {title}: {:?}", editor.text());
                }
            }
        }
        Ok(true)
    }
}
impl Drop for WindowInput<'_> {
    fn drop(&mut self) {
        self.focus(false);
        // SAFETY: uniquely owns this XIC; parent method remains live.
        unsafe {
            XDestroyIC(self.ic.as_ptr());
        }
    }
}
