//! The menu bar: one item per section, each opening a popup with its top processes.
//!
//! Everything here runs on the main thread, driven by AppKit: a timer refreshes the items, a
//! menu delegate reports popups opening and closing, and notifications pause it all while the
//! Mac is locked or asleep.

mod bar_item;
mod menu_delegate;
mod pause;
mod popup;

use std::cell::RefCell;
use std::fmt;
use std::io::Write as _;
use std::ptr::NonNull;
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSFont, NSFontWeightRegular, NSMenu,
};
use objc2_foundation::{NSDate, NSRunLoop, NSRunLoopCommonModes, NSTimer};

use self::bar_item::{BarItem, Fonts};
use self::menu_delegate::MenuDelegate;
use self::pause::{Observer, PauseEvent, PauseReasons};
use self::popup::Popup;
use crate::metrics::{Details, Kind, Reading, Sampler};

/// Five items have to fit beside the notch of a MacBook, and macOS adds a margin to each, so
/// the text is a little smaller than the menu bar's usual size.
const BAR_FONT_SIZE: f64 = 11.0;
const POPUP_FONT_SIZE: f64 = 12.0;
/// CPU and network are rates, so their first numbers need a second sample. It follows this
/// soon after starting or resuming, rather than a whole interval later.
const FIRST_REFRESH_AFTER: Duration = Duration::from_secs(1);
/// How far macOS may shift a refresh to line it up with other wake-ups, as a share of the
/// interval. This saves energy.
const TIMER_TOLERANCE: f64 = 0.1;

pub struct Options {
    /// Time between refreshes, of the menu bar and of an open popup.
    pub interval: Duration,
    /// Print every refresh and popup event to the terminal.
    pub log: bool,
}

