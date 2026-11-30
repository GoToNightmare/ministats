//! Memory: how much is in use, what that is made of, and which processes hold the most.

use super::processes::{ProcessTable, run_tool};
use super::{DetailSource, Details, OtherProcesses, ProcessList, ProcessUsage, Summary, Usage};
use crate::ffi::mach::{Host, MemoryPages};
use crate::ffi::sysctl;

const DEFAULT_PAGE_SIZE: u64 = 16384;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemoryUse {
    pub used: u64,
    pub total: u64,
}

impl MemoryUse {
    pub fn used_percent(self) -> f32 {
        if self.total == 0 {
            return 0.0;
        }
        (self.used as f64 * 100.0 / self.total as f64) as f32
    }
}

/// Reads how much memory is in use, by the same definition as Stats and Activity Monitor: app
/// memory, wired and compressed.
pub struct MemoryMeter {
    host: Host,
    page_size: u64,
    total: u64,
}

impl MemoryMeter {
    pub fn new() -> Self {
        let host = Host::current();
        MemoryMeter {
            host,
            page_size: host.page_size().unwrap_or(DEFAULT_PAGE_SIZE),
            total: sysctl::read_unsigned(c"hw.memsize").unwrap_or(0),
        }
    }

    pub fn read(&self) -> Option<MemoryUse> {
        if self.total == 0 {
            return None;
        }
        Some(MemoryUse {
            used: used_bytes(self.host.memory_pages()?, self.page_size, self.total),
            total: self.total,
        })
    }
}

/// The memory in use in bytes, which cannot be more than is installed.
fn used_bytes(pages: MemoryPages, page_size: u64, total: u64) -> u64 {
    (used_pages(pages) * page_size).min(total)
}

fn used_pages(pages: MemoryPages) -> u64 {
    let held = pages.active + pages.inactive + pages.speculative + pages.wired + pages.compressor;
    // Purgeable and file-backed pages can be dropped at once, so they do not count as used.
    held.saturating_sub(pages.purgeable + pages.file_backed)
}

/// What the memory in use is made of, and how much is left, in bytes. The parts in use are
/// measured a moment apart and overlap a little, so they only roughly add up to the amount in
/// use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemoryBreakdown {
    /// The memory of every process added together.
    pub in_processes: u64,
    /// Memory the system itself holds and cannot move: the kernel, drivers and graphics.
    pub system: u64,
    /// Memory that apps have freed and macOS has not taken back yet. It is counted as in use,
    /// but belongs to no process any more.
    pub reusable: u64,
    /// The space taken by memory that macOS has compressed.
    pub compressed: u64,
    /// Installed memory that is not in use. This includes files macOS keeps cached, which it
    /// gives up as soon as the memory is needed.
    pub free: u64,
}

/// What the memory popup shows: the breakdown, and the processes holding the most memory. The
/// per-process figures come from `top`, which reports the same number as Activity Monitor and
/// can see every process.
pub struct MemoryDetails {
    host: Host,
    page_size: u64,
    total: u64,
}

impl MemoryDetails {
    pub fn new() -> Self {
        let host = Host::current();
        MemoryDetails {
            host,
            page_size: host.page_size().unwrap_or(DEFAULT_PAGE_SIZE),
            total: sysctl::read_unsigned(c"hw.memsize").unwrap_or(0),
        }
    }

    fn breakdown(&self, in_processes: u64) -> Option<MemoryBreakdown> {
        let pages = self.host.memory_pages()?;
        let reusable_pages = sysctl::read_unsigned(c"vm.page_reusable_count").unwrap_or(0);
        Some(MemoryBreakdown {
            in_processes,
            system: pages.wired * self.page_size,
            reusable: reusable_pages * self.page_size,
            compressed: pages.compressor * self.page_size,
            free: self
                .total
                .saturating_sub(used_bytes(pages, self.page_size, self.total)),
        })
    }
}

impl DetailSource for MemoryDetails {
    fn collect(&mut self, process_limit: usize) -> Details {
        // Every process is listed, not only the largest, so the rest can be added up.
        let output = run_tool(
            "/usr/bin/top",
            &["-l", "1", "-o", "mem", "-stats", "pid,mem"],
        );
        let mut sizes: Vec<(i32, u64)> = parse_top_rows(&output).collect();
        sizes.sort_by_key(|&(_, bytes)| std::cmp::Reverse(bytes));
        let in_processes = sizes.iter().map(|&(_, bytes)| bytes).sum();

        // `top` cuts its own name column short, so the names come from the process table.
        let table = ProcessTable::read();
        Details {
            temperature: None,
            summary: self.breakdown(in_processes).map(Summary::Memory),
            processes: Some(heaviest(&sizes, process_limit, |pid| table.name_of(pid))),
        }
    }
}

