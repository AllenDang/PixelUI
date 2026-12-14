//! Safe ownership wrapper for the optional, development-only C GDBus bridge.
use crate::Result;
use std::{
    ffi::{c_int, c_uint, c_void},
    ptr::NonNull,
};

unsafe extern "C" {
    fn probe_ax_open(x_fd: c_int) -> *mut c_void;
    fn probe_ax_free(bridge: *mut c_void);
    fn probe_ax_dispatch(bridge: *mut c_void, may_block: c_int) -> c_uint;
    fn probe_ax_update(bridge: *mut c_void, checked: c_int, focused: c_int);
}

pub struct Bridge(NonNull<c_void>);
impl Bridge {
    pub fn open(x_fd: c_int) -> Result<Self> {
        // SAFETY: X11 keeps the descriptor live until after Bridge is dropped.
        unsafe {
            Ok(Self(
                NonNull::new(probe_ax_open(x_fd)).ok_or("cannot register GIO AT-SPI bridge")?,
            ))
        }
    }
    pub fn dispatch(&mut self, may_block: bool) -> u32 {
        // SAFETY: exclusive main-thread access to the live bridge.
        unsafe { probe_ax_dispatch(self.0.as_ptr(), c_int::from(may_block)) }
    }
    pub fn update(&mut self, checked: bool, focused: bool) {
        // SAFETY: exclusive main-thread access to the live bridge.
        unsafe {
            probe_ax_update(self.0.as_ptr(), c_int::from(checked), c_int::from(focused));
        }
    }
}
impl Drop for Bridge {
    fn drop(&mut self) {
        // SAFETY: owns the only reference to the completed native registration.
        unsafe {
            probe_ax_free(self.0.as_ptr());
        }
    }
}
