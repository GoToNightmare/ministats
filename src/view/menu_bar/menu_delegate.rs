//! Tells the app when a popup opens and closes, which is what starts and stops its list.

use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSMenu, NSMenuDelegate};

use super::with_app;

define_class!(
    // SAFETY:
    // - The superclass `NSObject` has no subclassing requirements.
    // - `MenuDelegate` does not implement `Drop`.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    pub(super) struct MenuDelegate;

    // SAFETY: `NSObjectProtocol` has no safety requirements.
    unsafe impl NSObjectProtocol for MenuDelegate {}

    // SAFETY: `NSMenuDelegate` has no safety requirements, and the method signatures match
    // the protocol's.
    unsafe impl NSMenuDelegate for MenuDelegate {
        #[unsafe(method(menuWillOpen:))]
        fn menu_will_open(&self, menu: &NSMenu) {
            with_app(|app| app.popup_opened(menu));
        }

        #[unsafe(method(menuDidClose:))]
        fn menu_did_close(&self, menu: &NSMenu) {
            with_app(|app| app.popup_closed(menu));
        }
    }
);

impl MenuDelegate {
    pub(super) fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: the signature of `NSObject`'s `init` method is correct.
        unsafe { msg_send![super(this), init] }
    }
}
