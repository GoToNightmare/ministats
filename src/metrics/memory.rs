//! Memory: how much is in use, and which processes hold the most.

use super::processes::{ProcessTable, run_tool};
use super::{DetailSource, ProcessUsage, Usage};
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
            total: sysctl::read_u64(c"hw.memsize").unwrap_or(0),
        }
    }

    pub fn read(&self) -> Option<MemoryUse> {
        if self.total == 0 {
            return None;
        }
        let used = used_pages(self.host.memory_pages()?) * self.page_size;
        Some(MemoryUse {
            used: used.min(self.total),
            total: self.total,
        })
    }
}

fn used_pages(pages: MemoryPages) -> u64 {
    let held = pages.active + pages.inactive + pages.speculative + pages.wired + pages.compressor;
    // Purgeable and file-backed pages can be dropped at once, so they do not count as used.
    held.saturating_sub(pages.purgeable + pages.file_backed)
}

/// The processes holding the most memory. The figures come from `top`, which reports the same
/// number as Activity Monitor and can see every process.
pub struct TopProcesses;

impl DetailSource for TopProcesses {
    fn top_processes(&mut self, limit: usize) -> Option<Vec<ProcessUsage>> {
        let limit_argument = limit.to_string();
        let output = run_tool(
            "/usr/bin/top",
            &[
                "-l",
                "1",
                "-o",
                "mem",
                "-n",
                &limit_argument,
                "-stats",
                "pid,mem",
            ],
        );
        // `top` cuts its own name column short, so the names come from the process table.
        let table = ProcessTable::read();
        let heaviest = parse_top_rows(&output)
            .take(limit)
            .map(|(pid, bytes)| ProcessUsage {
                name: table.name_of(pid),
                usage: Usage::Bytes(bytes),
            })
            .collect();
        Some(heaviest)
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
}