thread_local! {
    /// The running app. Only the main thread has one: every AppKit callback arrives there.
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Runs `action` on the app's state. Does nothing off the main thread, before the app has
/// started, or if the state is already in use further up the call stack.
fn with_app(action: impl FnOnce(&mut App)) {
    let _ = APP.try_with(|cell| {
        if let Ok(mut app) = cell.try_borrow_mut()
            && let Some(app) = app.as_mut()
        {
            action(app);
        }
    });
}

/// Shows the menu bar items and runs until the user quits.
pub fn run(options: Options) {
    let Some(mtm) = MainThreadMarker::new() else {
        eprintln!("ministats must be started on the main thread");
        return;
    };
    let application = NSApplication::sharedApplication(mtm);
    // No Dock icon and no app menu: only the menu bar items.
    application.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    let Some(mut app) = App::new(mtm, options) else {
        eprintln!("ministats could not add its items to the menu bar");
        return;
    };
    app.refresh();
    app.start_timer(FIRST_REFRESH_AFTER);
    APP.with(|cell| cell.replace(Some(app)));

    application.run();
}

struct App {
    sampler: Sampler,
    interval: Duration,
    /// In menu bar order, left to right.
    items: Vec<BarItem>,
    /// The latest reading, for the title of a popup as it opens.
    reading: Reading,
    /// `None` while paused.
    timer: Option<Retained<NSTimer>>,
    pause_reasons: PauseReasons,
    popup: Option<Popup>,
    popups_opened: u64,
    /// Where each item was when the log last reported it, to report only changes.
    logged_placements: Vec<String>,
    /// When logging started, if it is on.
    logging_since: Option<Instant>,
    /// Reused for every piece of text, so a refresh allocates almost nothing.
    scratch: String,
    /// These two are only held: the menus and the notification centres do not keep them alive.
    _menu_delegate: Retained<MenuDelegate>,
    _pause_observers: Vec<Observer>,
}

impl App {
    fn new(mtm: MainThreadMarker, options: Options) -> Option<Self> {
        // SAFETY: the weight is a constant exported by AppKit.
        let weight = unsafe { NSFontWeightRegular };
        // Fixed-width fonts keep the items the same width, and the popup columns lined up, as
        // the numbers change.
        let fonts = Fonts {
            bar: NSFont::monospacedSystemFontOfSize_weight(BAR_FONT_SIZE, weight),
            popup: NSFont::monospacedSystemFontOfSize_weight(POPUP_FONT_SIZE, weight),
        };
        let menu_delegate = MenuDelegate::new(mtm);

        // macOS puts each new item to the left of the ones before it, so they are created
        // from right to left.
        let mut items: Vec<BarItem> = Kind::ALL
            .iter()
            .rev()
            .filter_map(|&kind| BarItem::new(mtm, kind, &fonts, &menu_delegate))
            .collect();
        items.reverse();
        if items.is_empty() {
            return None;
        }

        Some(App {
            sampler: Sampler::new(),
            interval: options.interval,
            items,
            reading: Reading::default(),
            timer: None,
            pause_reasons: PauseReasons::default(),
            popup: None,
            popups_opened: 0,
            logged_placements: Vec::new(),
            logging_since: options.log.then(Instant::now),
            scratch: String::new(),
            _menu_delegate: menu_delegate,
            _pause_observers: pause::observe(|event| with_app(|app| app.pause_event(event))),
        })
    }

    /// Takes a reading and shows it in the menu bar.
    fn refresh(&mut self) {
        self.reading = self.sampler.sample();
        for item in &mut self.items {
            item.show_reading(&self.reading, &mut self.scratch);
        }
        if self.logging_since.is_some() {
            self.log_refresh();
        }
    }

    /// Logs the text in the menu bar, and where each item sits whenever that changes. macOS
    /// places the items a moment after they are created, and may hide or show them later.
    fn log_refresh(&mut self) {
        let bar: Vec<&str> = self.items.iter().map(BarItem::bar_text).collect();
        self.log(format_args!("{}", bar.join(" ")));

        let placements: Vec<String> = self.items.iter().map(BarItem::describe_placement).collect();
        for (index, placement) in placements.iter().enumerate() {
            if self.logged_placements.get(index) != Some(placement) {
                self.log(format_args!("{placement}"));
            }
        }
        self.logged_placements = placements;
    }

    /// Starts refreshing every interval, with the first refresh after `first_refresh_after`.
    fn start_timer(&mut self, first_refresh_after: Duration) {
        self.stop_timer();
        let interval = self.interval.as_secs_f64();
        let on_fire = RcBlock::new(|_timer: NonNull<NSTimer>| with_app(App::refresh));
        // SAFETY: the block takes the one argument a timer passes it.
        let timer =
            unsafe { NSTimer::timerWithTimeInterval_repeats_block(interval, true, &on_fire) };
        timer.setTolerance(interval * TIMER_TOLERANCE);
        timer.setFireDate(&NSDate::dateWithTimeIntervalSinceNow(
            first_refresh_after.as_secs_f64(),
        ));
        // The common modes include the one a menu runs in, so the bar keeps refreshing while a
        // popup is open.
        // SAFETY: the mode is a constant exported by Foundation, and this is the main thread
        // adding a timer to its own run loop.
        unsafe { NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes) };
        self.timer = Some(timer);
    }

    fn stop_timer(&mut self) {
        if let Some(timer) = self.timer.take() {
            timer.invalidate();
        }
    }

    /// Stops everything when the first reason to pause begins, and starts again when the last
    /// one ends.
    fn pause_event(&mut self, event: PauseEvent) {
        let was_paused = self.pause_reasons.any();
        self.pause_reasons.apply(event);
        let is_paused = self.pause_reasons.any();
        // Every event is logged, not only the ones that change the state, so the log shows
        // which notifications arrive.
        let state = if is_paused { "paused" } else { "running" };
        self.log(format_args!("{event:?}: {state}"));

        match (was_paused, is_paused) {
            (false, true) => {
                self.stop_timer();
                self.popup = None;
            }
            (true, false) => {
                self.sampler.restart_rates();
                self.start_timer(FIRST_REFRESH_AFTER);
            }
            _ => {}
        }
    }

    /// A popup is opening: start collecting its list.
    fn popup_opened(&mut self, menu: &NSMenu) {
        let Some(item) = self.items.iter().find(|item| item.owns_menu(menu)) else {
            return;
        };
        let kind = item.kind;
        item.prepare_popup(&self.reading, &mut self.scratch);
        self.popups_opened += 1;
        // Replacing an open popup stops its list.
        self.popup = Popup::open(kind, self.popups_opened, self.interval);
        self.log(format_args!("popup {kind:?} opened"));
    }

    /// A popup closed: stop collecting its list.
    fn popup_closed(&mut self, menu: &NSMenu) {
        let Some(kind) = self
            .items
            .iter()
            .find(|item| item.owns_menu(menu))
            .map(|item| item.kind)
        else {
            return;
        };
        if self.popup.as_ref().is_some_and(|popup| popup.kind == kind) {
            self.popup = None;
            self.log(format_args!("popup {kind:?} closed"));
        }
    }

    /// Details arrived from the background thread. `session` is the popup they were collected
    /// for; details that arrive after their popup closed are dropped.
    fn show_details(&mut self, session: u64, details: &Details) {
        let Some(kind) = self
            .popup
            .as_ref()
            .filter(|popup| popup.is_session(session))
            .map(|popup| popup.kind)
        else {
            return;
        };
        let Some(item) = self.items.iter().find(|item| item.kind == kind) else {
            return;
        };
        item.show_details(details, &mut self.scratch);

        if self.logging_since.is_some() {
            let lines = self.scratch.lines().count();
            let first_line = self.scratch.lines().next().unwrap_or_default();
            self.log(format_args!(
                "popup {kind:?} details: {lines} lines, first: {first_line}"
            ));
        }
    }

    fn log(&self, message: fmt::Arguments) {
        if let Some(since) = self.logging_since {
            let seconds = since.elapsed().as_secs_f64();
            // A closed terminal must not take the app down, so a failed write is ignored.
            let _ = writeln!(std::io::stdout(), "[{seconds:8.2}] {message}");
        }
    }
}
