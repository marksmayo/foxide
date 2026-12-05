use super::{Event, Handle, Param};
use std::ffi::{c_char, c_int, c_void};

pub(super) unsafe extern "C" fn test_command(_: Handle, _: *const *const c_char) -> c_int {
    0
}

pub(super) unsafe extern "C" fn test_property(_: Handle, _: *const c_char) -> *mut c_char {
    std::ptr::null_mut()
}

pub(super) unsafe extern "C" fn test_set_property(
    _: Handle,
    _: *const c_char,
    _: c_int,
    _: *mut c_void,
) -> c_int {
    0
}

pub(super) unsafe extern "C" fn test_free(_: *mut c_void) {}

pub(super) unsafe extern "C" fn test_wait_event(_: Handle, _: f64) -> *const Event {
    std::ptr::null()
}

pub(super) unsafe extern "C" fn test_destroy(_: Handle) {}

pub(super) unsafe extern "C" fn test_render_create(
    _: *mut Handle,
    _: Handle,
    _: *mut Param,
) -> c_int {
    0
}

pub(super) unsafe extern "C" fn test_render(_: Handle, _: *mut Param) -> c_int {
    0
}

pub(super) unsafe extern "C" fn test_render_update(_: Handle) -> u64 {
    0
}

pub(super) unsafe extern "C" fn test_render_free(_: Handle) {}

pub(super) unsafe extern "C" fn test_render_callback(
    _: Handle,
    _: Option<extern "C" fn(*mut c_void)>,
    _: *mut c_void,
) {
}
