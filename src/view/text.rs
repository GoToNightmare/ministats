//! Fixed-width pieces of text shared by the sections. Fixed widths keep the menu bar items from
//! changing size, and the popup columns lined up, as the numbers change.

use std::fmt::Write as _;

use crate::metrics::{Temperature, Throughput, Usage};

const GIBIBYTE: f64 = (1u64 << 30) as f64;
const MEBIBYTE: f64 = (1u64 << 20) as f64;

/// Writes the label and a percentage in four more characters, from `  0%` to `100%`, such as
/// `CPU 12%`. `None` becomes `--`.
pub fn write_labelled_percent(text: &mut String, label: &str, percent: Option<f32>) {
    let _ = match percent {
        // Adding zero turns a negative zero into a plain one, which would otherwise print "-0".
        Some(percent) => write!(text, "{label}{:>3.0}%", percent.clamp(0.0, 100.0) + 0.0),
        None => write!(text, "{label} --%"),
    };
}

/// Writes a mark and a speed in six characters, such as `↓  0 KB`, `↓999 KB`, `↓1.2 MB`,
/// `↓ 12 MB` or `↓1.2 GB`. The width never depends on the number. `None` becomes `--`.
pub fn write_rate(text: &mut String, mark: char, bytes_per_second: Option<f64>) {
    text.push(mark);
    let Some(bytes_per_second) = bytes_per_second else {
        text.push_str("    --");
        return;
    };

    let (amount, unit) = scaled(bytes_per_second);
    // Megabytes and gigabytes below ten keep one decimal place, which still fits.
    let _ = if unit != 'K' && amount < 9.95 {
        write!(text, "{amount:.1} {unit}B")
    } else {
        write!(text, "{amount:>3.0} {unit}B")
    };
}

/// Picks the unit that keeps the number below a thousand once rounded: the amount in that
/// unit, and the unit's letter.
fn scaled(bytes_per_second: f64) -> (f64, char) {
    let kilobytes = bytes_per_second / 1e3;
    let megabytes = bytes_per_second / 1e6;
    if kilobytes.round() < 1000.0 {
        (kilobytes, 'K')
    } else if megabytes.round() < 1000.0 {
        (megabytes, 'M')
    } else {
        (bytes_per_second / 1e9, 'G')
    }
}

/// Writes both directions of traffic, such as `↓1.2 MB ↑ 30 KB`: fifteen characters.
pub fn write_throughput(text: &mut String, marks: (char, char), throughput: Option<Throughput>) {
    let inbound = throughput.map(|throughput| throughput.inbound);
    let outbound = throughput.map(|throughput| throughput.outbound);
    write_rate(text, marks.0, inbound);
    text.push(' ');
    write_rate(text, marks.1, outbound);
}

/// Writes an amount of memory in seven characters, such as ` 578 MB` or ` 1.2 GB`. The units
/// are the binary ones Activity Monitor uses.
pub fn write_memory(text: &mut String, bytes: u64) {
    let bytes = bytes as f64;
    let _ = if bytes < GIBIBYTE {
        write!(text, "{:>4.0} MB", bytes / MEBIBYTE)
    } else {
        write!(text, "{:>4.1} GB", bytes / GIBIBYTE)
    };
}

/// Writes one process's usage as a column: seven characters, or fifteen for traffic.
pub fn write_usage(text: &mut String, usage: Usage, direction_marks: (char, char)) {
    match usage {
        Usage::Percent(percent) => {
            let _ = write!(text, "{percent:>6.1}%");
        }
        Usage::Bytes(bytes) => write_memory(text, bytes),
        Usage::Throughput(throughput) => write_throughput(text, direction_marks, Some(throughput)),
    }
}

/// Writes how hot a part of the Mac is, such as `Temperature  65 °C average, 71 °C hottest`:
/// all of the part's sensors together, and the hottest one.
pub fn write_temperature(text: &mut String, temperature: Temperature) {
    let _ = write!(
        text,
        "Temperature  {:.0} °C average, {:.0} °C hottest",
        temperature.average, temperature.hottest
    );
}

