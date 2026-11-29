use super::SectionView;
use crate::metrics::Reading;
use crate::view::text::write_labelled_percent;

pub struct GpuView;

impl SectionView for GpuView {
    fn write_bar_text(&self, text: &mut String, reading: &Reading) {
        write_labelled_percent(text, "GPU", reading.gpu);
    }

    fn write_popup_title(&self, text: &mut String, _reading: &Reading) {
        text.push_str("GPU by process");
    }
}
