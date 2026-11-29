//! A list of top processes as text: one line per process, usage first, then the name, and a
//! last line for the processes that did not fit.

use std::fmt::Write as _;

use super::text::{truncated, write_usage};
use crate::metrics::{OtherProcesses, ProcessList};

/// How many processes a list names at most.
pub const MAX_ROWS: usize = 20;
/// The most lines a list takes: the named processes, and one line for the rest.
pub const MAX_LINES: usize = MAX_ROWS + 1;
/// The longest a line can be: a fifteen-character usage, two spaces and the name.
pub const LINE_WIDTH: usize = 15 + SEPARATOR.len() + NAME_WIDTH;
const NAME_WIDTH: usize = 30;
const SEPARATOR: &str = "  ";

const MEASURING: &str = "Measuring…";
const NO_ACTIVITY: &str = "No activity";

/// Writes the list. `None` means it is still being measured. `direction_marks` go before the
/// two directions of traffic, for the sections that list traffic.
pub fn write_process_list(
    text: &mut String,
    direction_marks: (char, char),
    processes: Option<&ProcessList>,
) {
    let Some(processes) = processes else {
        text.push_str(MEASURING);
        return;
    };
    if processes.top.is_empty() {
        text.push_str(NO_ACTIVITY);
        return;
    }
    for (row, process) in processes.top.iter().take(MAX_ROWS).enumerate() {
        if row > 0 {
            text.push('\n');
        }
        write_usage(text, process.usage, direction_marks);
        text.push_str(SEPARATOR);
        text.push_str(truncated(&process.name, NAME_WIDTH));
    }
    if let Some(others) = processes.others {
        text.push('\n');
        write_others(text, direction_marks, others);
    }
}

/// Writes the processes that were not named as one line, such as ` 4.1 GB  654 other processes`.
fn write_others(text: &mut String, direction_marks: (char, char), others: OtherProcesses) {
    write_usage(text, others.usage, direction_marks);
    text.push_str(SEPARATOR);
    let noun = if others.count == 1 {
        "process"
    } else {
        "processes"
    };
    let _ = write!(text, "{} other {noun}", others.count);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::{ProcessUsage, Throughput, Usage};

    const ARROWS: (char, char) = ('↓', '↑');

    fn list(direction_marks: (char, char), processes: Option<&ProcessList>) -> String {
        let mut text = String::new();
        write_process_list(&mut text, direction_marks, processes);
        text
    }

    fn process(name: &str, usage: Usage) -> ProcessUsage {
        ProcessUsage {
            name: name.to_owned(),
            usage,
        }
    }

    fn only(top: Vec<ProcessUsage>) -> ProcessList {
        ProcessList { top, others: None }
    }

    #[test]
    fn a_list_without_a_second_sample_is_still_measuring() {
        assert_eq!(list(ARROWS, None), MEASURING);
    }

    #[test]
    fn an_empty_list_says_so() {
        assert_eq!(list(ARROWS, Some(&ProcessList::default())), NO_ACTIVITY);
    }

    #[test]
    fn writes_one_line_per_process() {
        let processes = only(vec![
            process("WindowServer", Usage::Percent(19.3)),
            process("Finder", Usage::Percent(3.6)),
        ]);
        assert_eq!(
            list(ARROWS, Some(&processes)),
            "  19.3%  WindowServer\n   3.6%  Finder"
        );
    }

    #[test]
    fn the_processes_that_did_not_fit_get_a_last_line() {
        let processes = ProcessList {
            top: vec![process("WindowServer", Usage::Bytes(578 << 20))],
            others: Some(OtherProcesses {
                count: 654,
                usage: Usage::Bytes(4 << 30),
            }),
        };
        assert_eq!(
            list(ARROWS, Some(&processes)),
            " 578 MB  WindowServer\n 4.0 GB  654 other processes"
        );
    }

    #[test]
    fn a_single_other_process_is_singular() {
        let processes = ProcessList {
            top: vec![process("WindowServer", Usage::Percent(9.0))],
            others: Some(OtherProcesses {
                count: 1,
                usage: Usage::Percent(0.5),
            }),
        };
        assert!(list(ARROWS, Some(&processes)).ends_with("   0.5%  1 other process"));
    }

    #[test]
    fn traffic_lines_use_the_given_marks() {
        let traffic = Throughput {
            inbound: 1_240_000.0,
            outbound: 300_000.0,
        };
        let processes = ProcessList {
            top: vec![process("Safari", Usage::Throughput(traffic))],
            others: Some(OtherProcesses {
                count: 3,
                usage: Usage::Throughput(traffic),
            }),
        };
        assert_eq!(
            list(('R', 'W'), Some(&processes)),
            "R1.2 MB W300 KB  Safari\nR1.2 MB W300 KB  3 other processes"
        );
        assert!(list(ARROWS, Some(&processes)).starts_with("↓1.2 MB ↑300 KB  Safari"));
    }

    #[test]
    fn no_list_is_longer_or_wider_than_its_limits() {
        let long_name = "x".repeat(200);
        let traffic = Throughput {
            inbound: 5e9,
            outbound: 5e9,
        };
        let processes = ProcessList {
            top: (0..MAX_ROWS + 5)
                .map(|_| process(&long_name, Usage::Throughput(traffic)))
                .collect(),
            others: Some(OtherProcesses {
                count: 123_456,
                usage: Usage::Throughput(traffic),
            }),
        };

        let text = list(ARROWS, Some(&processes));

        assert_eq!(text.lines().count(), MAX_LINES);
        assert!(text.lines().all(|line| line.chars().count() <= LINE_WIDTH));
    }
}
