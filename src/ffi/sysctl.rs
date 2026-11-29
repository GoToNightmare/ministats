//! `sysctl`: facts about the machine that the kernel publishes by name, such as how much memory
//! is installed and what kinds of CPU core it has.

use std::ffi::CStr;
use std::ptr;

pub fn read_u32(name: &CStr) -> Option<u32> {
    let mut bytes = [0u8; 4];
    (read(name, &mut bytes)? == bytes.len()).then(|| u32::from_ne_bytes(bytes))
}

pub fn read_u64(name: &CStr) -> Option<u64> {
    let mut bytes = [0u8; 8];
    (read(name, &mut bytes)? == bytes.len()).then(|| u64::from_ne_bytes(bytes))
}

pub fn read_string(name: &CStr) -> Option<String> {
    let mut bytes = [0u8; 128];
    let length = read(name, &mut bytes)?;
    let text = CStr::from_bytes_until_nul(bytes.get(..length)?).ok()?;
    Some(text.to_string_lossy().into_owned())
}

/// Copies the value into `buffer` and returns how many bytes it took. `None` if there is no
/// such name or the value does not fit.
fn read(name: &CStr, buffer: &mut [u8]) -> Option<usize> {
    let mut length = buffer.len();
    // SAFETY: `name` is NUL-terminated, and `buffer` is `length` bytes long; the kernel writes
    // at most `length` bytes and stores how many in `length`.
    let result = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            buffer.as_mut_ptr().cast(),
            &mut length,
            ptr::null_mut(),
            0,
        )
    };
    (result == 0).then_some(length)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_numbers_and_strings() {
        assert!(read_u64(c"hw.memsize").is_some_and(|bytes| bytes > 0));
        assert!(read_u32(c"hw.logicalcpu").is_some_and(|cores| cores > 0));
        assert!(read_string(c"kern.ostype").is_some_and(|name| name == "Darwin"));
    }

    #[test]
    fn a_missing_name_or_wrong_size_is_none() {
        assert_eq!(read_u32(c"hw.no_such_value"), None);
        // An 8-byte value does not fit a 4-byte read.
        assert_eq!(read_u32(c"hw.memsize"), None);
    }
}
