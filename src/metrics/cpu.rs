//! CPU: how busy all cores are, how busy each one is, and which processes are using them.

use std::ffi::CString;
use std::thread;

use super::processes::{Process, ProcessTable};
use super::rates::Baseline;
use super::temperature::{Part, Thermometer};
use super::{DetailSource, Details, OtherProcesses, ProcessList, ProcessUsage, Summary, Usage};
use crate::ffi::mach::{CpuTicks, Host};
use crate::ffi::sysctl;

/// Measures CPU use as the share of ticks that were not idle since the previous reading.
pub struct CpuMeter {
    host: Host,
    baseline: Baseline<CpuTicks>,
    /// The most recent load, kept for when a reading comes too soon after the last to measure.
    latest: Option<f32>,
}

impl CpuMeter {
    pub fn new() -> Self {
        let host = Host::current();
        CpuMeter {
            host,
            baseline: Baseline::new(host.cpu_ticks()),
            latest: None,
        }
    }

    /// Percent of all cores busy since the previous reading.
    pub fn read(&mut self) -> Option<f32> {
        let host = self.host;
        let load = self
            .baseline
            .advance(|| host.cpu_ticks())
            .and_then(|change| busy_percent(change.before, change.after));
        if load.is_some() {
            self.latest = load;
        }
        self.latest
    }

    /// Starts measuring from now.
    pub fn restart(&mut self) {
        self.baseline = Baseline::new(self.host.cpu_ticks());
    }
}

/// The share of ticks between two readings that were not idle, in percent. `None` if no ticks
/// passed at all.
fn busy_percent(before: CpuTicks, after: CpuTicks) -> Option<f32> {
    // The counters are 32-bit and wrap around, so subtract with wrapping.
    let spent = |after: u32, before: u32| u64::from(after.wrapping_sub(before));
    let busy = spent(after.user, before.user)
        + spent(after.system, before.system)
        + spent(after.nice, before.nice);
    let total = busy + spent(after.idle, before.idle);
    (total > 0).then(|| busy as f32 * 100.0 / total as f32)
}

/// One kind of core in this Mac, such as its Super cores, and which cores are of that kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoreKind {
    /// The name macOS gives the kind, such as `Super` or `Performance`. Empty if unknown.
    pub name: String,
    pub count: usize,
    /// Where this kind's cores start in the system's core order, counting from zero.
    first: usize,
}

/// The kinds of core in this Mac, fastest first.
pub fn core_kinds() -> Vec<CoreKind> {
    let core_count = thread::available_parallelism().map_or(1, usize::from);
    let level_count = sysctl::read_unsigned(c"hw.nperflevels").unwrap_or(0);
    let levels: Vec<(String, usize)> = (0..level_count).filter_map(read_level).collect();
    arrange_kinds(&levels, core_count)
}

/// The name and core count of one performance level; level 0 is the fastest.
fn read_level(level: u64) -> Option<(String, usize)> {
    let name = CString::new(format!("hw.perflevel{level}.name")).ok()?;
    let count = CString::new(format!("hw.perflevel{level}.logicalcpu")).ok()?;
    Some((
        sysctl::read_string(&name)?,
        sysctl::read_unsigned(&count)? as usize,
    ))
}

/// Works out which cores belong to which kind. `levels` are the name and core count of each
/// kind from fastest to slowest, which is how macOS lists them; it numbers the cores the other
/// way round, slowest kind first. If the levels do not account for every core, all cores are
/// put in one unnamed kind.
fn arrange_kinds(levels: &[(String, usize)], core_count: usize) -> Vec<CoreKind> {
    let listed: usize = levels.iter().map(|(_, count)| count).sum();
    if listed != core_count || levels.iter().any(|(_, count)| *count == 0) {
        return vec![CoreKind {
            name: String::new(),
            count: core_count,
            first: 0,
        }];
    }

    let mut first = core_count;
    levels
        .iter()
        .map(|(name, count)| {
            first -= count;
            CoreKind {
                name: name.clone(),
                count: *count,
                first,
            }
        })
        .collect()
}

