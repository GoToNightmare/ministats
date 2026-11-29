//! A list of top processes as text: one line per process, usage first, then the name.

use super::text::{truncated, write_usage};
use crate::metrics::ProcessUsage;

/// How many processes a list shows at most.
pub const MAX_ROWS: usize = 20;
/// The longest a line can be: an eleven-character usage, two spaces and the name.
pub const LINE_WIDTH: usize = 11 + SEPARATOR.len() + NAME_WIDTH;
const NAME_WIDTH: usize = 30;
const SEPARATOR: &str = "  ";

const MEASURING: &str = "Measuring…";
const NO_ACTIVITY: &str = "No activity";

/// Writes the list. `None` means it is still being measured. `direction_marks` go before the
/// two directions of traffic, for the sections that list traffic.
pub fn write_process_list(
    text: &mut String,
    direction_marks: (char, char),
    processes: Option<&[ProcessUsage]>,
) {
    let Some(processes) = processes else {
        text.push_str(MEASURING);
        return;
    };
    if processes.is_empty() {
        text.push_str(NO_ACTIVITY);
        return;
    }
    for (row, process) in processes.iter().take(MAX_ROWS).enumerate() {
        if row > 0 {
            text.push('\n');
        }
        write_usage(text, process.usage, direction_marks);
        text.push_str(SEPARATOR);
        text.push_str(truncated(&process.name, NAME_WIDTH));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::{Throughput, Usage};

    const ARROWS: (char, char) = ('↓', '↑');

    fn list(direction_marks: (char, char), processes: Option<&[ProcessUsage]>) -> String {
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

    #[test]
    fn a_list_without_a_second_sample_is_still_measuring() {
        assert_eq!(list(ARROWS, None), MEASURING);
    }

    #[test]
    fn an_empty_list_says_so() {
        assert_eq!(list(ARROWS, Some(&[])), NO_ACTIVITY);
    }

    #[test]
    fn writes_one_line_per_process() {
        let processes = [
            process("WindowServer", Usage::Percent(19.3)),
            process("Finder", Usage::Percent(3.6)),
        ];
        assert_eq!(
            list(ARROWS, Some(&processes)),
            "  19.3%  WindowServer\n   3.6%  Finder"
        );
    }

    #[test]
    fn traffic_lines_use_the_given_marks() {
        let traffic = Throughput {
            inbound: 1_240_000.0,
            outbound: 300_000.0,
        };
        let processes = [process("Safari", Usage::Throughput(traffic))];
        assert_eq!(list(('R', 'W'), Some(&processes)), "R1.2M W300K  Safari");
        assert_eq!(list(ARROWS, Some(&processes)), "↓1.2M ↑300K  Safari");
    }

    #[test]
    fn no_line_is_longer_than_the_line_width() {
        let long_name = "x".repeat(200);
        let traffic = Throughput {
            inbound: 5e9,
            outbound: 5e9,
        };
        let processes: Vec<_> = (0..MAX_ROWS + 5)
            .map(|_| process(&long_name, Usage::Throughput(traffic)))
            .collect();

        let text = list(ARROWS, Some(&processes));

        assert_eq!(text.lines().count(), MAX_ROWS);
        assert!(text.lines().all(|line| line.chars().count() <= LINE_WIDTH));
    }
}
