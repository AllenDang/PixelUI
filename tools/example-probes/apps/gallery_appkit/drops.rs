//! Decode AppKit file-URL drops without opening files or re-encoding native paths.
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSDragOperation, NSDraggingInfo, NSPasteboardTypeFileURL};
use objc2_foundation::{NSString, NSURL};
use std::{ffi::CStr, os::unix::ffi::OsStrExt, path::PathBuf};

pub(super) fn paths(sender: &ProtocolObject<dyn NSDraggingInfo>) -> Vec<PathBuf> {
    // SAFETY: source, pasteboard and entries are retained for the duration of
    // AppKit's main-thread drag callback. Only locally addressable file URLs are accepted.
    unsafe {
        if !sender
            .draggingSourceOperationMask()
            .contains(NSDragOperation::Copy)
        {
            return Vec::new();
        }
        let Some(items) = sender.draggingPasteboard().pasteboardItems() else {
            return Vec::new();
        };
        (0..items.count())
            .filter_map(|index| {
                items
                    .objectAtIndex(index)
                    .stringForType(NSPasteboardTypeFileURL)
            })
            .filter_map(|url| local_path(&url))
            .collect()
    }
}

fn local_path(value: &NSString) -> Option<PathBuf> {
    // SAFETY: URLWithString returns an owned URL or None on invalid input.
    let url = unsafe { NSURL::URLWithString(value)? };
    url_path(&url)
}

pub(super) fn url_path(url: &NSURL) -> Option<PathBuf> {
    // SAFETY: the file-system representation is written into this bounded
    // buffer and copied before it goes out of scope.
    unsafe {
        if url.absoluteString()?.to_string().contains("%00") {
            return None;
        }
        if !url.isFileURL()
            || url.host().is_some_and(|host| {
                let host = host.to_string();
                !host.is_empty() && !host.eq_ignore_ascii_case("localhost")
            })
        {
            return None;
        }
        let mut buf = [0_u8; 4096];
        let start = std::ptr::NonNull::from(&mut buf[0]).cast();
        if !url.getFileSystemRepresentation_maxLength(start, buf.len() as _) {
            return None;
        }
        let bytes = CStr::from_bytes_until_nul(&buf).ok()?.to_bytes();
        let path = std::ffi::OsStr::from_bytes(bytes);
        let path = std::path::Path::new(path);
        path.is_absolute().then(|| path.to_path_buf())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_local_file_urls_without_accepting_remote_uris() {
        assert_eq!(
            local_path(&NSString::from_str(
                "file:///tmp/%E5%89%8D%E6%A9%8B%E5%BE%8C%20%F0%9F%98%80.txt"
            ))
            .unwrap(),
            PathBuf::from("/tmp/前橋後 😀.txt")
        );
        assert!(local_path(&NSString::from_str("file://host.invalid/tmp/file")).is_none());
        assert!(local_path(&NSString::from_str("https://example.invalid/file")).is_none());
        assert!(local_path(&NSString::from_str("file:///tmp/name%00tail")).is_none());
    }
}
