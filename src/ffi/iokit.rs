//! IOKit: the registry of drivers and devices, which is where the GPU publishes its statistics.
//! Talking to one of those drivers, the sensor chip's, is in [`super::smc`].

use std::ffi::{CStr, c_char, c_int};
use std::ptr;

use super::core_foundation::{CfOwned, CfRef};

const KERN_SUCCESS: c_int = 0;
const MAIN_PORT_DEFAULT: u32 = 0;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(name: *const c_char) -> CfRef;
    fn IOServiceGetMatchingServices(main_port: u32, matching: CfRef, iterator: *mut u32) -> c_int;
    fn IORegistryEntryGetChildIterator(
        entry: u32,
        plane: *const c_char,
        iterator: *mut u32,
    ) -> c_int;
    fn IORegistryEntryCreateCFProperty(
        entry: u32,
        key: CfRef,
        allocator: CfRef,
        options: u32,
    ) -> CfRef;
    fn IOIteratorNext(iterator: u32) -> u32;
    fn IOObjectRelease(object: u32) -> c_int;
}

/// An IOKit object handle this code owns. Released when dropped. Zero means "no object".
pub struct IoObject(u32);

impl IoObject {
    /// The handle itself, for the other bindings that take one.
    pub(super) fn as_raw(&self) -> u32 {
        self.0
    }

    /// One property of a registry entry, copied out.
    pub fn property(&self, key: &CfOwned) -> Option<CfOwned> {
        // SAFETY: `self.0` is a valid registry entry and `key` a valid string. The result is
        // a new object that this code owns.
        unsafe {
            CfOwned::adopt(IORegistryEntryCreateCFProperty(
                self.0,
                key.as_raw(),
                ptr::null(),
                0,
            ))
        }
    }

    /// The entries directly below this one in the service tree.
    pub fn children(&self) -> IoIterator {
        let mut iterator = 0u32;
        // SAFETY: `self.0` is a valid registry entry, the plane name is NUL-terminated, and
        // `iterator` receives a handle that this code then owns.
        let result = unsafe {
            IORegistryEntryGetChildIterator(self.0, c"IOService".as_ptr(), &mut iterator)
        };
        IoIterator::new(result, iterator)
    }
}

impl Drop for IoObject {
    fn drop(&mut self) {
        if self.0 != 0 {
            // SAFETY: `self.0` is a valid handle that this value owns, released exactly once.
            unsafe { IOObjectRelease(self.0) };
        }
    }
}

/// Walks a list of IOKit objects. Each object, and the list itself, is released when dropped.
pub struct IoIterator(IoObject);

impl IoIterator {
    fn new(result: c_int, iterator: u32) -> Self {
        IoIterator(IoObject(if result == KERN_SUCCESS { iterator } else { 0 }))
    }
}

impl Iterator for IoIterator {
    type Item = IoObject;

    fn next(&mut self) -> Option<IoObject> {
        let iterator = self.0.0;
        if iterator == 0 {
            return None;
        }
        // SAFETY: `iterator` is a valid iterator handle that this value owns.
        let object = unsafe { IOIteratorNext(iterator) };
        (object != 0).then_some(IoObject(object))
    }
}

/// Every registered service of the given class, for example the graphics accelerators.
pub fn services_of_class(class: &CStr) -> IoIterator {
    let mut iterator = 0u32;
    // SAFETY: `class` is NUL-terminated. `IOServiceGetMatchingServices` releases the matching
    // dictionary whether it succeeds or not, and `iterator` receives a handle that this code
    // then owns.
    let result = unsafe {
        let matching = IOServiceMatching(class.as_ptr());
        if matching.is_null() {
            return IoIterator::new(-1, 0);
        }
        IOServiceGetMatchingServices(MAIN_PORT_DEFAULT, matching, &mut iterator)
    };
    IoIterator::new(result, iterator)
}
