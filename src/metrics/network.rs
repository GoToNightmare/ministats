//! Network: how much is moving over Wi-Fi and Ethernet, and which processes are moving it.
//!
//! Only the `en*` interfaces are counted. Loopback, VPN tunnels and AirDrop links are left out,
//! so traffic is not counted twice.

use std::collections::HashMap;
use std::ffi::c_int;
use std::{mem, ptr};

use super::processes::{ProcessTable, run_tool};
use super::rates::{Baseline, ProcessRates, Totals};
use super::{DetailSource, ProcessUsage, Throughput, Usage};

/// Processes moving fewer bytes per second than this are left out of the list.
const MIN_LISTED_BYTES_PER_SECOND: f64 = 500.0;
/// Spare room in the interface list buffer, in case an interface appears between sizing the
/// list and reading it.
const INTERFACE_LIST_HEADROOM: usize = 2048;

/// Measures traffic as the change in the interfaces' byte counters since the previous reading.
pub struct NetworkMeter {
    baseline: Baseline<Totals>,
    /// The most recent rate, kept for when a reading comes too soon after the last to measure.
    latest: Option<Throughput>,
    /// Reused between readings; it only grows when the interface list no longer fits.
    interface_list: Vec<u8>,
}

impl NetworkMeter {
    pub fn new() -> Self {
        let mut interface_list = Vec::new();
        let baseline = Baseline::new(read_interface_totals(&mut interface_list));
        NetworkMeter {
            baseline,
            latest: None,
            interface_list,
        }
    }

    /// Bytes per second received and sent since the previous reading.
    pub fn read(&mut self) -> Option<Throughput> {
        let interface_list = &mut self.interface_list;
        if let Some(change) = self
            .baseline
            .advance(|| read_interface_totals(interface_list))
        {
            // A total that went down means an interface went away or reset: count that as
            // nothing.
            let received = change.after.inbound.saturating_sub(change.before.inbound);
            let sent = change.after.outbound.saturating_sub(change.before.outbound);
            self.latest = Some(Throughput {
                inbound: received as f64 / change.seconds,
                outbound: sent as f64 / change.seconds,
            });
        }
        self.latest
    }

    /// Starts measuring from now.
    pub fn restart(&mut self) {
        self.baseline = Baseline::new(read_interface_totals(&mut self.interface_list));
    }
}

/// Bytes received and sent since boot, summed over the Ethernet and Wi-Fi interfaces.
fn read_interface_totals(buffer: &mut Vec<u8>) -> Option<Totals> {
    let length = read_interface_list(buffer)?;
    Some(sum_interface_bytes(buffer.get(..length)?))
}

/// Fills `buffer` with the kernel's interface list and returns the list's length.
fn read_interface_list(buffer: &mut Vec<u8>) -> Option<usize> {
    if !buffer.is_empty()
        && let Some(length) = query_interface_list(Some(buffer))
    {
        return Some(length);
    }
    // First reading, or the list outgrew the buffer: ask for its size and try once more.
    let needed = query_interface_list(None)?;
    buffer.resize(needed + INTERFACE_LIST_HEADROOM, 0);
    query_interface_list(Some(buffer))
}

/// Asks the kernel for its interface list. With a buffer, fills it and returns how many bytes
/// were written; without one, returns how many bytes the list needs.
fn query_interface_list(buffer: Option<&mut [u8]>) -> Option<usize> {
    let mut name = [libc::CTL_NET, libc::PF_ROUTE, 0, 0, libc::NET_RT_IFLIST2, 0];
    let (pointer, mut length) = match buffer {
        Some(buffer) => (buffer.as_mut_ptr().cast(), buffer.len()),
        None => (ptr::null_mut(), 0),
    };
    // SAFETY: `name` holds the number of integers passed with it. `pointer` is either null,
    // in which case the kernel only stores the needed size in `length`, or the start of a
    // buffer `length` bytes long, of which the kernel writes at most `length`.
    let result = unsafe {
        libc::sysctl(
            name.as_mut_ptr(),
            name.len() as u32,
            pointer,
            &mut length,
            ptr::null_mut(),
            0,
        )
    };
    (result == 0).then_some(length)
}

