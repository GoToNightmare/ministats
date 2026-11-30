use std::fmt::Write as _;

use super::SectionView;
use crate::metrics::memory::{MemoryBreakdown, Pressure};
use crate::metrics::{Details, Reading, Summary};
use crate::view::process_list::{MAX_LINES, write_process_list};
use crate::view::text::write_labelled_percent;

const GIBIBYTE: f64 = (1u64 << 30) as f64;
/// The most lines the breakdown takes: the pressure, where the memory is, what the processes
/// add up to, and a blank line after each of the three.
const BREAKDOWN_LINES: usize = 16;
/// Every label is padded to this width, so the amounts line up.
const LABEL_WIDTH: usize = 26;
/// The width of an amount such as ` 46.4 GB`.
const AMOUNT_WIDTH: usize = 8;

pub struct MemoryView;

impl SectionView for MemoryView {
    fn write_bar_text(&self, text: &mut String, reading: &Reading) {
        let used = reading.memory.map(|memory| memory.used_percent());
        write_labelled_percent(text, "RAM", used);
    }

    /// The title has no amount in use: the popup refreshes that below, and the title is
    /// written only once, as the popup opens.
    fn write_popup_title(&self, text: &mut String, reading: &Reading) {
        text.push_str("Memory by process");
        if let Some(memory) = reading.memory {
            let _ = write!(
                text,
                " · {:.0} GB installed",
                memory.total as f64 / GIBIBYTE
            );
        }
    }

    /// The breakdown, a blank line, then the top processes.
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

/// Writes three groups of lines, with a blank line between them.
///
/// The second group is where the installed memory is. Its unindented lines add up to what is
/// installed, and the indented lines below one add up to it.
///
/// The third group is about the list of processes that follows. A process is listed at its
/// full size, so the processes together can hold more than the Mac has; these lines say how
/// much of that is compressed or swapped, and how little room that part really takes.
fn write_breakdown(text: &mut String, breakdown: &MemoryBreakdown) {
    if let Some(pressure) = breakdown.pressure {
        let level = match pressure {
            Pressure::Normal => "Normal",
            Pressure::Warning => "Warning",
            Pressure::Critical => "Critical",
        };
        let _ = writeln!(
            text,
            "{:<LABEL_WIDTH$}{level:>AMOUNT_WIDTH$}\n",
            "Memory pressure"
        );
    }

    let places = breakdown.places;
    write_amounts(
        text,
        &[
            ("In use", places.in_use()),
            ("  App memory", places.app),
            ("  Wired (system)", places.wired),
            ("  Compressed", places.compressed),
            ("Available", places.available()),
            ("  Free", places.free),
            ("  Cached files", places.cached),
            ("Not usable by macOS", places.unusable),
        ],
    );
    text.push('\n');

    let processes = breakdown.processes;
    write_amounts(
        text,
        &[
            ("Processes at full size", processes.full_size),
            ("  Compressed or swapped", processes.compressed_or_swapped),
            ("    takes in memory", places.compressed),
            ("    takes on disk (swap)", breakdown.swap_used),
        ],
    );
}

/// Writes one line for each label and its amount in bytes, such as `In use  31.1 GB`.
fn write_amounts(text: &mut String, amounts: &[(&str, u64)]) {
    for &(label, bytes) in amounts {
        let gigabytes = bytes as f64 / GIBIBYTE;
        let _ = writeln!(text, "{label:<LABEL_WIDTH$}{gigabytes:>5.1} GB");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::memory::{MemoryPlaces, ProcessTotals};
    use crate::metrics::{OtherProcesses, ProcessList, ProcessUsage, Usage};
    use crate::view::process_list::{LINE_WIDTH, MAX_ROWS};

    const GIB: u64 = 1 << 30;
    /// A tenth of a gibibyte, a little over, so that tenths round the way they read.
    const TENTH: u64 = GIB / 10 + 1;

    /// A 48 GB Mac whose processes hold more than that at full size.
    fn breakdown() -> MemoryBreakdown {
        MemoryBreakdown {
            pressure: Some(Pressure::Warning),
            places: MemoryPlaces {
                app: 15 * GIB + 5 * TENTH,
                wired: 3 * GIB + 5 * TENTH,
                compressed: 12 * GIB + TENTH,
                free: 10 * GIB + 2 * TENTH,
                cached: 5 * GIB + 8 * TENTH,
                unusable: 9 * TENTH,
            },
            processes: ProcessTotals {
                full_size: 46 * GIB + 4 * TENTH,
                compressed_or_swapped: 30 * GIB,
            },
            swap_used: 11 * GIB + 3 * TENTH,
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
            temperature: None,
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
            "Memory pressure            Warning\n\
             \n\
             In use                     31.1 GB\n\
             \x20 App memory               15.5 GB\n\
             \x20 Wired (system)            3.5 GB\n\
             \x20 Compressed               12.1 GB\n\
             Available                  16.0 GB\n\
             \x20 Free                     10.2 GB\n\
             \x20 Cached files              5.8 GB\n\
             Not usable by macOS         0.9 GB\n\
             \n\
             Processes at full size     46.4 GB\n\
             \x20 Compressed or swapped    30.0 GB\n\
             \x20   takes in memory        12.1 GB\n\
             \x20   takes on disk (swap)   11.3 GB\n\
             \n\
             \x20578 MB  WindowServer\n\
             \x204.1 GB  654 other processes"
        );
    }

    #[test]
    fn an_unknown_pressure_leaves_its_line_out() {
        let details = Details {
            temperature: None,
            summary: Some(Summary::Memory(MemoryBreakdown {
                pressure: None,
                ..breakdown()
            })),
            processes: None,
        };

        let text = details_text(&details);

        assert!(text.starts_with("In use "), "{text}");
        assert!(text.ends_with("11.3 GB\n\nMeasuring…"), "{text}");
    }

    #[test]
    fn the_pressure_is_named() {
        let named = |pressure| {
            let details = Details {
                temperature: None,
                summary: Some(Summary::Memory(MemoryBreakdown {
                    pressure: Some(pressure),
                    ..breakdown()
                })),
                processes: None,
            };
            details_text(&details).lines().next().map(str::to_owned)
        };

        assert_eq!(
            named(Pressure::Normal).as_deref(),
            Some("Memory pressure             Normal")
        );
        assert_eq!(
            named(Pressure::Critical).as_deref(),
            Some("Memory pressure           Critical")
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
        let huge = 1024 * GIB;
        let details = Details {
            temperature: None,
            summary: Some(Summary::Memory(MemoryBreakdown {
                pressure: Some(Pressure::Critical),
                places: MemoryPlaces {
                    app: huge,
                    wired: huge,
                    compressed: huge,
                    free: huge,
                    cached: huge,
                    unusable: huge,
                },
                processes: ProcessTotals {
                    full_size: huge,
                    compressed_or_swapped: huge,
                },
                swap_used: huge,
            })),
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
