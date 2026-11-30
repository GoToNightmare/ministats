//! Memory: how much is in use, where all of it is, and which processes hold the most.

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

/// How short of memory macOS judges the Mac to be. Activity Monitor draws the same three
/// levels in green, yellow and red.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressure {
    Normal,
    Warning,
    Critical,
}

impl Pressure {
    /// The level as the kernel numbers it. `None` for a number this code does not know.
    fn from_level(level: u64) -> Option<Self> {
        match level {
            1 => Some(Pressure::Normal),
            2 => Some(Pressure::Warning),
            4 => Some(Pressure::Critical),
            _ => None,
        }
    }

    fn read() -> Option<Self> {
        Self::from_level(sysctl::read_unsigned(
            c"kern.memorystatus_vm_pressure_level",
        )?)
    }
}

/// Where the installed memory is, in bytes. The kernel counts all six parts at the same
/// moment, so they add up to the installed memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemoryPlaces {
    /// Memory that apps hold and that sits in memory as it is: "App Memory" in Activity
    /// Monitor.
    pub app: u64,
    /// Memory the system holds and can neither move nor compress: the kernel, drivers and
    /// graphics.
    pub wired: u64,
    /// The space taken by the memory that macOS has compressed.
    pub compressed: u64,
    /// Memory nothing is using.
    pub free: u64,
    /// Files macOS keeps in memory in case they are needed again. It gives this memory up as
    /// soon as anything else needs it.
    pub cached: u64,
    /// Installed memory that macOS does not manage at all.
    pub unusable: u64,
}

impl MemoryPlaces {
    fn new(pages: MemoryPages, page_size: u64, total: u64) -> Self {
        let in_use = used_bytes(pages, page_size, total);
        let wired = (pages.wired * page_size).min(in_use);
        let compressed = (pages.compressor * page_size).min(in_use - wired);
        let free = pages.free * page_size;
        let cached = (pages.file_backed + pages.purgeable) * page_size;
        MemoryPlaces {
            app: in_use - wired - compressed,
            wired,
            compressed,
            free,
            cached,
            unusable: total.saturating_sub(in_use + free + cached),
        }
    }

    /// The same amount as the menu bar's percentage is a share of.
    pub fn in_use(&self) -> u64 {
        self.app + self.wired + self.compressed
    }

    /// What an app can still get without anything being compressed or swapped.
    pub fn available(&self) -> u64 {
        self.free + self.cached
    }
}

/// What the processes add up to, in bytes. `top` gives a process's memory as Activity Monitor
/// does: at its full size, which counts the part macOS has compressed, or moved to the swap
/// files, as if it were still in memory as it was. That is why the processes together can
/// hold more memory than the Mac has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProcessTotals {
    /// Every process's memory added together.
    pub full_size: u64,
    /// The part of `full_size` that is compressed or in the swap files.
    pub compressed_or_swapped: u64,
}

impl ProcessTotals {
    fn of(rows: &[TopRow]) -> Self {
        ProcessTotals {
            full_size: rows.iter().map(|row| row.memory).sum(),
            compressed_or_swapped: rows.iter().map(|row| row.compressed).sum(),
        }
    }
}

/// What the memory popup shows above its processes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemoryBreakdown {
    /// `None` if macOS does not say, or says something this code does not know.
    pub pressure: Option<Pressure>,
    pub places: MemoryPlaces,
    /// Measured a moment before `places`, and far less exactly: `top` rounds a large process
    /// to a whole gigabyte.
    pub processes: ProcessTotals,
    /// The space in use in the swap files on disk.
    pub swap_used: u64,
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

    fn breakdown(&self, processes: ProcessTotals) -> Option<MemoryBreakdown> {
        let pages = self.host.memory_pages()?;
        Some(MemoryBreakdown {
            pressure: Pressure::read(),
            places: MemoryPlaces::new(pages, self.page_size, self.total),
            processes,
            swap_used: sysctl::swap_used().unwrap_or(0),
        })
    }
}