/// Adds up the byte counters of the `en*` interfaces in a `NET_RT_IFLIST2` list. The list is a
/// run of messages, each starting with its length (u16), a version (u8) and its type (u8).
fn sum_interface_bytes(list: &[u8]) -> Totals {
    let info_size = mem::size_of::<libc::if_msghdr2>();
    let mut totals = Totals::default();
    let mut rest = list;
    while let [length_low, length_high, _version, message_type, ..] = *rest {
        let message_length = usize::from(u16::from_ne_bytes([length_low, length_high]));
        let Some((message, after)) = rest.split_at_checked(message_length) else {
            break;
        };
        if message_length == 0 {
            break;
        }
        rest = after;

        if c_int::from(message_type) != libc::RTM_IFINFO2 {
            continue;
        }
        // The interface's counters come first, then its link address, which holds its name.
        let Some((info, link_address)) = message.split_at_checked(info_size) else {
            continue;
        };
        if is_ethernet_or_wifi(link_address) {
            // SAFETY: `info` is exactly the size of `if_msghdr2`, which is plain data, and
            // `read_unaligned` does not need it to be aligned.
            let info: libc::if_msghdr2 = unsafe { ptr::read_unaligned(info.as_ptr().cast()) };
            totals.inbound += info.ifm_data.ifi_ibytes;
            totals.outbound += info.ifm_data.ifi_obytes;
        }
    }
    totals
}

/// Whether a `sockaddr_dl` names an `en*` interface. It has 8 bytes of header, with the
/// address family in the second and the name's length in the sixth, followed by the name.
fn is_ethernet_or_wifi(link_address: &[u8]) -> bool {
    let [
        _length,
        family,
        _index_low,
        _index_high,
        _kind,
        name_length,
        _,
        _,
        name @ ..,
    ] = link_address
    else {
        return false;
    };
    let name = name.get(..usize::from(*name_length)).unwrap_or(&[]);
    c_int::from(*family) == libc::AF_LINK && name.starts_with(b"en")
}

/// The processes moving the most over Wi-Fi and Ethernet, in bytes per second, from `nettop`.
#[derive(Default)]
pub struct TopProcesses {
    rates: ProcessRates,
}

impl DetailSource for TopProcesses {
    fn top_processes(&mut self, limit: usize) -> Option<Vec<ProcessUsage>> {
        let output = run_tool(
            "/usr/bin/nettop",
            &[
                "-P",
                "-L",
                "1",
                "-x",
                "-n",
                "-t",
                "wifi",
                "-t",
                "wired",
                "-J",
                "bytes_in,bytes_out",
            ],
        );
        let mut totals: HashMap<i32, Totals> = HashMap::new();
        for (pid, bytes) in output.lines().filter_map(parse_nettop_line) {
            let process = totals.entry(pid).or_default();
            process.inbound += bytes.inbound;
            process.outbound += bytes.outbound;
        }

        let busiest = self
            .rates
            .advance(totals, MIN_LISTED_BYTES_PER_SECOND, limit)?;
        let table = ProcessTable::read();
        let usage = busiest
            .into_iter()
            .map(|(pid, rate)| ProcessUsage {
                name: table.name_of(pid),
                usage: Usage::Throughput(rate),
            })
            .collect();
        Some(usage)
    }

    fn needs_two_samples(&self) -> bool {
        true
    }
}

