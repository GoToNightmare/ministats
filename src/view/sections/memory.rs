use std::fmt::Write as _;

use super::SectionView;
use crate::metrics::Reading;
use crate::view::text::write_labelled_percent;

const GIBIBYTE: f64 = (1u64 << 30) as f64;

pub struct MemoryView;

impl SectionView for MemoryView {
    fn write_bar_text(&self, text: &mut String, reading: &Reading) {
        let used = reading.memory.map(|memory| memory.used_percent());
        write_labelled_percent(text, "RAM", used);
    }

    fn write_popup_title(&self, text: &mut String, reading: &Reading) {
        text.push_str("Memory by process");
        if let Some(memory) = reading.memory {
            let used = memory.used as f64 / GIBIBYTE;
            let total = memory.total as f64 / GIBIBYTE;
            let _ = write!(text, " · {used:.1} of {total:.0} GB used");
        }
    }
}
