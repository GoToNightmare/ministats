//! The Mach kernel's host statistics: CPU ticks and memory pages.

use std::ffi::c_int;
use std::{mem, ptr, slice};

const KERN_SUCCESS: c_int = 0;
const HOST_CPU_LOAD_INFO: c_int = 3;
const HOST_VM_INFO64: c_int = 4;
const PROCESSOR_CPU_LOAD_INFO: c_int = 2;

unsafe extern "C" {
    fn mach_host_self() -> u32;
    fn host_page_size(host: u32, page_size: *mut usize) -> c_int;
    fn host_statistics(host: u32, flavor: c_int, info: *mut i32, count: *mut u32) -> c_int;
    fn host_statistics64(host: u32, flavor: c_int, info: *mut i32, count: *mut u32) -> c_int;
    fn host_processor_info(
        host: u32,
        flavor: c_int,
        processor_count: *mut u32,
        info: *mut *mut i32,
        info_count: *mut u32,
    ) -> c_int;
    static mach_task_self_: u32;
    fn vm_deallocate(task: u32, address: usize, size: usize) -> c_int;
}

/// This process's own task port, which is how a process names itself to the kernel.
pub(super) fn task_self() -> u32 {
    // SAFETY: the system sets this once, before any of this program's code runs, and it never
    // changes afterwards.
    unsafe { mach_task_self_ }
}

/// Ticks spent in each CPU state, summed over all cores, since boot. The counters are 32-bit
/// and wrap around.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct CpuTicks {
    pub user: u32,
    pub system: u32,
    pub idle: u32,
    pub nice: u32,
}

/// How many memory pages are in each state right now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoryPages {
    /// Pages nothing is using. The kernel counts speculative pages as free as well; they are
    /// left out here, as `vm_stat` leaves them out, because they have a field of their own.
    pub free: u64,
    pub active: u64,
    pub inactive: u64,
    pub speculative: u64,
    pub wired: u64,
    pub compressor: u64,
    pub purgeable: u64,
    pub file_backed: u64,
}

/// The start of the kernel's `vm_statistics64`, up to its "rev1" fields. The kernel fills only
/// as many fields as the count passed to it, so the longer struct of newer systems is fine.
#[repr(C)]
#[derive(Default)]
struct RawVmStatistics {
    free: u32,
    active: u32,
    inactive: u32,
    wired: u32,
    paging_counters: [u64; 9],
    purgeable: u32,
    speculative: u32,
    compression_counters: [u64; 4],
    compressor: u32,
    throttled: u32,
    external: u32,
    internal: u32,
    uncompressed_in_compressor: u64,
}

const _: () = assert!(mem::size_of::<RawVmStatistics>() == 152);
const _: () = assert!(mem::size_of::<CpuTicks>() == 16);

/// The port for asking the kernel about this Mac. Get it once and keep it.
#[derive(Clone, Copy)]
pub struct Host(u32);

impl Host {
    pub fn current() -> Self {
        // SAFETY: takes no arguments and returns a port that stays valid for the process.
        Host(unsafe { mach_host_self() })
    }

    /// The size of one memory page in bytes.
    pub fn page_size(self) -> Option<u64> {
        let mut page_size = 0usize;
        // SAFETY: `self.0` is the host port and `page_size` is a valid place for the result.
        let result = unsafe { host_page_size(self.0, &mut page_size) };
        (result == KERN_SUCCESS && page_size > 0).then_some(page_size as u64)
    }

    pub fn cpu_ticks(self) -> Option<CpuTicks> {
        let mut ticks = CpuTicks::default();
        let mut count = (mem::size_of::<CpuTicks>() / mem::size_of::<i32>()) as u32;
        // SAFETY: `ticks` is `count` 32-bit integers long, which is the size this flavor
        // writes.
        let result = unsafe {
            host_statistics(
                self.0,
                HOST_CPU_LOAD_INFO,
                (&raw mut ticks).cast(),
                &mut count,
            )
        };
        (result == KERN_SUCCESS).then_some(ticks)
    }