/// The load of the cores of one kind.
#[derive(Clone, Debug, PartialEq)]
pub struct CoreGroup {
    /// See [`CoreKind::name`].
    pub name: String,
    pub cores: Vec<CoreLoad>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoreLoad {
    /// The core's number as macOS counts them, starting from 1.
    pub number: usize,
    /// How busy the core was, in percent.
    pub percent: f32,
}

/// What the CPU popup shows: how hot the CPU is, each core's load, and the processes using the
/// most CPU.
pub struct CpuDetails {
    host: Host,
    kinds: Vec<CoreKind>,
    /// Each core's ticks at the previous call.
    core_baseline: Option<Vec<CpuTicks>>,
    /// `None` on a Mac without CPU temperature sensors.
    thermometer: Option<Thermometer>,
}

impl CpuDetails {
    pub fn new() -> Self {
        CpuDetails {
            host: Host::current(),
            kinds: core_kinds(),
            core_baseline: None,
            thermometer: Thermometer::new(Part::Cpu),
        }
    }
}

impl CpuDetails {
    /// Each core's load since the previous call, grouped by kind, fastest kind first. `None`
    /// on the first call, when there is nothing to compare with yet.
    fn core_groups(&mut self) -> Option<Vec<CoreGroup>> {
        let latest = self.host.core_ticks()?;
        let earlier = self.core_baseline.replace(latest.clone())?;
        // The number of cores does not change while the Mac is running.
        (earlier.len() == latest.len())
            .then(|| group_loads(&self.kinds, &loads_per_core(&earlier, &latest)))
    }
}

impl DetailSource for CpuDetails {
    fn collect(&mut self, process_limit: usize) -> Details {
        Details {
            temperature: self.thermometer.as_ref().and_then(Thermometer::read),
            summary: self.core_groups().map(Summary::CoreGroups),
            processes: Some(busiest(ProcessTable::read().by_cpu(), process_limit)),
        }
    }

