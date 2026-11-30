//! How each section is written out: one module per section, mirroring [`crate::metrics`].

mod cpu;
mod disk;
mod gpu;
mod memory;
mod network;

use super::process_list::{MAX_LINES, write_process_list};
use super::text::write_temperature;
use crate::metrics::{Details, Kind, Reading};

/// The temperature line and the blank line after it.
const TEMPERATURE_LINES: usize = 2;

/// The text of one section.
pub trait SectionView: Sync {
    /// The text shown in the menu bar, such as `CPU 12%`. Its width does not change with the
    /// numbers.
    fn write_bar_text(&self, text: &mut String, reading: &Reading);

    /// The first line of the popup: what the list shows and how to read it, plus the section's
    /// totals where it has any.
    fn write_popup_title(&self, text: &mut String, reading: &Reading);

    /// Everything in the popup below its title. For most sections that is the list of top
    /// processes.
    fn write_details(&self, text: &mut String, details: &Details) {
        write_process_list(text, self.direction_marks(), details.processes.as_ref());
    }

    /// The most lines `write_details` can write. The popup is sized for this many.
    fn detail_line_limit(&self) -> usize {
        MAX_LINES
    }

    /// The marks put before the two directions of traffic in the process list.
    fn direction_marks(&self) -> (char, char) {
        ('↓', '↑')
    }
}

/// Writes how hot the section's part of the Mac is, and a blank line. Writes nothing on a Mac
/// that does not report it.
fn write_temperature_lines(text: &mut String, details: &Details) {
    if let Some(temperature) = details.temperature {
        write_temperature(text, temperature);
        text.push_str("\n\n");
    }
}

pub fn section_view(kind: Kind) -> &'static dyn SectionView {
    match kind {
        Kind::Cpu => &cpu::CpuView,
        Kind::Gpu => &gpu::GpuView,
        Kind::Memory => &memory::MemoryView,
        Kind::Disk => &disk::DiskView,
        Kind::Network => &network::NetworkView,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::Throughput;
    use crate::metrics::disk::DiskSpace;
    use crate::metrics::memory::MemoryUse;

    fn bar_text(kind: Kind, reading: &Reading) -> String {
        let mut text = String::new();
        section_view(kind).write_bar_text(&mut text, reading);
        text
    }

    fn popup_title(kind: Kind, reading: &Reading) -> String {
        let mut text = String::new();
        section_view(kind).write_popup_title(&mut text, reading);
        text
    }

    fn full_reading() -> Reading {
        Reading {
            cpu: Some(12.4),
            gpu: Some(3.0),
            memory: Some(MemoryUse {
                used: 16 << 30,
                total: 48 << 30,
            }),
            disk: Some(DiskSpace {
                free: 710_000_000_000,
                total: 995_000_000_000,
            }),
            network: Some(Throughput {
                inbound: 1_240_000.0,
                outbound: 30_000.0,
            }),
        }
    }

    #[test]
    fn bar_text_of_a_full_reading() {
        let reading = full_reading();
        assert_eq!(bar_text(Kind::Cpu, &reading), "CPU 12%");
        assert_eq!(bar_text(Kind::Gpu, &reading), "GPU  3%");
        assert_eq!(bar_text(Kind::Memory, &reading), "RAM 33%");
        assert_eq!(bar_text(Kind::Disk, &reading), "SSD 29%");
        assert_eq!(bar_text(Kind::Network, &reading), "↓1.2 MB ↑ 30 KB");
    }

    #[test]
    fn bar_text_keeps_its_width_when_readings_are_missing() {
        let full = full_reading();
        let empty = Reading::default();
        for kind in Kind::ALL {
            assert_eq!(
                bar_text(kind, &empty).chars().count(),
                bar_text(kind, &full).chars().count(),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn popup_titles_include_totals_where_known() {
        let reading = full_reading();
        assert_eq!(
            popup_title(Kind::Memory, &reading),
            "Memory by process · 16.0 of 48 GB used"
        );
        assert_eq!(
            popup_title(Kind::Memory, &Reading::default()),
            "Memory by process"
        );
        assert!(popup_title(Kind::Disk, &reading).ends_with("710 of 995 GB free"));
        assert!(popup_title(Kind::Cpu, &reading).starts_with("CPU by process"));
    }
}
