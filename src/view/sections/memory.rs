use std::fmt::Write as _;

use super::SectionView;
use crate::metrics::memory::MemoryBreakdown;
use crate::metrics::{Details, Reading, Summary};
use crate::view::process_list::{MAX_LINES, write_process_list};
use crate::view::text::write_labelled_percent;

const GIBIBYTE: f64 = (1u64 << 30) as f64;
/// The lines of the breakdown, and the blank line after them.
const BREAKDOWN_LINES: usize = 6;

pub struct MemoryView;

impl SectionView for MemoryView {
    fn write_bar_text(&self, text: &mut String, reading: &Reading) {
        let used = reading.memory.map(|memory| memory.used_percent());
        write_labelled_percent(text, "RAM", used);
    }

    fn write_popup_title(&self, text: &mut String, reading: &Reading) {
        text.push_str("Memory by process");
        if let Some(memory) = reading.memory {
            let used = memory.used as f64 / GIBIBYTE;
            let total = memory.total as f64 / GIBIBYTE;
            let _ = write!(text, " · {used:.1} of {total:.0} GB used");
        }
    }

    /// What the memory in use is made of, a blank line, then the top processes.
    fn write_details(&self, text: &mut String, details: &Details) {
        if let Some(Summary::Memory(breakdown)) = &details.summary {
            write_breakdown(text, breakdown);
            text.push('\n');
        }
        write_process_list(text, self.direction_marks(), details.processes.as_ref());
    }

    fn detail_line_limit(&self) -> usize {
        BREAKDOWN_LINES + MAX_LINES
    }
}

/// Writes the parts of the memory in use, one to a line, then what is free. The list of
/// processes only shows the largest ones, so on its own it looks like far less than the amount
/// in use; these lines account for the difference.
fn write_breakdown(text: &mut String, breakdown: &MemoryBreakdown) {
    let parts = [
        ("In processes", breakdown.in_processes),
        ("System", breakdown.system),
        ("Freed, not yet reclaimed", breakdown.reclaimable),
        ("Compressed", breakdown.compressed),
        ("Free", breakdown.free),
    ];
    for (label, bytes) in parts {
        let _ = writeln!(text, "{label:<24}  {:>4.1} GB", bytes as f64 / GIBIBYTE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::{OtherProcesses, ProcessList, ProcessUsage, Usage};
    use crate::view::process_list::{LINE_WIDTH, MAX_ROWS};

    const GIB: u64 = 1 << 30;

    fn breakdown() -> MemoryBreakdown {
        MemoryBreakdown {
            in_processes: 9 * GIB + GIB / 10,
            system: 3 * GIB + GIB / 5,
            reclaimable: 4 * GIB + 4 * GIB / 5,
            compressed: 0,
            free: 35 * GIB + 2 * GIB / 5,
        }
    }

    fn details_text(details: &Details) -> String {
        let mut text = String::new();
        MemoryView.write_details(&mut text, details);
        text
    }

    #[test]
    fn the_breakdown_comes_before_the_processes() {
        let details = Details {
            summary: Some(Summary::Memory(breakdown())),
            processes: Some(ProcessList {
                top: vec![ProcessUsage {
                    name: "WindowServer".to_owned(),
                    usage: Usage::Bytes(578 << 20),
                }],
                others: Some(OtherProcesses {
                    count: 654,
                    usage: Usage::Bytes(4 * GIB + GIB / 10),
                }),
            }),
        };

        assert_eq!(
            details_text(&details),
            "In processes               9.1 GB\n\
             System                     3.2 GB\n\
             Freed, not yet reclaimed   4.8 GB\n\
             Compressed                 0.0 GB\n\
             Free                      35.4 GB\n\
             \n\
             \x20578 MB  WindowServer\n\
             \x204.1 GB  654 other processes"
        );
    }

    #[test]
    fn without_a_breakdown_only_the_processes_are_shown() {
        assert_eq!(details_text(&Details::default()), "Measuring…");
    }

    #[test]
    fn the_popup_is_sized_for_the_breakdown_and_a_full_list() {
        let process = ProcessUsage {
            name: "busy".to_owned(),
            usage: Usage::Bytes(1 << 20),
        };
        let details = Details {
            summary: Some(Summary::Memory(breakdown())),
            processes: Some(ProcessList {
                top: vec![process; MAX_ROWS],
                others: Some(OtherProcesses {
                    count: 2,
                    usage: Usage::Bytes(1),
                }),
            }),
        };

        let text = details_text(&details);

        assert_eq!(text.lines().count(), MemoryView.detail_line_limit());
        assert!(text.lines().all(|line| line.chars().count() <= LINE_WIDTH));
    }
}
