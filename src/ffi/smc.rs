//! The System Management Controller: the chip that watches the Mac's sensors. This is where
//! the temperatures come from.
//!
//! The controller holds a few thousand values, each named by four characters. Apple documents
//! neither the names nor this way of asking for them; both are the ones Mac monitoring tools
//! have long used.

use std::ffi::{c_int, c_void};
use std::mem;

use super::iokit::services_of_class;
use super::mach::task_self;

const KERN_SUCCESS: c_int = 0;
/// The driver's one entry point for asking about values.
const HANDLE_KEY: u32 = 2;
const READ_VALUE: u8 = 5;
const READ_KEY_AT_INDEX: u8 = 8;
const READ_VALUE_INFO: u8 = 9;
/// The value that says how many values there are, as a big-endian 32-bit number.
const KEY_COUNT: Key = Key::from_name(*b"#KEY");
/// The type of a value that is a 32-bit floating-point number.
const FLOAT_TYPE: u32 = u32::from_be_bytes(*b"flt ");
const FLOAT_SIZE: u32 = 4;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceOpen(service: u32, owning_task: u32, kind: u32, connection: *mut u32) -> c_int;
    fn IOServiceClose(connection: u32) -> c_int;
    fn IOConnectCallStructMethod(
        connection: u32,
        selector: u32,
        input: *const c_void,
        input_size: usize,
        output: *mut c_void,
        output_size: *mut usize,
    ) -> c_int;
}

/// The name of one value in the controller: four characters, such as `#KEY`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key(u32);

impl Key {
    pub const fn from_name(name: [u8; 4]) -> Self {
        Key(u32::from_be_bytes(name))
    }

    pub const fn name(self) -> [u8; 4] {
        self.0.to_be_bytes()
    }
}

/// A request to the controller, or its reply. The layout is the driver's. The parts this code
/// never uses, and the gaps the driver's layout leaves between fields, are spelled out as
/// bytes, so the whole message is plain data with no hidden padding.
#[derive(Clone, Copy, Default)]
#[repr(C)]
struct Message {
    key: u32,
    _version: [u8; 8],
    _power_limits: [u8; 16],
    value_size: u32,
    value_type: u32,
    _value_attributes: [u8; 4],
    /// Zero in a reply means the controller did what was asked.
    result: u8,
    _status: u8,
    command: u8,
    _unused: u8,
    index: u32,
    bytes: [u8; 32],
}

const _: () = {
    assert!(mem::size_of::<Message>() == 80);
    assert!(mem::offset_of!(Message, value_size) == 28);
    assert!(mem::offset_of!(Message, result) == 40);
    assert!(mem::offset_of!(Message, index) == 44);
    assert!(mem::offset_of!(Message, bytes) == 48);
};

/// An open connection to the controller. Closed when dropped.
pub struct Smc(u32);

impl Smc {
    /// `None` on a Mac without the controller, or if it does not let this process in.
    pub fn open() -> Option<Self> {
        // The service is only needed to open the connection, and is released when this
        // function returns.
        let service = services_of_class(c"AppleSMC").next()?;
        let mut connection = 0u32;
        // SAFETY: `service` is a valid service handle, and `connection` receives a handle that
        // this code then owns.
        let result = unsafe { IOServiceOpen(service.as_raw(), task_self(), 0, &mut connection) };
        (result == KERN_SUCCESS && connection != 0).then_some(Smc(connection))
    }

    /// The name of every value the controller holds. Each one is a separate request.
    pub fn keys(&self) -> impl Iterator<Item = Key> + '_ {
        let count = self
            .read(KEY_COUNT, 4)
            .map_or(0, |[a, b, c, d, ..]| u32::from_be_bytes([a, b, c, d]));
        (0..count).filter_map(|index| self.key_at(index))
    }

    fn key_at(&self, index: u32) -> Option<Key> {
        let reply = self.call(Message {
            command: READ_KEY_AT_INDEX,
            index,
            ..Message::default()
        })?;
        Some(Key(reply.key))
    }

    /// Whether the value is a floating-point number, which is how Apple's own chips store
    /// their temperatures.
    pub fn holds_float(&self, key: Key) -> bool {
        self.call(Message {
            key: key.0,
            command: READ_VALUE_INFO,
            ..Message::default()
        })
        .is_some_and(|reply| reply.value_type == FLOAT_TYPE && reply.value_size == FLOAT_SIZE)
    }

    /// Reads a value that [`holds_float`](Self::holds_float).
    pub fn read_float(&self, key: Key) -> Option<f32> {
        let [a, b, c, d, ..] = self.read(key, FLOAT_SIZE)?;
        Some(f32::from_le_bytes([a, b, c, d]))
    }

    /// The first `size` bytes are the value; the rest are zero.
    fn read(&self, key: Key, size: u32) -> Option<[u8; 32]> {
        let reply = self.call(Message {
            key: key.0,
            value_size: size,
            command: READ_VALUE,
            ..Message::default()
        })?;
        Some(reply.bytes)
    }

    /// Sends one request. `None` if it could not be sent or the controller refused it.
    fn call(&self, request: Message) -> Option<Message> {
        let mut reply = Message::default();
        let mut reply_size = mem::size_of::<Message>();
        // SAFETY: `self.0` is an open connection. `request` and `reply` are each one message
        // long: the driver reads that much of the first and writes at most that much to the
        // second, storing how much in `reply_size`.
        let result = unsafe {
            IOConnectCallStructMethod(
                self.0,
                HANDLE_KEY,
                (&raw const request).cast(),
                mem::size_of::<Message>(),
                (&raw mut reply).cast(),
                &mut reply_size,
            )
        };
        (result == KERN_SUCCESS && reply.result == 0).then_some(reply)
    }
}

impl Drop for Smc {
    fn drop(&mut self) {
        // SAFETY: `self.0` is an open connection that this value owns, closed exactly once.
        // Closing it also releases the handle.
        unsafe { IOServiceClose(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_its_four_characters() {
        assert_eq!(Key::from_name(*b"#KEY").name(), *b"#KEY");
        assert_ne!(Key::from_name(*b"Tp01"), Key::from_name(*b"Tp10"));
    }

    // A Mac may have no controller this process can open; then there is nothing to check.
    #[test]
    fn the_controller_lists_its_keys_and_knows_their_types() {
        let Some(smc) = Smc::open() else {
            return;
        };
        let keys: Vec<Key> = smc.keys().collect();

        assert!(keys.len() > 10, "{} keys", keys.len());
        // The count is a whole number, not a floating-point one.
        assert!(!smc.holds_float(KEY_COUNT));
        // Not every value may be read, but of those that say they are floats, some can be.
        let floats: Vec<Key> = keys
            .iter()
            .copied()
            .filter(|&key| smc.holds_float(key))
            .take(50)
            .collect();
        assert!(
            floats.is_empty() || floats.iter().any(|&key| smc.read_float(key).is_some()),
            "none of {} floats could be read",
            floats.len()
        );
    }

    #[test]
    fn a_key_that_does_not_exist_reads_as_nothing() {
        let Some(smc) = Smc::open() else {
            return;
        };
        let missing = Key::from_name(*b"\0\0\0\0");
        assert!(!smc.holds_float(missing));
        assert_eq!(smc.read_float(missing), None);
    }
}