    fn needs_two_samples(&self) -> bool {
        true
    }
}

/// The processes using the most CPU, in percent of one core as Activity Monitor shows it, and
/// the rest of the active ones added together. Idle processes are left out.
fn busiest(processes: &[Process], limit: usize) -> ProcessList {
    let active: Vec<&Process> = processes
        .iter()
        .filter(|process| process.cpu_percent > 0.0)
        .collect();
    let (top, rest) = active.split_at(limit.min(active.len()));
    ProcessList {
        top: top
            .iter()
            .map(|process| ProcessUsage {
                name: process.name.clone(),
                usage: Usage::Percent(process.cpu_percent),
            })
            .collect(),
        others: (!rest.is_empty()).then(|| OtherProcesses {
            count: rest.len(),
            usage: Usage::Percent(rest.iter().map(|process| process.cpu_percent).sum()),
        }),
    }
}

fn loads_per_core(earlier: &[CpuTicks], latest: &[CpuTicks]) -> Vec<f32> {
    earlier
        .iter()
        .zip(latest)
        .map(|(&before, &after)| busy_percent(before, after).unwrap_or(0.0))
        .collect()
}

/// Splits the per-core loads, which are in the system's core order, into one group per kind.
fn group_loads(kinds: &[CoreKind], loads: &[f32]) -> Vec<CoreGroup> {
    kinds
        .iter()
        .map(|kind| CoreGroup {
            name: kind.name.clone(),
            cores: loads
                .iter()
                .enumerate()
                .skip(kind.first)
                .take(kind.count)
                .map(|(index, &percent)| CoreLoad {
                    number: index + 1,
                    percent,
                })
                .collect(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ticks(user: u32, system: u32, idle: u32, nice: u32) -> CpuTicks {
        CpuTicks {
            user,
            system,
            idle,
            nice,
        }
    }

    fn levels(levels: &[(&str, usize)]) -> Vec<(String, usize)> {
        levels
            .iter()
            .map(|&(name, count)| (name.to_owned(), count))
            .collect()
    }

    #[test]
    fn busy_percent_is_the_share_of_ticks_not_idle() {
        let percent = busy_percent(ticks(100, 100, 1000, 0), ticks(120, 110, 1070, 0));
        assert_eq!(percent, Some(30.0));
    }

    #[test]
    fn busy_percent_survives_counter_wraparound() {
        let percent = busy_percent(ticks(u32::MAX - 4, 0, 0, 0), ticks(5, 0, 10, 0));
        assert_eq!(percent, Some(50.0));
    }

    #[test]
    fn busy_percent_is_unknown_when_no_time_passed() {
        assert_eq!(busy_percent(ticks(1, 2, 3, 4), ticks(1, 2, 3, 4)), None);
    }

    #[test]
    fn busy_percent_is_never_negative() {
        // Even nonsense input, with counters that went backwards, stays within 0 to 100.
        let percent = busy_percent(ticks(50, 50, 50, 50), ticks(10, 20, 30, 40)).unwrap();
        assert!((0.0..=100.0).contains(&percent), "{percent}");
    }

    #[test]
    fn loads_are_measured_core_by_core() {
        let earlier = [ticks(0, 0, 0, 0), ticks(10, 0, 90, 0), ticks(5, 5, 5, 5)];
        let latest = [
            ticks(25, 25, 50, 0),
            ticks(10, 0, 190, 0),
            ticks(5, 5, 5, 5),
        ];
        assert_eq!(loads_per_core(&earlier, &latest), vec![50.0, 0.0, 0.0]);
    }

    #[test]
    fn idle_processes_are_left_out_and_the_rest_beyond_the_limit_added_up() {
        let process = |pid: i32, cpu_percent: f64| Process {
            pid,
            cpu_percent,
            name: format!("process {pid}"),
        };
        let processes = [
            process(1, 90.0),
            process(2, 30.0),
            process(3, 2.5),
            process(4, 1.5),
            process(5, 0.0),
        ];

        let list = busiest(&processes, 2);

        let names: Vec<&str> = list.top.iter().map(|top| top.name.as_str()).collect();
        assert_eq!(names, ["process 1", "process 2"]);
        assert_eq!(
            list.others,
            Some(OtherProcesses {
                count: 2,
                usage: Usage::Percent(4.0)
            })
        );
        assert_eq!(busiest(&processes, 10).others, None);
    }

    #[test]
    fn the_fastest_kind_is_listed_first_but_numbered_last() {
        let kinds = arrange_kinds(&levels(&[("Super", 6), ("Performance", 12)]), 18);
        assert_eq!(
            kinds,
            vec![
                CoreKind {
                    name: "Super".to_owned(),
                    count: 6,
                    first: 12
                },
                CoreKind {
                    name: "Performance".to_owned(),
                    count: 12,
                    first: 0
                },
            ]
        );
    }

    #[test]
    fn cores_that_are_not_accounted_for_go_in_one_unnamed_kind() {
        let everything = vec![CoreKind {
            name: String::new(),
            count: 8,
            first: 0,
        }];
        assert_eq!(arrange_kinds(&[], 8), everything);
        assert_eq!(arrange_kinds(&levels(&[("Performance", 4)]), 8), everything);
        assert_eq!(
            arrange_kinds(&levels(&[("Performance", 8), ("Efficiency", 0)]), 8),
            everything
        );
    }

    #[test]
    fn loads_are_grouped_by_kind_and_keep_their_core_numbers() {
        let kinds = arrange_kinds(&levels(&[("Performance", 2), ("Efficiency", 3)]), 5);
        let groups = group_loads(&kinds, &[1.0, 2.0, 3.0, 40.0, 50.0]);

        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].name, "Performance");
        assert_eq!(
            groups[0].cores,
            vec![
                CoreLoad {
                    number: 4,
                    percent: 40.0
                },
                CoreLoad {
                    number: 5,
                    percent: 50.0
                },
            ]
        );
        let efficiency: Vec<usize> = groups[1].cores.iter().map(|core| core.number).collect();
        assert_eq!(efficiency, vec![1, 2, 3]);
    }

    #[test]
    fn this_mac_has_every_core_in_exactly_one_kind() {
        let core_count = thread::available_parallelism().map_or(1, usize::from);
        let kinds = core_kinds();
        assert_eq!(
            kinds.iter().map(|kind| kind.count).sum::<usize>(),
            core_count
        );

        let mut details = CpuDetails::new();
        assert_eq!(details.core_groups(), None, "needs a second sample");
        let groups = details.core_groups().expect("a second sample gives loads");
        let mut numbers: Vec<usize> = groups
            .iter()
            .flat_map(|group| group.cores.iter().map(|core| core.number))
            .collect();
        numbers.sort_unstable();
        assert_eq!(numbers, (1..=core_count).collect::<Vec<_>>());
    }
}
