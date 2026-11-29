//! Disk: how full the startup disk is, and which processes are reading and writing.

use std::collections::HashMap;
use std::mem;
use std::time::{Duration, Instant};

use super::processes::ProcessTable;
use super::rates::{ProcessRates, Totals};
use super::{DetailSource, ProcessUsage, Usage};
use crate::ffi::core_foundation::finder_free_space;

/// Disk space changes slowly and is the costliest reading, so it is refreshed this often.
const REFRESH_EVERY: Duration = Duration::from_secs(60);
/// Processes moving fewer bytes per second than this are left out of the list.
const MIN_LISTED_BYTES_PER_SECOND: f64 = 500.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiskSpace {
    pub free: u64,
    pub total: u64,
}

impl DiskSpace {
    pub fn used_percent(self) -> f32 {
        if self.total == 0 {
            return 0.0;
        }
        (self.total.saturating_sub(self.free) as f64 * 100.0 / self.total as f64) as f32
    }
}

/// Reads the space on the startup disk, keeping the answer for a while.
pub struct DiskMeter {
    latest: Option<(DiskSpace, Instant)>,
}

impl DiskMeter {
    pub fn new() -> Self {
        DiskMeter { latest: None }
    }

    pub fn read(&mut self) -> Option<DiskSpace> {
        let now = Instant::now();
        if let Some((space, read_at)) = self.latest
            && now.duration_since(read_at) < REFRESH_EVERY
        {
            return Some(space);
        }
        let space = read_startup_disk()?;
        self.latest = Some((space, now));
        Some(space)
    }
}

/// "Free" is the figure Finder shows, which also counts space macOS frees on demand (Stats adds
/// a similar estimate); plain free space is the fallback.
fn read_startup_disk() -> Option<DiskSpace> {
    // SAFETY: `statfs` is plain data, for which all zeroes is a valid value.
    let mut stats: libc::statfs = unsafe { mem::zeroed() };
    // SAFETY: the path is NUL-terminated and `stats` is a valid place for the result.
    if unsafe { libc::statfs(c"/".as_ptr(), &mut stats) } != 0 {
        return None;
    }
    let block_size = u64::from(stats.f_bsize);
    let total = stats.f_blocks * block_size;
    if total == 0 {
        return None;
    }
    let free = finder_free_space(c"/")
        .filter(|&free| free > 0 && free <= total)
        .unwrap_or(stats.f_bavail * block_size);
    Some(DiskSpace { free, total })
}

/// The processes reading and writing the most, in bytes per second. macOS only lets an app ask
/// this about the user's own processes, so system processes are missing.
#[derive(Default)]
pub struct TopProcesses {
    rates: ProcessRates,
}

impl DetailSource for TopProcesses {
    fn top_processes(&mut self, limit: usize) -> Option<Vec<ProcessUsage>> {
        let table = ProcessTable::read();
        let totals = table
            .by_cpu()
            .iter()
            .filter_map(|process| Some((process.pid, read_disk_bytes(process.pid)?)))
            .collect::<HashMap<_, _>>();
        let busiest = self
            .rates
            .advance(totals, MIN_LISTED_BYTES_PER_SECOND, limit)?;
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

/// Bytes read from and written to disk so far by one process; `None` if macOS will not say.
fn read_disk_bytes(pid: i32) -> Option<Totals> {
    // SAFETY: `rusage_info_v2` is plain data, for which all zeroes is a valid value.
    let mut usage: libc::rusage_info_v2 = unsafe { mem::zeroed() };
    // SAFETY: `usage` is the struct that the V2 flavor fills in.
    let result =
        unsafe { libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V2, (&raw mut usage).cast()) };
    (result == 0).then_some(Totals {
        inbound: usage.ri_diskio_bytesread,
        outbound: usage.ri_diskio_byteswritten,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn used_percent_counts_what_is_not_free() {
        let space = DiskSpace {
            free: 250,
            total: 1000,
        };
        assert_eq!(space.used_percent(), 75.0);
    }

    #[test]
    fn used_percent_handles_odd_values() {
        let empty = DiskSpace { free: 0, total: 0 };
        assert_eq!(empty.used_percent(), 0.0);
        let more_free_than_total = DiskSpace { free: 9, total: 4 };
        assert_eq!(more_free_than_total.used_percent(), 0.0);
    }

    #[test]
    fn reads_this_process() {
        assert!(read_disk_bytes(std::process::id() as i32).is_some());
    }
}
