//! Single display socket readiness up to a retained-widget deadline.
use std::{
    ffi::{c_int, c_short, c_ulong},
    io,
    os::fd::RawFd,
    time::Instant,
};

#[repr(C)]
struct PollFd {
    fd: c_int,
    events: c_short,
    revents: c_short,
}

unsafe extern "C" {
    fn poll(fds: *mut PollFd, len: c_ulong, timeout_ms: c_int) -> c_int;
}

pub(crate) fn wait(fd: RawFd, deadline: Instant) -> io::Result<bool> {
    let mut fds = PollFd {
        fd,
        events: 1,
        revents: 0,
    }; // POLLIN
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let timeout = remaining
            .as_nanos()
            .div_ceil(1_000_000)
            .min(i32::MAX as u128) as i32;
        // SAFETY: one initialized pollfd with a live display fd and its bounded timeout.
        match unsafe { poll(&mut fds, 1, timeout) } {
            0 => return Ok(false),
            1 => return Ok(true), // Hangup/error also wakes the display backend.
            _ => {
                let error = io::Error::last_os_error();
                if error.kind() != io::ErrorKind::Interrupted {
                    return Err(error);
                }
            }
        }
    }
}

#[cfg(any(feature = "gallery-ax-probe", feature = "gallery-xlib-clipboard-probe"))]
pub(crate) fn wait_ax(display: RawFd, wake: RawFd, deadline: Option<Instant>) -> io::Result<bool> {
    let mut fds = [
        PollFd {
            fd: display,
            events: 1,
            revents: 0,
        },
        PollFd {
            fd: wake,
            events: 1,
            revents: 0,
        },
    ];
    loop {
        let timeout = deadline.map_or(-1, |deadline| {
            deadline
                .saturating_duration_since(Instant::now())
                .as_nanos()
                .div_ceil(1_000_000)
                .min(i32::MAX as u128) as i32
        });
        // SAFETY: both records describe live descriptors on this event loop.
        if unsafe { poll(fds.as_mut_ptr(), fds.len() as c_ulong, timeout) } >= 0 {
            return Ok(fds[0].revents != 0);
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}
