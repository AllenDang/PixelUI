//! Bounded native pipe transfers and local file URI parsing for Wayland.

use std::{
    ffi::OsString,
    io::{self, Read, Write},
    os::{fd::AsFd, unix::ffi::OsStringExt},
    path::PathBuf,
    time::{Duration, Instant},
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{OFlags, fcntl_getfl, fcntl_setfl},
};

const TRANSFER_TIMEOUT: Duration = Duration::from_millis(250);
const MAX_FILES: usize = 256;

fn wait(fd: &impl AsFd, flags: PollFlags, deadline: Instant) -> io::Result<()> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(io::ErrorKind::TimedOut.into());
    }
    let timeout = Timespec {
        tv_sec: remaining.as_secs() as i64,
        tv_nsec: i64::from(remaining.subsec_nanos()),
    };
    match poll(&mut [PollFd::new(fd, flags)], Some(&timeout)) {
        Ok(0) => Err(io::ErrorKind::TimedOut.into()),
        Ok(_) | Err(rustix::io::Errno::INTR) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn wait_writable(fd: &impl AsFd, deadline: Instant) -> io::Result<()> {
    wait(fd, PollFlags::OUT, deadline)
}

pub(super) fn read(mut pipe: impl Read + AsFd, limit: usize) -> io::Result<Vec<u8>> {
    fcntl_setfl(&pipe, fcntl_getfl(&pipe)? | OFlags::NONBLOCK)?;
    let deadline = Instant::now() + TRANSFER_TIMEOUT;
    let mut data = Vec::new();
    let mut buffer = [0; 8192];
    loop {
        wait(&pipe, PollFlags::IN, deadline)?;
        match pipe.read(&mut buffer) {
            Ok(0) => return Ok(data),
            Ok(count) if count <= limit.saturating_sub(data.len()) => {
                data.extend_from_slice(&buffer[..count])
            }
            Ok(_) => return Err(io::ErrorKind::InvalidData.into()),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) => {}
            Err(error) => return Err(error),
        }
    }
}

pub(super) fn write(mut pipe: impl Write + AsFd, mut data: &[u8]) -> io::Result<()> {
    fcntl_setfl(&pipe, fcntl_getfl(&pipe)? | OFlags::NONBLOCK)?;
    let deadline = Instant::now() + TRANSFER_TIMEOUT;
    while !data.is_empty() {
        wait(&pipe, PollFlags::OUT, deadline)?;
        match pipe.write(data) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(count) => data = &data[count..],
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

pub(super) fn file_paths(payload: &[u8]) -> impl Iterator<Item = PathBuf> + '_ {
    payload
        .split(|&b| b == b'\n')
        .filter_map(|line| local_file_uri(line.strip_suffix(b"\r").unwrap_or(line)))
        .take(MAX_FILES)
}

pub(super) fn local_file_uri(uri: &[u8]) -> Option<PathBuf> {
    let rest = uri.strip_prefix(b"file://")?;
    let slash = rest.iter().position(|&b| b == b'/')?;
    let authority = &rest[..slash];
    if !authority.is_empty() && !authority.eq_ignore_ascii_case(b"localhost") {
        return None;
    }
    decode(&rest[slash..])
}

fn decode(input: &[u8]) -> Option<PathBuf> {
    let mut path = Vec::with_capacity(input.len());
    let mut bytes = input.iter().copied();
    while let Some(byte) = bytes.next() {
        let decoded = match byte {
            b'%' => hex(bytes.next()?)? * 16 + hex(bytes.next()?)?,
            b'?' | b'#' => return None,
            0..=32 | 127 => return None,
            byte => byte,
        };
        if decoded == 0 {
            return None;
        }
        path.push(decoded);
    }
    // A repeated leading slash must not turn a supposedly local URI into an authority.
    if !path.starts_with(b"/") || path.starts_with(b"//") {
        return None;
    }
    Some(PathBuf::from(OsString::from_vec(path)))
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustix::pipe::pipe;
    use std::fs::File;

    #[test]
    fn file_list_keeps_unicode_and_non_utf8_bytes_but_rejects_remote_or_malformed_uris() {
        let paths: Vec<_> = file_paths(b"#items\r\nfile:///tmp/%E6%A9%8B%20%23.txt\r\nfile://localhost/tmp/%FF\nfile://host/tmp/file\nhttps://example.invalid/a\nfile:///tmp/a%00b\nfile:///tmp/%zz\nfile:////host/file\nfile:///tmp/no#fragment\n").collect();
        assert_eq!(
            paths,
            vec![
                PathBuf::from("/tmp/橋 #.txt"),
                PathBuf::from(OsString::from_vec(b"/tmp/\xff".to_vec()))
            ]
        );
    }

    #[test]
    fn invalid_lines_do_not_consume_the_delivered_file_limit() {
        let payload = b"file://remote/tmp/no\nfile:///tmp/yes\n".repeat(MAX_FILES + 1);
        assert_eq!(file_paths(&payload).count(), MAX_FILES);
    }

    #[test]
    fn single_local_uri_preserves_encoded_octets_without_reading_a_list() {
        assert_eq!(
            local_file_uri(b"file://LOCALHOST/tmp/%FF%0A"),
            Some(PathBuf::from(OsString::from_vec(b"/tmp/\xff\n".to_vec())))
        );
        for invalid in [
            &b"file://remote/tmp/a"[..],
            &b"file:///tmp/a\nfile:///tmp/b"[..],
            &b"file:///%2Ftmp/a"[..],
            &b"file:///tmp/a%00"[..],
        ] {
            assert_eq!(local_file_uri(invalid), None);
        }
    }

    #[test]
    fn bounded_pipe_preserves_bytes_and_rejects_oversized_payload() {
        let (rx, tx) = pipe().unwrap();
        write(File::from(tx), "橋".as_bytes()).unwrap();
        assert_eq!(read(File::from(rx), 3).unwrap(), "橋".as_bytes());
        let (rx, tx) = pipe().unwrap();
        write(File::from(tx), b"AB").unwrap();
        assert_eq!(
            read(File::from(rx), 1).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn a_stalled_peer_times_out_without_returning_a_partial_clipboard_payload() {
        let (rx, tx) = pipe().unwrap();
        let mut writer = File::from(tx);
        writer.write_all(b"prefix").unwrap();
        // Keep the peer open without sending EOF. The caller cannot accept
        // a truncated selection simply because its first chunk was valid.
        assert_eq!(
            read(File::from(rx), 16).unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
        drop(writer);
    }

    #[test]
    fn abandoned_receiver_returns_a_broken_pipe_instead_of_waiting() {
        let (rx, tx) = pipe().unwrap();
        drop(rx);
        assert_eq!(
            write(File::from(tx), b"selection").unwrap_err().kind(),
            io::ErrorKind::BrokenPipe
        );
    }
}
