use super::SectionView;
use crate::metrics::Reading;
use crate::view::text::{RateStyle, write_throughput};

pub struct NetworkView;

impl SectionView for NetworkView {
    fn write_bar_text(&self, text: &mut String, reading: &Reading) {
        // The menu bar is short of room, so the units are single letters here.
        write_throughput(
            text,
            self.direction_marks(),
            reading.network,
            RateStyle::Compact,
        );
    }

    fn write_popup_title(&self, text: &mut String, _reading: &Reading) {
        text.push_str("Network down/up per second, Wi-Fi and Ethernet");
    }
}