/// One line of `nettop -J bytes_in,bytes_out`: `name.pid,bytes_in,bytes_out,`. The heading line
/// has no pid, so it is rejected.
fn parse_nettop_line(line: &str) -> Option<(i32, Totals)> {
    let mut fields = line.split(',');
    let (_name, pid) = fields.next()?.rsplit_once('.')?;
    let bytes = Totals {
        inbound: fields.next()?.parse().ok()?,
        outbound: fields.next()?.parse().ok()?,
    };
    Some((pid.parse().ok()?, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link_address(name: &[u8]) -> Vec<u8> {
        let mut address = vec![20, libc::AF_LINK as u8, 4, 0, 6, name.len() as u8, 6, 0];
        address.extend_from_slice(name);
        address.extend_from_slice(&[0xaa; 6]);
        address
    }

    /// A message of the given type: the interface info with its byte counters set, followed
    /// by the link address.
    fn message(message_type: c_int, name: &[u8], received: u64, sent: u64) -> Vec<u8> {
        // SAFETY: `if_msghdr2` is plain data, for which all zeroes is a valid value.
        let mut info: libc::if_msghdr2 = unsafe { mem::zeroed() };
        let address = link_address(name);
        info.ifm_msglen = (mem::size_of::<libc::if_msghdr2>() + address.len()) as u16;
        info.ifm_type = message_type as u8;
        info.ifm_data.ifi_ibytes = received;
        info.ifm_data.ifi_obytes = sent;
        // SAFETY: any plain-data struct can be viewed as its bytes.
        let info_bytes = unsafe {
            std::slice::from_raw_parts((&raw const info).cast::<u8>(), mem::size_of_val(&info))
        };
        [info_bytes, &address].concat()
    }

    #[test]
    fn recognises_ethernet_and_wifi_interfaces() {
        assert!(is_ethernet_or_wifi(&link_address(b"en0")));
        assert!(is_ethernet_or_wifi(&link_address(b"en12")));
        assert!(!is_ethernet_or_wifi(&link_address(b"lo0")));
        assert!(!is_ethernet_or_wifi(&link_address(b"utun3")));
        assert!(!is_ethernet_or_wifi(&link_address(b"")));
        assert!(!is_ethernet_or_wifi(&[]));
    }

    #[test]
    fn sums_only_the_en_interfaces() {
        let list = [
            message(libc::RTM_IFINFO2, b"lo0", 1_000, 1_000),
            message(libc::RTM_IFINFO2, b"en0", 6_000_000_000, 800),
            message(libc::RTM_NEWMADDR2, b"en0", 77, 77),
            message(libc::RTM_IFINFO2, b"en5", 10, 20),
            message(libc::RTM_IFINFO2, b"utun0", 5, 5),
        ]
        .concat();

        let totals = sum_interface_bytes(&list);

        assert_eq!(
            totals,
            Totals {
                inbound: 6_000_000_010,
                outbound: 820
            }
        );
    }

    #[test]
    fn stops_at_a_truncated_or_empty_message() {
        let mut list = message(libc::RTM_IFINFO2, b"en0", 5, 6);
        list.extend_from_slice(&[200, 0, 5, libc::RTM_IFINFO2 as u8, 1, 2, 3]);
        assert_eq!(
            sum_interface_bytes(&list),
            Totals {
                inbound: 5,
                outbound: 6
            }
        );
        assert_eq!(sum_interface_bytes(&[0, 0, 5, 18]), Totals::default());
        assert_eq!(sum_interface_bytes(&[]), Totals::default());
    }

    #[test]
    fn parses_nettop_lines() {
        let parsed = parse_nettop_line("mDNSResponder.505,11540262,9029057,");
        assert_eq!(
            parsed,
            Some((
                505,
                Totals {
                    inbound: 11540262,
                    outbound: 9029057
                }
            ))
        );
        let dotted = parse_nettop_line("com.apple.WebKit.9001,1,2,").map(|(pid, _)| pid);
        assert_eq!(dotted, Some(9001));
    }

    #[test]
    fn rejects_the_nettop_heading() {
        assert_eq!(parse_nettop_line(",bytes_in,bytes_out,"), None);
        assert_eq!(parse_nettop_line(""), None);
    }
}
