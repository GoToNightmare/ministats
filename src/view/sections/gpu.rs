use super::{SectionView, TEMPERATURE_LINES, write_temperature_lines};
use crate::metrics::{Details, Reading};
use crate::view::process_list::{MAX_LINES, write_process_list};
use crate::view::text::write_labelled_percent;

pub struct GpuView;

impl SectionView for GpuView {
    fn write_bar_text(&self, text: &mut String, reading: &Reading) {
        write_labelled_percent(text, "GPU", reading.gpu);
    }

    fn write_popup_title(&self, text: &mut String, _reading: &Reading) {
        text.push_str("GPU by process");
    }

    /// The temperature, a blank line, then the top processes.
    fn write_details(&self, text: &mut String, details: &Details) {
        write_temperature_lines(text, details);
        write_process_list(text, self.direction_marks(), details.processes.as_ref());
    }

    fn detail_line_limit(&self) -> usize {
        TEMPERATURE_LINES + MAX_LINES
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::{OtherProcesses, ProcessList, ProcessUsage, Temperature, Usage};
    use crate::view::process_list::{LINE_WIDTH, MAX_ROWS};

    const WARM: Temperature = Temperature {
        average: 62.4,
        hottest: 63.5,
    };

    fn process(name: &str, percent: f64) -> ProcessUsage {
        ProcessUsage {
            name: name.to_owned(),
            usage: Usage::Percent(percent),
        }
    }

    fn details_text(details: &Details) -> String {
        let mut text = String::new();
        GpuView.write_details(&mut text, details);
        text
    }

    #[test]
    fn the_temperature_comes_before_the_processes() {
        let details = Details {
            temperature: Some(WARM),
            summary: None,
            processes: Some(ProcessList {
                top: vec![process("WindowServer", 3.1)],
                others: None,
            }),
        };
        assert_eq!(
            details_text(&details),
            "Temperature  62 °C average, 64 °C hottest\n\
             \n\
             \x20  3.1%  WindowServer"
        );
    }

    #[test]
    fn the_temperature_is_shown_while_the_processes_are_still_measured() {
        let details = Details {
            temperature: Some(WARM),
            ..Details::default()
        };
        assert_eq!(
            details_text(&details),
            "Temperature  62 °C average, 64 °C hottest\n\nMeasuring…"
        );
    }

    #[test]
    fn without_a_temperature_only_the_processes_are_shown() {
        let details = Details {
            processes: Some(ProcessList {
                top: vec![process("WindowServer", 3.1)],
                others: None,
            }),
            ..Details::default()
        };
        assert_eq!(details_text(&details), "   3.1%  WindowServer");
    }

    #[test]
    fn the_popup_is_sized_for_the_temperature_and_a_full_list() {
        let details = Details {
            temperature: Some(Temperature {
                average: 104.0,
                hottest: 110.0,
            }),
            summary: None,
            processes: Some(ProcessList {
                top: vec![process("busy", 1.0); MAX_ROWS],
                others: Some(OtherProcesses {
                    count: 2,
                    usage: Usage::Percent(0.2),
                }),
            }),
        };

        let text = details_text(&details);

        assert_eq!(text.lines().count(), GpuView.detail_line_limit());
        assert!(text.lines().all(|line| line.chars().count() <= LINE_WIDTH));
    }
}
