//! One coalescing Linux wake counter shared by native AX and selection workers.
use std::{
    ffi::{c_int, c_uint},
    fs::File,
    io::{self, Read, Write},
    os::fd::{AsRawFd, FromRawFd, RawFd},
    sync::Arc,
};

// Linux x86-64 eventfd flags (the native-shell comparison's target).
const EFD_CLOEXEC: c_int = 0o2_000_000;
const EFD_NONBLOCK: c_int = 0o4_000;

unsafe extern "C" {
    fn eventfd(initial: c_uint, flags: c_int) -> c_int;
}

#[derive(Clone)]
pub(crate) struct Wake(Arc<File>);

impl Wake {
    pub(crate) fn new() -> io::Result<Self> {
        // SAFETY: eventfd takes only an initial count and defined Linux flags.
        let fd = unsafe { eventfd(0, EFD_CLOEXEC | EFD_NONBLOCK) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a successful eventfd call returns a new owned descriptor.
        Ok(Self(Arc::new(unsafe { File::from_raw_fd(fd) })))
    }

    pub(crate) fn notify(&self) -> io::Result<()> {
        self.add(1)
    }

    fn add(&self, amount: u64) -> io::Result<()> {
        let bytes = amount.to_ne_bytes();
        loop {
            match (&*self.0).write(&bytes) {
                Ok(8) => return Ok(()),
                Ok(_) => return Err(io::ErrorKind::WriteZero.into()),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                // A saturated counter already has a readable notification.
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                Err(error) => return Err(error),
            }
        }
    }

    pub(crate) fn drain(&self) -> io::Result<()> {
        let mut bytes = [0; 8];
        loop {
            match (&*self.0).read(&mut bytes) {
                Ok(8) => return Ok(()),
                Ok(_) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                Err(error) => return Err(error),
            }
        }
    }

    #[cfg(all(test, feature = "gallery-ax-probe"))]
    pub(crate) fn fill_for_test(&self) -> io::Result<()> {
        self.add(u64::MAX - 1)
    }
}

impl AsRawFd for Wake {
    fn as_raw_fd(&self) -> RawFd {
        self.0.as_raw_fd()
    }
}