impl DetailSource for MemoryDetails {
    fn collect(&mut self, process_limit: usize) -> Details {
        // Every process is listed, not only the largest, so they can all be added up.
        let output = run_tool(
            "/usr/bin/top",
            &["-l", "1", "-o", "mem", "-stats", "pid,mem,cmprs"],
        );
        let rows: Vec<TopRow> = parse_top_rows(&output).collect();
        let mut sizes: Vec<(i32, u64)> = rows.iter().map(|row| (row.pid, row.memory)).collect();
        sizes.sort_by_key(|&(_, bytes)| std::cmp::Reverse(bytes));

        // `top` cuts its own name column short, so the names come from the process table.
        let table = ProcessTable::read();
        Details {
            temperature: None,
            summary: self
                .breakdown(ProcessTotals::of(&rows))
                .map(Summary::Memory),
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

/// One process as `top` reports it, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TopRow {
    pid: i32,
    /// The process's memory at its full size.
    memory: u64,
    /// The part of `memory` that is compressed or in the swap files.
    compressed: u64,
}

/// Each row of `top -stats pid,mem,cmprs`. The rows follow a heading line that starts with
/// `PID`. A process whose compressed part cannot be read is kept, with none.
fn parse_top_rows(output: &str) -> impl Iterator<Item = TopRow> {
    output
        .lines()
        .skip_while(|line| !line.starts_with("PID"))
        .skip(1)
        .filter_map(|row| {
            let mut fields = row.split_whitespace();
            let pid = fields.next()?.parse().ok()?;
            let memory = parse_memory_size(fields.next()?)?;
            let compressed = fields.next().and_then(parse_memory_size).unwrap_or(0);
            Some(TopRow {
                pid,
                memory,
                // No more of a process can be compressed than there is of it.
                compressed: compressed.min(memory),
            })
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

    const PAGE: u64 = 4;

    fn pages() -> MemoryPages {
        MemoryPages {
            free: 30,
            active: 100,
            inactive: 50,
            speculative: 10,
            wired: 40,
            compressor: 20,
            purgeable: 5,
            file_backed: 65,
        }
    }

    #[test]
    fn used_pages_leaves_out_what_can_be_dropped() {
        assert_eq!(used_pages(pages()), 150);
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
    fn the_places_add_up_to_what_is_installed() {
        // The kernel manages 250 pages: 150 in use, 70 of cached files and 30 free.
        let installed = 260 * PAGE;

        let places = MemoryPlaces::new(pages(), PAGE, installed);

        assert_eq!(
            places,
            MemoryPlaces {
                app: 90 * PAGE,
                wired: 40 * PAGE,
                compressed: 20 * PAGE,
                free: 30 * PAGE,
                cached: 70 * PAGE,
                unusable: 10 * PAGE,
            }
        );
        assert_eq!(places.in_use(), used_bytes(pages(), PAGE, installed));
        assert_eq!(places.available(), 100 * PAGE);
        assert_eq!(
            places.in_use() + places.available() + places.unusable,
            installed
        );
    }

    #[test]
    fn the_places_never_hold_more_than_is_installed() {
        // Less is installed than the kernel says is wired alone.
        let places = MemoryPlaces::new(pages(), PAGE, 30 * PAGE);

        assert_eq!(places.in_use(), 30 * PAGE);
        assert_eq!((places.app, places.compressed), (0, 0));
        assert_eq!(places.unusable, 0);
    }

    #[test]
    fn pressure_is_one_of_three_levels() {
        assert_eq!(Pressure::from_level(1), Some(Pressure::Normal));
        assert_eq!(Pressure::from_level(2), Some(Pressure::Warning));
        assert_eq!(Pressure::from_level(4), Some(Pressure::Critical));
        assert_eq!(Pressure::from_level(0), None);
        assert_eq!(Pressure::from_level(3), None);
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
        let output = "Processes: 799 total\nPhysMem: 25G used\n\nPID    MEM   CMPRS\n\
                      418    578M  138M\n35358  574M+ 0B\nbad row\n";
        let rows: Vec<_> = parse_top_rows(output).collect();
        assert_eq!(
            rows,
            vec![
                TopRow {
                    pid: 418,
                    memory: 578 << 20,
                    compressed: 138 << 20
                },
                TopRow {
                    pid: 35358,
                    memory: 574 << 20,
                    compressed: 0
                }
            ]
        );
    }

    #[test]
    fn a_process_without_a_readable_compressed_part_is_kept() {
        let output = "PID MEM CMPRS\n7 10M\n8 10M N/A\n9 10M 20M\n";
        let rows: Vec<_> = parse_top_rows(output).collect();

        let compressed: Vec<_> = rows.iter().map(|row| (row.pid, row.compressed)).collect();
        assert_eq!(compressed, vec![(7, 0), (8, 0), (9, 10 << 20)]);
    }

    #[test]
    fn the_processes_are_added_up() {
        let rows = [
            TopRow {
                pid: 1,
                memory: 500,
                compressed: 300,
            },
            TopRow {
                pid: 2,
                memory: 40,
                compressed: 0,
            },
        ];
        assert_eq!(
            ProcessTotals::of(&rows),
            ProcessTotals {
                full_size: 540,
                compressed_or_swapped: 300
            }
        );
        assert_eq!(ProcessTotals::of(&[]), ProcessTotals::default());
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
    fn this_mac_reports_a_breakdown_that_adds_up() {
        let totals = ProcessTotals {
            full_size: 123,
            compressed_or_swapped: 45,
        };
        let breakdown = MemoryDetails::new()
            .breakdown(totals)
            .expect("the kernel reports its memory pages");
        let installed = sysctl::read_unsigned(c"hw.memsize").unwrap();
        let places = breakdown.places;

        assert_eq!(breakdown.processes, totals);
        assert!(places.wired > 0 && places.app > 0);
        assert!(places.free > 0 && places.free < installed);
        assert_eq!(
            places.in_use() + places.available() + places.unusable,
            installed
        );
        // What macOS does not manage is a small part of what is installed.
        assert!(places.unusable < installed / 10, "{}", places.unusable);
        assert!(breakdown.pressure.is_some());
    }

    #[test]
    fn this_mac_lists_every_process_with_its_compressed_part() {
        let output = run_tool(
            "/usr/bin/top",
            &["-l", "1", "-o", "mem", "-stats", "pid,mem,cmprs"],
        );
        // The first line is `Processes: 500 total, …`.
        let announced: usize = output
            .split_whitespace()
            .nth(1)
            .and_then(|count| count.parse().ok())
            .expect("top starts with how many processes there are");

        let rows: Vec<TopRow> = parse_top_rows(&output).collect();

        assert_eq!(rows.len(), announced);
        assert!(rows.iter().all(|row| row.compressed <= row.memory));
        assert!(ProcessTotals::of(&rows).full_size > 0);
    }
}
