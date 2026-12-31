//! Qt objects stay on the GUI thread. Copy a single JSON event across the
//! boundary and release the reply before dispatching the next widget event.
use serde_json::{json, Value};
use std::ffi::{c_char, c_void, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};

static INTERRUPTED: AtomicBool = AtomicBool::new(false);
extern "C" fn interrupt(_: libc::c_int) {
    INTERRUPTED.store(true, Ordering::Relaxed);
}

pub trait Controller {
    fn event(&mut self, kind: &str, data: Value) -> Value;
}

#[repr(C)]
pub struct Callbacks {
    model: *mut c_void,
    dispatch: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> *mut c_char,
    release: unsafe extern "C" fn(*mut c_char),
    interrupted: extern "C" fn() -> bool,
}

unsafe extern "C" fn reply<T: Controller>(
    model: *mut c_void,
    kind: *const c_char,
    data: *const c_char,
) -> *mut c_char {
    let output = catch_unwind(AssertUnwindSafe(|| {
        let kind = unsafe { CStr::from_ptr(kind) }.to_str().unwrap_or_default();
        let data =
            serde_json::from_slice(unsafe { CStr::from_ptr(data) }.to_bytes()).unwrap_or_default();
        unsafe { &mut *model.cast::<T>() }.event(kind, data)
    }))
    .unwrap_or_else(|_| json!({"error":"Invalid view state"}));
    CString::new(output.to_string())
        .expect("encoded JSON")
        .into_raw()
}

unsafe extern "C" fn release(data: *mut c_char) {
    if !data.is_null() {
        drop(unsafe { CString::from_raw(data) });
    }
}
extern "C" fn interrupted() -> bool {
    INTERRUPTED.load(Ordering::Relaxed)
}

pub fn run<T: Controller>(mut controller: T, view: unsafe extern "C" fn(Callbacks) -> i32) -> i32 {
    let old = unsafe { libc::signal(libc::SIGINT, interrupt as *const () as libc::sighandler_t) };
    let callbacks = Callbacks {
        model: (&mut controller as *mut T).cast(),
        dispatch: reply::<T>,
        release,
        interrupted,
    };
    // All callbacks are synchronous and stop before the view returns.
    let result = unsafe { view(callbacks) };
    if old != libc::SIG_ERR {
        unsafe { libc::signal(libc::SIGINT, old) };
    }
    if interrupted() {
        130
    } else {
        result
    }
}
