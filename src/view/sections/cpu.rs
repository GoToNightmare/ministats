use std::fmt::Write as _;

use super::{SectionView, TEMPERATURE_LINES, write_temperature_lines};
use crate::metrics::cpu::{self, CoreGroup, CoreLoad};
use crate::metrics::{Details, Reading, Summary};
use crate::view::process_list::{MAX_LINES, write_process_list};
use crate::view::text::write_labelled_percent;

/// How many characters a core's bar is wide when the core is fully busy.
const BAR_WIDTH: usize = 20;
const BAR_FILLED: char = '#';
const BAR_EMPTY: char = '.';
const CORES_MEASURING: &str = "Cores: measuring…";

pub struct CpuView;

impl SectionView for CpuView {
    fn write_bar_text(&self, text: &mut String, reading: &Reading) {
        write_labelled_percent(text, "CPU", reading.cpu);
    }

    fn write_popup_title(&self, text: &mut String, _reading: &Reading) {
        // The bar shows the share of all cores; the list, like Activity Monitor, shows each
        // process against one core.
        text.push_str("CPU by process (100% = one core)");
    }

    /// The temperature, then each kind of core with a bar per core, fastest kind first, then
    /// the top processes. A blank line follows the temperature and each kind.
    fn write_details(&self, text: &mut String, details: &Details) {
        write_temperature_lines(text, details);
        match &details.summary {
            Some(Summary::CoreGroups(groups)) => groups
                .iter()
                .for_each(|group| write_core_group(text, group)),
            _ => {
                text.push_str(CORES_MEASURING);
                text.push_str("\n\n");
            }
        }
        write_process_list(text, self.direction_marks(), details.processes.as_ref());
    }

    fn detail_line_limit(&self) -> usize {
        // Each kind takes a heading, a line per core and a blank line.
        let core_lines: usize = cpu::core_kinds().iter().map(|kind| kind.count + 2).sum();
        TEMPERATURE_LINES + core_lines + MAX_LINES
    }
}

/// Writes a heading such as `Super cores`, a line per core, and a blank line.
fn write_core_group(text: &mut String, group: &CoreGroup) {
    if group.name.is_empty() {
        text.push_str("Cores\n");
    } else {
        let _ = writeln!(text, "{} cores", group.name);
    }
    for core in &group.cores {
        write_core(text, *core);
        text.push('\n');
    }
    text.push('\n');
}

