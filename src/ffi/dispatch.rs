//! Grand Central Dispatch: handing work from a background thread to the main thread.

use std::ffi::c_void;

type Work = Box<dyn FnOnce() + Send>;

#[repr(C)]
struct DispatchQueue {
    _opaque: [u8; 0],
}

unsafe extern "C" {
    static _dispatch_main_q: DispatchQueue;
    fn dispatch_async_f(
        queue: *const DispatchQueue,
        context: *mut c_void,
        work: extern "C" fn(*mut c_void),
    );
}

/// Runs `work` on the main thread, soon. May be called from any thread. The main run loop
/// also serves this queue while a menu is open.
pub fn run_on_main(work: impl FnOnce() + Send + 'static) {
    let work: Work = Box::new(work);
    let context = Box::into_raw(Box::new(work));
    // SAFETY: the main queue exists for the whole life of the process, and `run_boxed` takes
    // back ownership of `context` exactly once.
    unsafe { dispatch_async_f(&raw const _dispatch_main_q, context.cast(), run_boxed) };
}

extern "C" fn run_boxed(context: *mut c_void) {
    // SAFETY: `context` is the pointer made by `Box::into_raw` in `run_on_main`, and the queue
    // calls this function once for it.
    let work = unsafe { Box::from_raw(context.cast::<Work>()) };
    work();
}
