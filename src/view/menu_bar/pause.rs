//! Pausing while nobody can see the menu bar: the screen is locked, the display is asleep or
//! the Mac is going to sleep. While paused the app runs no timer at all, so it never wakes up.

use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2_app_kit::{
    NSWorkspace, NSWorkspaceDidWakeNotification, NSWorkspaceScreensDidSleepNotification,
    NSWorkspaceScreensDidWakeNotification, NSWorkspaceWillSleepNotification,
};
use objc2_foundation::{
    NSDistributedNotificationCenter, NSNotification, NSNotificationCenter, NSNotificationName,
    NSOperationQueue, ns_string,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PauseReason {
    ScreenLocked = 1,
    DisplayAsleep = 2,
    SystemAsleep = 4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PauseEvent {
    Began(PauseReason),
    Ended(PauseReason),
    /// The user unlocked the screen, so the display and the Mac are awake too. Ending every
    /// reason here means a missed wake notification cannot leave the app paused.
    Unlocked,
}

/// The reasons to stay paused that hold right now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct PauseReasons(u8);

impl PauseReasons {
    pub fn apply(&mut self, event: PauseEvent) {
        match event {
            PauseEvent::Began(reason) => self.0 |= reason as u8,
            PauseEvent::Ended(reason) => self.0 &= !(reason as u8),
            PauseEvent::Unlocked => self.0 = 0,
        }
    }

    pub fn any(self) -> bool {
        self.0 != 0
    }
}

/// Keeps a notification observer registered for as long as it is held.
pub(super) type Observer = Retained<ProtocolObject<dyn NSObjectProtocol>>;

/// Calls `on_event`, on the main thread, whenever a reason to pause begins or ends.
pub(super) fn observe(on_event: fn(PauseEvent)) -> Vec<Observer> {
    use PauseEvent::{Began, Ended, Unlocked};
    use PauseReason::{DisplayAsleep, ScreenLocked, SystemAsleep};

    let workspace = NSWorkspace::sharedWorkspace().notificationCenter();
    // The lock screen has no public notification; these are the names the login window posts.
    let distributed = NSDistributedNotificationCenter::defaultCenter();
    let locked = ns_string!("com.apple.screenIsLocked");
    let unlocked = ns_string!("com.apple.screenIsUnlocked");

    // SAFETY: the notification names are constants exported by AppKit.
    let (displays_slept, displays_woke, will_sleep, did_wake) = unsafe {
        (
            NSWorkspaceScreensDidSleepNotification,
            NSWorkspaceScreensDidWakeNotification,
            NSWorkspaceWillSleepNotification,
            NSWorkspaceDidWakeNotification,
        )
    };

    vec![
        add_observer(&distributed, locked, on_event, Began(ScreenLocked)),
        add_observer(&distributed, unlocked, on_event, Unlocked),
        add_observer(&workspace, displays_slept, on_event, Began(DisplayAsleep)),
        add_observer(&workspace, displays_woke, on_event, Ended(DisplayAsleep)),
        add_observer(&workspace, will_sleep, on_event, Began(SystemAsleep)),
        add_observer(&workspace, did_wake, on_event, Ended(SystemAsleep)),
    ]
}

fn add_observer(
    center: &NSNotificationCenter,
    name: &NSNotificationName,
    on_event: fn(PauseEvent),
    event: PauseEvent,
) -> Observer {
    let block = RcBlock::new(move |_notification: NonNull<NSNotification>| on_event(event));
    // SAFETY: the block takes the one argument a notification observer is given. Asking for
    // the main queue means it runs on the main thread, whichever thread posts.
    unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(name),
            None,
            Some(&NSOperationQueue::mainQueue()),
            &block,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::PauseEvent::{Began, Ended, Unlocked};
    use super::PauseReason::{DisplayAsleep, ScreenLocked, SystemAsleep};
    use super::*;

    #[test]
    fn stays_paused_until_every_reason_has_ended() {
        let mut reasons = PauseReasons::default();
        assert!(!reasons.any());

        reasons.apply(Began(DisplayAsleep));
        reasons.apply(Began(ScreenLocked));
        assert!(reasons.any());

        reasons.apply(Ended(DisplayAsleep));
        assert!(reasons.any(), "still locked");

        reasons.apply(Ended(ScreenLocked));
        assert!(!reasons.any());
    }

    #[test]
    fn unlocking_ends_every_reason() {
        let mut reasons = PauseReasons::default();
        reasons.apply(Began(SystemAsleep));
        reasons.apply(Began(DisplayAsleep));
        reasons.apply(Began(ScreenLocked));

        reasons.apply(Unlocked);

        assert!(!reasons.any());
    }

    #[test]
    fn a_repeated_or_unmatched_event_changes_nothing() {
        let mut reasons = PauseReasons::default();
        reasons.apply(Ended(SystemAsleep));
        assert!(!reasons.any());

        reasons.apply(Began(ScreenLocked));
        reasons.apply(Began(ScreenLocked));
        reasons.apply(Ended(ScreenLocked));
        assert!(!reasons.any());
    }
}