/// The first `limit` of `sizes`, which are sorted largest first, by name; the rest added up.
fn heaviest(sizes: &[(i32, u64)], limit: usize, name_of: impl Fn(i32) -> String) -> ProcessList {
    let (top, rest) = sizes.split_at(limit.min(sizes.len()));
    ProcessList {
        top: top
            .iter()
            .map(|&(pid, bytes)| ProcessUsage {
                name: name_of(pid),
                usage: Usage::Bytes(bytes),
            })
            .collect(),
        others: (!rest.is_empty()).then(|| OtherProcesses {
            count: rest.len(),
            usage: Usage::Bytes(rest.iter().map(|&(_, bytes)| bytes).sum()),
        }),
    }
}

/// The pid and memory of each row of `top -stats pid,mem`. The rows follow a heading line that
/// starts with `PID`.
fn parse_top_rows(output: &str) -> impl Iterator<Item = (i32, u64)> {
    output
        .lines()
        .skip_while(|line| !line.starts_with("PID"))
        .skip(1)
        .filter_map(|row| {
            let mut fields = row.split_whitespace();
            let pid = fields.next()?.parse().ok()?;
            let bytes = parse_memory_size(fields.next()?)?;
            Some((pid, bytes))
        })
}

/// A size as `top` writes it, such as `578M` or `5488K`. A trailing `+` or `-` only marks a
/// value that changed.
fn parse_memory_size(size: &str) -> Option<u64> {
    let size = size.trim_end_matches(['+', '-']);
    let unit_at = size.find(|character: char| character.is_ascii_alphabetic())?;
    let (number, unit) = size.split_at(unit_at);
    let multiplier: u64 = match unit {
        "B" => 1,
        "K" => 1 << 10,
        "M" => 1 << 20,
        "G" => 1 << 30,
        "T" => 1 << 40,
        _ => return None,
    };
    let number: f64 = number.parse().ok()?;
    Some((number * multiplier as f64) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn used_pages_leaves_out_what_can_be_dropped() {
        let pages = MemoryPages {
            active: 100,
            inactive: 50,
            speculative: 10,
            wired: 40,
            compressor: 20,
            purgeable: 5,
            file_backed: 65,
        };
        assert_eq!(used_pages(pages), 150);
    }

    #[test]
    fn used_bytes_cannot_exceed_what_is_installed() {
        let pages = MemoryPages {
            wired: 10,
            ..MemoryPages::default()
        };
        assert_eq!(used_bytes(pages, 4, 1000), 40);
        assert_eq!(used_bytes(pages, 4, 30), 30);
    }

    #[test]
    fn used_percent_handles_an_unknown_total() {
        let unknown = MemoryUse { used: 1, total: 0 };
        assert_eq!(unknown.used_percent(), 0.0);
        let half = MemoryUse { used: 8, total: 16 };
        assert_eq!(half.used_percent(), 50.0);
    }

    #[test]
    fn parses_memory_sizes() {
        assert_eq!(parse_memory_size("0B"), Some(0));
        assert_eq!(parse_memory_size("5488K"), Some(5488 << 10));
        assert_eq!(parse_memory_size("578M"), Some(578 << 20));
        assert_eq!(parse_memory_size("578M+"), Some(578 << 20));
        assert_eq!(parse_memory_size("2G-"), Some(2 << 30));
        assert_eq!(parse_memory_size("MEM"), None);
        assert_eq!(parse_memory_size("12"), None);
    }

    #[test]
    fn parses_the_rows_after_the_heading() {
        let output = "Processes: 799 total\nPhysMem: 25G used\n\nPID    MEM\n418    578M\n35358  574M+\nbad row\n";
        let rows: Vec<_> = parse_top_rows(output).collect();
        assert_eq!(rows, vec![(418, 578 << 20), (35358, 574 << 20)]);
    }

    #[test]
    fn the_largest_are_named_and_the_rest_added_up() {
        let sizes = [(1, 500), (2, 300), (3, 40), (4, 2)];

        let list = heaviest(&sizes, 2, |pid| format!("process {pid}"));

        let top: Vec<_> = list
            .top
            .iter()
            .map(|process| (process.name.as_str(), process.usage))
            .collect();
        assert_eq!(
            top,
            vec![
                ("process 1", Usage::Bytes(500)),
                ("process 2", Usage::Bytes(300))
            ]
        );
        assert_eq!(
            list.others,
            Some(OtherProcesses {
                count: 2,
                usage: Usage::Bytes(42)
            })
        );
    }

    #[test]
    fn there_are_no_others_when_every_process_fits() {
        let list = heaviest(&[(1, 5)], 20, |_| String::new());
        assert_eq!(list.top.len(), 1);
        assert_eq!(list.others, None);
        assert_eq!(heaviest(&[], 20, |_| String::new()), ProcessList::default());
    }

    #[test]
    fn this_mac_reports_a_breakdown() {
        let breakdown = MemoryDetails::new()
            .breakdown(123)
            .expect("the kernel reports its memory pages");
        assert_eq!(breakdown.in_processes, 123);
        assert!(breakdown.system > 0);
        let installed = sysctl::read_unsigned(c"hw.memsize").unwrap();
        assert!(breakdown.free > 0 && breakdown.free < installed);
    }
}
