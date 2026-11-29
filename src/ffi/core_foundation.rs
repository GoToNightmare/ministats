//! CoreFoundation objects: strings, numbers, dictionaries and arrays read from the system.

use std::ffi::{CStr, c_char, c_void};
use std::marker::PhantomData;
use std::ptr;

pub(super) type CfRef = *const c_void;

const STRING_ENCODING_UTF8: u32 = 0x0800_0100;
const NUMBER_SINT64_TYPE: isize = 4;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFURLVolumeAvailableCapacityForImportantUsageKey: CfRef;
    fn CFRelease(object: CfRef);
    fn CFGetTypeID(object: CfRef) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFDictionaryGetTypeID() -> usize;
    fn CFArrayGetTypeID() -> usize;
    fn CFStringCreateWithCString(allocator: CfRef, string: *const c_char, encoding: u32) -> CfRef;
    fn CFStringGetCString(
        string: CfRef,
        buffer: *mut c_char,
        buffer_size: isize,
        encoding: u32,
    ) -> u8;
    fn CFNumberGetValue(number: CfRef, number_type: isize, value: *mut c_void) -> u8;
    fn CFDictionaryGetValue(dictionary: CfRef, key: CfRef) -> CfRef;
    fn CFArrayGetCount(array: CfRef) -> isize;
    fn CFArrayGetValueAtIndex(array: CfRef, index: isize) -> CfRef;
    fn CFURLCreateFromFileSystemRepresentation(
        allocator: CfRef,
        path: *const u8,
        length: isize,
        is_directory: u8,
    ) -> CfRef;
    fn CFURLCopyResourcePropertyForKey(
        url: CfRef,
        key: CfRef,
        value: *mut c_void,
        error: *mut CfRef,
    ) -> u8;
}

/// A CoreFoundation object this code owns. Released when dropped.
pub struct CfOwned(CfRef);

impl CfOwned {
    /// Takes over a reference returned by a Create or Copy function. `None` if it is null.
    ///
    /// # Safety
    ///
    /// `reference` must be null, or a valid CoreFoundation object that the caller owns.
    pub(super) unsafe fn adopt(reference: CfRef) -> Option<Self> {
        (!reference.is_null()).then_some(CfOwned(reference))
    }

    pub(super) fn as_raw(&self) -> CfRef {
        self.0
    }

    /// A CoreFoundation string, for use as a dictionary or property key.
    pub fn string(text: &CStr) -> Option<Self> {
        // SAFETY: `text` is a valid NUL-terminated string, and the result is a new object
        // that this code owns.
        unsafe {
            Self::adopt(CFStringCreateWithCString(
                ptr::null(),
                text.as_ptr(),
                STRING_ENCODING_UTF8,
            ))
        }
    }

    pub fn value(&self) -> CfValue<'_> {
        CfValue(self.0, PhantomData)
    }
}

impl Drop for CfOwned {
    fn drop(&mut self) {
        // SAFETY: `self.0` is a valid object that this value owns, released exactly once.
        unsafe { CFRelease(self.0) };
    }
}

/// A CoreFoundation object borrowed from a [`CfOwned`], or from a dictionary or array inside
/// one. Every accessor checks the object's type first and returns `None` for anything else.
#[derive(Clone, Copy)]
pub struct CfValue<'a>(CfRef, PhantomData<&'a CfOwned>);

impl<'a> CfValue<'a> {
    fn has_type(self, type_id: usize) -> bool {
        // SAFETY: `self.0` is a valid, non-null object for as long as `'a` lasts.
        unsafe { CFGetTypeID(self.0) == type_id }
    }

    pub fn as_i64(self) -> Option<i64> {
        // SAFETY: asking for a type identifier has no preconditions.
        if !self.has_type(unsafe { CFNumberGetTypeID() }) {
            return None;
        }
        let mut number = 0i64;
        // SAFETY: `self.0` was just checked to be a number, and `number` has the size of the
        // requested type. The result only says whether the conversion was exact; a rounded
        // value is fine here.
        unsafe { CFNumberGetValue(self.0, NUMBER_SINT64_TYPE, (&raw mut number).cast()) };
        Some(number)
    }

    pub fn as_string(self) -> Option<String> {
        // SAFETY: asking for a type identifier has no preconditions.
        if !self.has_type(unsafe { CFStringGetTypeID() }) {
            return None;
        }
        let mut buffer = [0 as c_char; 256];
        // SAFETY: `self.0` was just checked to be a string, and the size passed is the size
        // of `buffer`.
        let copied = unsafe {
            CFStringGetCString(
                self.0,
                buffer.as_mut_ptr(),
                buffer.len() as isize,
                STRING_ENCODING_UTF8,
            )
        };
        if copied == 0 {
            return None;
        }
        // SAFETY: on success the buffer holds a NUL-terminated string.
        let text = unsafe { CStr::from_ptr(buffer.as_ptr()) };
        Some(text.to_string_lossy().into_owned())
    }

    /// The value stored under `key`, if this is a dictionary that has one.
    pub fn dictionary_get(self, key: &CfOwned) -> Option<CfValue<'a>> {
        // SAFETY: asking for a type identifier has no preconditions.
        if !self.has_type(unsafe { CFDictionaryGetTypeID() }) {
            return None;
        }
        // SAFETY: `self.0` was just checked to be a dictionary and `key` is a valid object.
        // The value is borrowed from the dictionary, which outlives `'a`.
        let value = unsafe { CFDictionaryGetValue(self.0, key.0) };
        (!value.is_null()).then_some(CfValue(value, PhantomData))
    }

    /// The elements of an array; empty if this is not an array.
    pub fn array_items(self) -> impl Iterator<Item = CfValue<'a>> {
        // SAFETY: asking for a type identifier has no preconditions.
        let is_array = self.has_type(unsafe { CFArrayGetTypeID() });
        let count = if is_array {
            // SAFETY: `self.0` was just checked to be an array.
            unsafe { CFArrayGetCount(self.0) }
        } else {
            0
        };
        (0..count).filter_map(move |index| {
            // SAFETY: `self.0` is an array and `index` is below its count. The element is
            // borrowed from the array, which outlives `'a`.
            let item = unsafe { CFArrayGetValueAtIndex(self.0, index) };
            (!item.is_null()).then_some(CfValue(item, PhantomData))
        })
    }
}

/// Free space on the volume holding `path`, as Finder shows it: this also counts space that
/// macOS frees on demand.
pub fn finder_free_space(path: &CStr) -> Option<u64> {
    let bytes = path.to_bytes();
    // SAFETY: the pointer and length describe `bytes`, and the result is a new object that
    // this code owns.
    let url = unsafe {
        CfOwned::adopt(CFURLCreateFromFileSystemRepresentation(
            ptr::null(),
            bytes.as_ptr(),
            bytes.len() as isize,
            1,
        ))
    }?;

    let mut value: CfRef = ptr::null();
    // SAFETY: `url` is a valid URL, the key is a constant exported by CoreFoundation, and
    // `value` is where the copied property is written: an object this code then owns.
    let (copied, value) = unsafe {
        let copied = CFURLCopyResourcePropertyForKey(
            url.0,
            kCFURLVolumeAvailableCapacityForImportantUsageKey,
            (&raw mut value).cast(),
            ptr::null_mut(),
        );
        (copied, CfOwned::adopt(value))
    };
    if copied == 0 {
        return None;
    }
    value?
        .value()
        .as_i64()
        .and_then(|free| u64::try_from(free).ok())
}
