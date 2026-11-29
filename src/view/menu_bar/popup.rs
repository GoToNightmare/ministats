//! An open popup, and the background thread that collects what it shows.
//!
//! The details come from system tools that take a moment to run, so they are collected off the
//! main thread and handed back. The thread exists only while the popup is open.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use super::with_app;
use crate::ffi::dispatch::run_on_main;
use crate::metrics::{Details, Kind, detail_source};
use crate::view::process_list::MAX_ROWS;

/// A rate needs two samples. The second one follows the first this quickly, so the popup does
/// not wait a whole refresh interval for its first numbers.
const SECOND_SAMPLE_AFTER: Duration = Duration::from_secs(1);

/// A popup that is open right now. Dropping it stops the thread collecting its details.
pub(super) struct Popup {
    pub kind: Kind,
    session: u64,
    /// The thread waits on the other end and stops when this one is dropped.
    _stop: Sender<()>,
}

impl Popup {
    /// Starts collecting the details for `kind`, refreshed every `interval`. `session` tells
    /// this opening of a popup apart from earlier ones. `None` if the thread could not start.
    pub fn open(kind: Kind, session: u64, interval: Duration) -> Option<Self> {
        let (stop, stopped) = mpsc::channel();
        thread::Builder::new()
            .name(format!("{kind:?} details"))
            .spawn(move || collect_while_open(kind, session, interval, &stopped))
            .ok()?;
        Some(Popup {
            kind,
            session,
            _stop: stop,
        })
    }

    /// Whether details collected for `session` belong to this popup, rather than arriving late
    /// from one that has closed.
    pub fn is_session(&self, session: u64) -> bool {
        self.session == session
    }
}

fn collect_while_open(kind: Kind, session: u64, interval: Duration, stopped: &Receiver<()>) {
    let mut source = detail_source(kind);
    let mut wait = if source.needs_two_samples() {
        SECOND_SAMPLE_AFTER.min(interval)
    } else {
        interval
    };
    loop {
        let details = Details::collect(source.as_mut(), MAX_ROWS);
        run_on_main(move || with_app(|app| app.show_details(session, &details)));
        match stopped.recv_timeout(wait) {
            Err(RecvTimeoutError::Timeout) => wait = interval,
            // The popup closed.
            _ => return,
        }
    }
}
