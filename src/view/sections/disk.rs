use std::fmt::Write as _;

use super::SectionView;
use crate::metrics::Reading;
use crate::view::text::write_labelled_percent;

/// Disk sizes use decimal gigabytes, as Finder does.
const GIGABYTE: f64 = 1e9;

pub struct DiskView;

impl SectionView for DiskView {
    fn write_bar_text(&self, text: &mut String, reading: &Reading) {
        let used = reading.disk.map(|disk| disk.used_percent());
        write_labelled_percent(text, "SSD", used);
    }

    fn write_popup_title(&self, text: &mut String, reading: &Reading) {
        text.push_str("Disk read/write per second, your processes only");
        if let Some(disk) = reading.disk {
            let free = disk.free as f64 / GIGABYTE;
            let total = disk.total as f64 / GIGABYTE;
            let _ = write!(text, " · {free:.0} of {total:.0} GB free");
        }
    }

    fn direction_marks(&self) -> (char, char) {
        ('R', 'W')
    }
}