    /// The same ticks for each core separately, in the system's core order.
    pub fn core_ticks(self) -> Option<Vec<CpuTicks>> {
        let mut core_count = 0u32;
        let mut info: *mut i32 = ptr::null_mut();
        let mut info_count = 0u32;
        // SAFETY: the three pointers are valid places for the results.
        let result = unsafe {
            host_processor_info(
                self.0,
                PROCESSOR_CPU_LOAD_INFO,
                &mut core_count,
                &mut info,
                &mut info_count,
            )
        };
        if result != KERN_SUCCESS || info.is_null() {
            return None;
        }

        // SAFETY: on success the kernel has allocated `info_count` integers at `info` in this
        // process, four per core, and they stay valid until deallocated below.
        let values = unsafe { slice::from_raw_parts(info.cast::<u32>(), info_count as usize) };
        let (per_core, _) = values.as_chunks::<4>();
        let ticks = per_core
            .iter()
            .take(core_count as usize)
            .map(|&[user, system, idle, nice]| CpuTicks {
                user,
                system,
                idle,
                nice,
            })
            .collect();

        // SAFETY: gives back exactly the memory the kernel allocated for this call, which is
        // not used again.
        unsafe {
            vm_deallocate(
                task_self(),
                info as usize,
                info_count as usize * mem::size_of::<i32>(),
            )
        };
        Some(ticks)
    }

    pub fn memory_pages(self) -> Option<MemoryPages> {
        let mut raw = RawVmStatistics::default();
        let mut count = (mem::size_of::<RawVmStatistics>() / mem::size_of::<i32>()) as u32;
        // SAFETY: `raw` is `count` 32-bit integers long, and the kernel writes at most
        // `count` of them.
        let result =
            unsafe { host_statistics64(self.0, HOST_VM_INFO64, (&raw mut raw).cast(), &mut count) };
        (result == KERN_SUCCESS).then_some(MemoryPages {
            free: u64::from(raw.free.saturating_sub(raw.speculative)),
            active: u64::from(raw.active),
            inactive: u64::from(raw.inactive),
            speculative: u64::from(raw.speculative),
            wired: u64::from(raw.wired),
            compressor: u64::from(raw.compressor),
            purgeable: u64::from(raw.purgeable),
            file_backed: u64::from(raw.external),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// This process's memory footprint in bytes.
    fn footprint() -> u64 {
        // SAFETY: `rusage_info_v2` is plain data, for which all zeroes is a valid value.
        let mut usage: libc::rusage_info_v2 = unsafe { mem::zeroed() };
        // SAFETY: `usage` is the struct that the V2 flavor fills in, for this very process.
        let result = unsafe {
            libc::proc_pid_rusage(
                libc::getpid(),
                libc::RUSAGE_INFO_V2,
                (&raw mut usage).cast(),
            )
        };
        assert_eq!(result, 0);
        usage.ri_phys_footprint
    }

    #[test]
    fn readings_are_available() {
        let host = Host::current();
        assert!(host.page_size().is_some());
        assert!(host.cpu_ticks().is_some());
        assert!(host.memory_pages().is_some());
        assert!(host.core_ticks().is_some_and(|cores| !cores.is_empty()));
    }

    #[test]
    fn core_ticks_give_back_the_memory_the_kernel_allocates() {
        const CALLS: u64 = 20_000;
        const ALLOWED_GROWTH: u64 = 16 << 20;
        let host = Host::current();
        let page_size = host.page_size().unwrap();
        // Each call gets at least a page from the kernel, so leaking them would be obvious.
        assert!(CALLS * page_size > 4 * ALLOWED_GROWTH);

        let before = footprint();
        for _ in 0..CALLS {
            assert!(host.core_ticks().is_some());
        }
        let growth = footprint().saturating_sub(before);

        assert!(growth < ALLOWED_GROWTH, "footprint grew by {growth} bytes");
    }
}