/// At most `max_chars` characters of `text`, cut on a character boundary.
pub fn truncated(text: &str, max_chars: usize) -> &str {
    match text.char_indices().nth(max_chars) {
        Some((end, _)) => &text[..end],
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rate(bytes_per_second: f64) -> String {
        let mut text = String::new();
        write_rate(&mut text, '↓', Some(bytes_per_second));
        text
    }

    #[test]
    fn rates_are_always_six_characters_after_the_mark() {
        for bytes_per_second in [
            0.0,
            499.0,
            999_400.0,
            999_600.0,
            9_940_000.0,
            9_960_000.0,
            5e8,
            3e9,
            4e10,
        ] {
            assert_eq!(
                rate(bytes_per_second).chars().count(),
                7,
                "{bytes_per_second}"
            );
        }
    }

    #[test]
    fn rates_pick_the_right_unit() {
        assert_eq!(rate(0.0), "↓  0 KB");
        assert_eq!(rate(30_400.0), "↓ 30 KB");
        assert_eq!(rate(851_000.0), "↓851 KB");
        assert_eq!(rate(999_400.0), "↓999 KB");
        assert_eq!(rate(999_600.0), "↓1.0 MB");
        assert_eq!(rate(1_240_000.0), "↓1.2 MB");
        assert_eq!(rate(12_400_000.0), "↓ 12 MB");
        assert_eq!(rate(1_240_000_000.0), "↓1.2 GB");
    }

    #[test]
    fn a_missing_rate_is_two_dashes_at_the_same_width() {
        let mut text = String::new();
        write_rate(&mut text, '↑', None);
        assert_eq!(text, "↑    --");
    }

    #[test]
    fn labelled_percent_always_has_the_same_width() {
        let mut text = String::new();
        write_labelled_percent(&mut text, "CPU", Some(4.6));
        assert_eq!(text, "CPU  5%");
        text.clear();
        write_labelled_percent(&mut text, "CPU", Some(61.2));
        assert_eq!(text, "CPU 61%");
        text.clear();
        write_labelled_percent(&mut text, "CPU", Some(99.7));
        assert_eq!(text, "CPU100%");
        text.clear();
        write_labelled_percent(&mut text, "CPU", None);
        assert_eq!(text, "CPU --%");
        text.clear();
        write_labelled_percent(&mut text, "CPU", Some(-0.0));
        assert_eq!(text, "CPU  0%");
    }

    #[test]
    fn usage_columns_have_fixed_widths() {
        let width = |usage: Usage| {
            let mut text = String::new();
            write_usage(&mut text, usage, ('R', 'W'));
            text.chars().count()
        };
        assert_eq!(width(Usage::Percent(3.6)), 7);
        assert_eq!(width(Usage::Percent(243.9)), 7);
        assert_eq!(width(Usage::Bytes(578 << 20)), 7);
        assert_eq!(width(Usage::Bytes(3 << 30)), 7);
        let traffic = Throughput {
            inbound: 1_240_000.0,
            outbound: 300.0,
        };
        assert_eq!(width(Usage::Throughput(traffic)), 15);
    }

    #[test]
    fn memory_switches_to_gigabytes() {
        let mut text = String::new();
        write_memory(&mut text, 578 << 20);
        assert_eq!(text, " 578 MB");
        text.clear();
        write_memory(&mut text, (1 << 30) + (1 << 29));
        assert_eq!(text, " 1.5 GB");
    }

    #[test]
    fn a_temperature_is_whole_degrees() {
        let mut text = String::new();
        let temperature = Temperature {
            average: 64.6,
            hottest: 70.5,
        };
        write_temperature(&mut text, temperature);
        assert_eq!(text, "Temperature  65 °C average, 70 °C hottest");

        text.clear();
        let hot = Temperature {
            average: 99.6,
            hottest: 104.2,
        };
        write_temperature(&mut text, hot);
        assert_eq!(text, "Temperature  100 °C average, 104 °C hottest");
    }

    #[test]
    fn truncated_cuts_on_character_boundaries() {
        assert_eq!(truncated("Finder", 10), "Finder");
        assert_eq!(truncated("Finder Helper", 6), "Finder");
        assert_eq!(truncated("häagen", 2), "hä");
        assert_eq!(truncated("", 3), "");
    }
}