/// Writes one core as its number, a bar and its load, such as `13 [####................]  22%`.
fn write_core(text: &mut String, core: CoreLoad) {
    let percent = core.percent.clamp(0.0, 100.0);
    let filled = ((percent / 100.0 * BAR_WIDTH as f32).round() as usize).min(BAR_WIDTH);

    let _ = write!(text, "{:>2} [", core.number);
    text.extend(std::iter::repeat_n(BAR_FILLED, filled));
    text.extend(std::iter::repeat_n(BAR_EMPTY, BAR_WIDTH - filled));
    // Adding zero turns a negative zero into a plain one, which would otherwise print "-0".
    let _ = write!(text, "] {:>3.0}%", percent + 0.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::{OtherProcesses, ProcessList, ProcessUsage, Temperature, Usage};
    use crate::view::process_list::{LINE_WIDTH, MAX_ROWS};

    const WARM: Temperature = Temperature {
        average: 64.6,
        hottest: 71.2,
    };

    fn core_line(number: usize, percent: f32) -> String {
        let mut text = String::new();
        write_core(&mut text, CoreLoad { number, percent });
        text
    }

    fn group(name: &str, cores: &[(usize, f32)]) -> CoreGroup {
        CoreGroup {
            name: name.to_owned(),
            cores: cores
                .iter()
                .map(|&(number, percent)| CoreLoad { number, percent })
                .collect(),
        }
    }

    fn only(top: Vec<ProcessUsage>) -> ProcessList {
        ProcessList { top, others: None }
    }

    fn details_text(details: &Details) -> String {
        let mut text = String::new();
        CpuView.write_details(&mut text, details);
        text
    }

    #[test]
    fn a_core_is_a_number_a_bar_and_a_percentage() {
        assert_eq!(core_line(13, 22.0), "13 [####................]  22%");
        assert_eq!(core_line(1, 15.0), " 1 [###.................]  15%");
        assert_eq!(core_line(8, 7.0), " 8 [#...................]   7%");
    }

    #[test]
    fn the_bar_is_empty_at_rest_and_full_when_busy() {
        assert_eq!(core_line(2, 0.0), " 2 [....................]   0%");
        assert_eq!(core_line(2, 100.0), " 2 [####################] 100%");
        // Out-of-range input cannot break the bar.
        assert_eq!(core_line(2, 250.0), " 2 [####################] 100%");
        assert_eq!(core_line(2, -3.0), " 2 [....................]   0%");
    }

    #[test]
    fn every_core_line_has_the_same_width_and_fits_the_popup() {
        let widths: Vec<usize> = [(1, 0.0), (9, 49.6), (18, 100.0), (128, 5.0)]
            .iter()
            .map(|&(number, percent)| core_line(number, percent).chars().count())
            .collect();
        assert_eq!(&widths[..3], [30, 30, 30]);
        assert!(widths.iter().all(|&width| width <= LINE_WIDTH));
    }

    #[test]
    fn kinds_come_first_each_followed_by_a_blank_line_then_the_processes() {
        let process = ProcessUsage {
            name: "WindowServer".to_owned(),
            usage: Usage::Percent(24.7),
        };
        let details = Details {
            temperature: None,
            summary: Some(Summary::CoreGroups(vec![
                group("Super", &[(3, 22.0), (4, 14.0)]),
                group("Performance", &[(1, 15.0), (2, 7.0)]),
            ])),
            processes: Some(only(vec![process])),
        };

        assert_eq!(
            details_text(&details),
            "Super cores\n\
             \x203 [####................]  22%\n\
             \x204 [###.................]  14%\n\
             \n\
             Performance cores\n\
             \x201 [###.................]  15%\n\
             \x202 [#...................]   7%\n\
             \n\
             \x20 24.7%  WindowServer"
        );
    }

    #[test]
    fn cores_of_an_unknown_kind_get_a_plain_heading() {
        let details = Details {
            temperature: None,
            summary: Some(Summary::CoreGroups(vec![group("", &[(1, 50.0)])])),
            processes: Some(ProcessList::default()),
        };
        assert!(details_text(&details).starts_with("Cores\n 1 [##########..........]  50%\n\n"));
    }

    #[test]
    fn processes_are_shown_before_the_cores_are_measured() {
        let process = ProcessUsage {
            name: "WindowServer".to_owned(),
            usage: Usage::Percent(19.3),
        };
        let details = Details {
            temperature: None,
            summary: None,
            processes: Some(only(vec![process])),
        };
        assert_eq!(
            details_text(&details),
            "Cores: measuring…\n\n  19.3%  WindowServer"
        );
    }

    #[test]
    fn the_temperature_comes_first_followed_by_a_blank_line() {
        let details = Details {
            temperature: Some(WARM),
            summary: Some(Summary::CoreGroups(vec![group("Super", &[(1, 50.0)])])),
            processes: Some(ProcessList::default()),
        };
        assert!(details_text(&details).starts_with(
            "Temperature  65 °C average, 71 °C hottest\n\
             \n\
             Super cores\n\
             \x201 [##########..........]  50%\n"
        ));
    }

    #[test]
    fn the_popup_is_sized_for_every_core_and_a_full_process_list() {
        let kinds = cpu::core_kinds();
        let groups: Vec<CoreGroup> = kinds
            .iter()
            .map(|kind| CoreGroup {
                name: kind.name.clone(),
                cores: vec![
                    CoreLoad {
                        number: 1,
                        percent: 50.0
                    };
                    kind.count
                ],
            })
            .collect();
        let process = ProcessUsage {
            name: "busy".to_owned(),
            usage: Usage::Percent(1.0),
        };
        let details = Details {
            temperature: Some(WARM),
            summary: Some(Summary::CoreGroups(groups)),
            processes: Some(ProcessList {
                top: vec![process; MAX_ROWS + 3],
                others: Some(OtherProcesses {
                    count: 7,
                    usage: Usage::Percent(0.7),
                }),
            }),
        };

        assert_eq!(
            details_text(&details).lines().count(),
            CpuView.detail_line_limit()
        );
    }
}
