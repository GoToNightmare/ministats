//! Temperature: how hot the CPU and the GPU are.
//!
//! The readings come from the sensors of the System Management Controller, which names each
//! one by four characters. The names differ from chip to chip, so there is no list of them
//! here: every sensor is used whose name starts the way Apple starts the names of its CPU or
//! GPU sensors.

use std::ops::RangeInclusive;
use std::sync::OnceLock;

use crate::ffi::smc::{Key, Smc};

/// Degrees Celsius a working sensor can report. A sensor that is switched off, or not fitted,
/// reports zero or nonsense.
const PLAUSIBLE: RangeInclusive<f32> = 1.0..=150.0;

/// A part of the Mac that has temperature sensors of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Cpu,
    Gpu,
}

/// How hot a part is, in degrees Celsius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Temperature {
    /// The average of all the part's sensors.
    pub average: f32,
    /// The hottest of them.
    pub hottest: f32,
}

/// The sensors of each part.
#[derive(Default)]
struct Sensors {
    cpu: Vec<Key>,
    gpu: Vec<Key>,
}

/// Which sensors a Mac has never changes, and finding them means asking the controller about
/// thousands of values, so it is done once: the first time a temperature is wanted.
static SENSORS: OnceLock<Sensors> = OnceLock::new();

impl Sensors {
    fn find(smc: &Smc) -> Self {
        let mut sensors = Sensors::default();
        for key in smc.keys() {
            let Some(part) = part_of(key.name()) else {
                continue;
            };
            // A name alone is not enough: on Intel Macs some of these names are other things,
            // stored another way.
            if !smc.holds_float(key) {
                continue;
            }
            match part {
                Part::Cpu => sensors.cpu.push(key),
                Part::Gpu => sensors.gpu.push(key),
            }
        }
        sensors
    }
}

/// The part a sensor belongs to, going by its name: on Apple's chips `Tp` and `Te` start the
/// names of the CPU's sensors and `Tg` those of the GPU's.
fn part_of(name: [u8; 4]) -> Option<Part> {
    match name {
        [b'T', b'p' | b'e', ..] => Some(Part::Cpu),
        [b'T', b'g', ..] => Some(Part::Gpu),
        _ => None,
    }
}

/// Reads the temperature of one part. Holds a connection to the controller for as long as it
/// lives.
pub struct Thermometer {
    smc: Smc,
    sensors: &'static [Key],
}

impl Thermometer {
    /// `None` if this Mac has no sensors for the part, or none that this code can find.
    pub fn new(part: Part) -> Option<Self> {
        let smc = Smc::open()?;
        let sensors = SENSORS.get_or_init(|| Sensors::find(&smc));
        let sensors = match part {
            Part::Cpu => sensors.cpu.as_slice(),
            Part::Gpu => sensors.gpu.as_slice(),
        };
        (!sensors.is_empty()).then_some(Thermometer { smc, sensors })
    }

    /// `None` if no sensor gave a plausible reading.
    pub fn read(&self) -> Option<Temperature> {
        let readings = self
            .sensors
            .iter()
            .filter_map(|&sensor| self.smc.read_float(sensor));
        summarise(readings)
    }
}

/// The average and the hottest of the plausible readings. `None` if there are none.
fn summarise(readings: impl Iterator<Item = f32>) -> Option<Temperature> {
    let mut count = 0u32;
    let mut sum = 0.0f32;
    let mut hottest = f32::MIN;
    for reading in readings.filter(|reading| PLAUSIBLE.contains(reading)) {
        count += 1;
        sum += reading;
        hottest = hottest.max(reading);
    }
    (count > 0).then(|| Temperature {
        average: sum / count as f32,
        hottest,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensors_are_told_apart_by_how_their_names_start() {
        assert_eq!(part_of(*b"Tp0C"), Some(Part::Cpu));
        assert_eq!(part_of(*b"Te05"), Some(Part::Cpu));
        assert_eq!(part_of(*b"Tg0j"), Some(Part::Gpu));
        // The battery, the SSD and a fan are none of this code's business.
        assert_eq!(part_of(*b"TB0T"), None);
        assert_eq!(part_of(*b"TH0x"), None);
        assert_eq!(part_of(*b"F0Ac"), None);
        // Capital letters are other sensors.
        assert_eq!(part_of(*b"TG0P"), None);
    }

    #[test]
    fn a_temperature_is_the_average_and_the_hottest_reading() {
        let temperature = summarise([60.0, 70.0, 65.0].into_iter());
        assert_eq!(
            temperature,
            Some(Temperature {
                average: 65.0,
                hottest: 70.0
            })
        );
    }

    #[test]
    fn sensors_that_are_off_or_talking_nonsense_are_left_out() {
        let readings = [0.0, 64.0, -9202.86, 66.0, f32::NAN, 400.0];
        assert_eq!(
            summarise(readings.into_iter()),
            Some(Temperature {
                average: 65.0,
                hottest: 66.0
            })
        );
    }

    #[test]
    fn no_plausible_reading_means_no_temperature() {
        assert_eq!(summarise(std::iter::empty()), None);
        assert_eq!(summarise([0.0, f32::NAN].into_iter()), None);
    }

    // Not every Mac has sensors this code can find; where it does, they must make sense.
    #[test]
    fn this_macs_temperatures_are_plausible_where_it_has_sensors() {
        for part in [Part::Cpu, Part::Gpu] {
            let Some(temperature) = Thermometer::new(part).and_then(|meter| meter.read()) else {
                continue;
            };
            assert!(PLAUSIBLE.contains(&temperature.average), "{part:?}");
            assert!(PLAUSIBLE.contains(&temperature.hottest), "{part:?}");
            assert!(temperature.hottest >= temperature.average, "{part:?}");
        }
    }
}
