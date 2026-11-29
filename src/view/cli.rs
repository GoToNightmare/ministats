//! The terminal: one reading, or one popup's contents, printed and done.

use std::thread;
use std::time::Duration;

use super::process_list::MAX_ROWS;
use super::sections::section_view;
use crate::metrics::{Details, Kind, Reading, Sampler, detail_source};

/// Rates need two samples; this is the pause between them.
const RATE_WINDOW: Duration = Duration::from_secs(1);

/// Prints the menu bar line, then the popup titles, for one reading.
pub fn print_reading() {
    let mut sampler = Sampler::new();
    thread::sleep(RATE_WINDOW);
    let reading = sampler.sample();

    println!("{}", bar_line(&reading));
    for kind in Kind::ALL {
        let mut title = String::new();
        section_view(kind).write_popup_title(&mut title, &reading);
        println!("{title}");
    }
}

/// Prints what the popup of one section shows.
pub fn print_details(kind: Kind) {
    let mut source = detail_source(kind);
    let mut details = Details::collect(source.as_mut(), MAX_ROWS);
    if source.needs_two_samples() {
        thread::sleep(RATE_WINDOW);
        details = Details::collect(source.as_mut(), MAX_ROWS);
    }

    let section = section_view(kind);
    let mut text = String::new();
    section.write_popup_title(&mut text, &Reading::default());
    text.push('\n');
    section.write_details(&mut text, &details);
    println!("{text}");
}

/// All five sections as one line, the way they sit side by side in the menu bar.
fn bar_line(reading: &Reading) -> String {
    let mut line = String::new();
    for kind in Kind::ALL {
        if !line.is_empty() {
            line.push(' ');
        }
        section_view(kind).write_bar_text(&mut line, reading);
    }
    line
}
