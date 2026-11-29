use super::SectionView;
use crate::metrics::Reading;
use crate::view::text::write_throughput;

pub struct NetworkView;

impl SectionView for NetworkView {
    fn write_bar_text(&self, text: &mut String, reading: &Reading) {
        write_throughput(text, self.direction_marks(), reading.network);
    }

    fn write_popup_title(&self, text: &mut String, _reading: &Reading) {
        text.push_str("Network down/up per second, Wi-Fi and Ethernet");
    }
}
