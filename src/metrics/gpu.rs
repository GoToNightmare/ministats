//! GPU: how busy it is, how hot it is, and which processes are using it.
//!
//! The load comes from what the graphics driver publishes in the IOKit registry: the device's
//! utilisation, and the GPU time used so far by each app's connection to it.

use std::collections::HashMap;

use super::processes::ProcessTable;
use super::rates::{ProcessRates, Totals};
use super::temperature::{Part, Thermometer};
use super::{DetailSource, Details, Usage};
use crate::ffi::core_foundation::CfOwned;
use crate::ffi::iokit;

/// GPU time is counted in nanoseconds, so this many nanoseconds per second is one percent.
const NANOSECONDS_PER_SECOND_PER_PERCENT: f64 = 1e7;
/// Processes using less than this share of the GPU are left out of the list.
const MIN_LISTED_PERCENT: f64 = 0.05;

struct Keys {
    statistics: CfOwned,
    device_utilization: CfOwned,
    gpu_activity: CfOwned,
}

impl Keys {
    fn new() -> Option<Self> {
        Some(Keys {
            statistics: CfOwned::string(c"PerformanceStatistics")?,
            device_utilization: CfOwned::string(c"Device Utilization %")?,
            gpu_activity: CfOwned::string(c"GPU Activity(%)")?,
        })
    }
}

/// Reads the GPU's utilisation from the graphics driver.
pub struct GpuMeter {
    keys: Option<Keys>,
}

impl GpuMeter {
    pub fn new() -> Self {
        GpuMeter { keys: Keys::new() }
    }

    /// Percent utilisation of the busiest GPU.
    pub fn read(&self) -> Option<f32> {
        let keys = self.keys.as_ref()?;
        iokit::services_of_class(c"IOAccelerator")
            .filter_map(|accelerator| {
                let statistics = accelerator.property(&keys.statistics)?;
                let statistics = statistics.value();
                statistics
                    .dictionary_get(&keys.device_utilization)
                    .or_else(|| statistics.dictionary_get(&keys.gpu_activity))?
                    .as_i64()
            })
            .max()
            .map(|utilization| utilization.clamp(0, 100) as f32)
    }
}

/// What the GPU popup shows: how hot the GPU is, and the processes using the most GPU time, as
/// a percentage of the time that passed.
pub struct GpuDetails {
    rates: ProcessRates,
    /// `None` on a Mac without GPU temperature sensors.
    thermometer: Option<Thermometer>,
}

impl GpuDetails {
    pub fn new() -> Self {
        GpuDetails {
            rates: ProcessRates::default(),
            thermometer: Thermometer::new(Part::Gpu),
        }
    }
}

impl DetailSource for GpuDetails {
    fn collect(&mut self, process_limit: usize) -> Details {
        let minimum = MIN_LISTED_PERCENT * NANOSECONDS_PER_SECOND_PER_PERCENT;
        let ranked = self.rates.advance(read_gpu_time(), minimum, process_limit);
        let processes = ranked.map(|ranked| {
            ranked.into_process_list(&ProcessTable::read(), |rate| {
                Usage::Percent(rate.inbound / NANOSECONDS_PER_SECOND_PER_PERCENT)
            })
        });
        Details {
            temperature: self.thermometer.as_ref().and_then(Thermometer::read),
            summary: None,
            processes,
        }
    }

    fn needs_two_samples(&self) -> bool {
        true
    }
}

/// GPU time used so far by each process, in nanoseconds.
fn read_gpu_time() -> HashMap<i32, Totals> {
    let mut totals: HashMap<i32, Totals> = HashMap::new();
    let (Some(creator_key), Some(usage_key), Some(time_key)) = (
        CfOwned::string(c"IOUserClientCreator"),
        CfOwned::string(c"AppUsage"),
        CfOwned::string(c"accumulatedGPUTime"),
    ) else {
        return totals;
    };

    for accelerator in iokit::services_of_class(c"IOAccelerator") {
        // Each child is one app's connection to the GPU. An app can hold several.
        for connection in accelerator.children() {
            let creator = connection
                .property(&creator_key)
                .and_then(|creator| creator.value().as_string());
            let Some(pid) = creator.as_deref().and_then(parse_creator_pid) else {
                continue;
            };
            let Some(usage) = connection.property(&usage_key) else {
                continue;
            };
            let nanoseconds: u64 = usage
                .value()
                .array_items()
                .filter_map(|entry| entry.dictionary_get(&time_key)?.as_i64())
                .map(|time| u64::try_from(time).unwrap_or(0))
                .sum();
            totals.entry(pid).or_default().inbound += nanoseconds;
        }
    }
    totals
}

/// The creator of a connection reads like `pid 418, WindowServer`.
fn parse_creator_pid(creator: &str) -> Option<i32> {
    let (pid, _name) = creator.strip_prefix("pid ")?.split_once(',')?;
    pid.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_pid_of_a_connection_creator() {
        assert_eq!(parse_creator_pid("pid 418, WindowServer"), Some(418));
        assert_eq!(
            parse_creator_pid("pid 35358, Example Helper (R"),
            Some(35358)
        );
    }

    #[test]
    fn rejects_creators_in_another_format() {
        assert_eq!(parse_creator_pid("WindowServer"), None);
        assert_eq!(parse_creator_pid("pid 418"), None);
        assert_eq!(parse_creator_pid("pid x, y"), None);
    }
}
