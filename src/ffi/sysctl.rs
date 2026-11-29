//! `sysctl`: facts about the machine that the kernel publishes by name, such as how much memory
//! is installed and what kinds of CPU core it has.

use std::ffi::CStr;
use std::ptr;

/// Reads a whole number. The kernel publishes some as 4 bytes and some as 8; both are read.
pub fn read_unsigned(name: &CStr) -> Option<u64> {
    let mut bytes = [0u8; 8];
    match read(name, &mut bytes)? {
        4 => {
            let (low, _) = bytes.split_at(4);
            Some(u64::from(u32::from_ne_bytes(low.try_into().ok()?)))
        }
        8 => Some(u64::from_ne_bytes(bytes)),
        _ => None,
    }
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
    fn reads_numbers_of_either_size_and_strings() {
        // `hw.memsize` is 8 bytes and `hw.logicalcpu` is 4.
        assert!(read_unsigned(c"hw.memsize").is_some_and(|bytes| bytes > 1 << 30));
        assert!(read_unsigned(c"hw.logicalcpu").is_some_and(|cores| (1..4096).contains(&cores)));
        assert!(read_string(c"kern.ostype").is_some_and(|name| name == "Darwin"));
    }

    #[test]
    fn a_missing_name_or_a_value_that_is_not_a_number_is_none() {
        assert_eq!(read_unsigned(c"hw.no_such_value"), None);
        // A long string does not fit a number's 8 bytes.
        assert_eq!(read_unsigned(c"kern.version"), None);
        assert_eq!(read_string(c"hw.no_such_value"), None);
    }
}
