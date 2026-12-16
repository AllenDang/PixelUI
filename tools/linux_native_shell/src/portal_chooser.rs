//! Native FileChooser comparison. The retained callback/validation is unchanged.
use pixelui::desktop::{FileChoice, FileDialog, native_portal_file_uri};
use std::{
    ffi::{CStr, CString, OsStr, c_char, c_int, c_void},
    os::unix::ffi::OsStrExt,
    path::PathBuf,
    ptr::null,
};

unsafe extern "C" {
    fn pixelui_gallery_choose(
        parent: *const c_char,
        title: *const c_char,
        suggestion: *const c_char,
        from_uri: *mut c_int,
    ) -> *mut c_char;
    fn g_free(value: *mut c_void);
}

pub(crate) fn choose(request: FileDialog, parent: &CStr) -> FileChoice {
    let (title, name) = match request {
        FileDialog::Open { title } => (title, None),
        FileDialog::Save {
            title,
            suggested_name,
        } => (title, Some(suggested_name)),
        FileDialog::Options { .. } => return FileChoice::NoSelection,
    };
    let (Ok(title), Ok(name)) = (CString::new(title), name.map(CString::new).transpose()) else {
        return FileChoice::NoSelection;
    };
    let mut from_uri = 0;
    // SAFETY: the option strings live through synchronous selection; `from_uri`
    // is written exactly once. A non-null return owns a GLib allocation.
    let path = unsafe {
        pixelui_gallery_choose(
            parent.as_ptr(),
            title.as_ptr(),
            name.as_deref().map_or(null(), CStr::as_ptr),
            &mut from_uri,
        )
    };
    if path.is_null() {
        return FileChoice::NoSelection;
    }
    // SAFETY: C returns a NUL-terminated buffer from GIO/GLib, never a borrowed
    // pointer. Both result paths copy it before freeing the original allocation.
    let bytes = unsafe { CStr::from_ptr(path) }.to_bytes();
    let result = if from_uri != 0 {
        native_portal_file_uri(bytes)
    } else {
        (bytes.starts_with(b"/") && !bytes.starts_with(b"//"))
            .then(|| PathBuf::from(OsStr::from_bytes(bytes)))
    };
    unsafe { g_free(path.cast()) };
    result.map_or(FileChoice::NoSelection, FileChoice::Selected)
}
