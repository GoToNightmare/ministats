//! One menu bar item: a section's text, and the popup that opens when it is clicked.

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSFont, NSMenu, NSMenuItem, NSStatusBar, NSStatusBarButton, NSStatusItem, NSTextField,
    NSVariableStatusItemLength, NSView, NSWindowOcclusionState,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, ns_string};

use super::menu_delegate::MenuDelegate;
use crate::metrics::{Details, Kind, Reading};
use crate::view::process_list::LINE_WIDTH;
use crate::view::sections::{SectionView, section_view};

/// Space between the edge of the popup and its details, matching where menu titles start.
const DETAILS_INSET: NSPoint = NSPoint { x: 14.0, y: 4.0 };

pub(super) struct Fonts {
    pub bar: Retained<NSFont>,
    pub popup: Retained<NSFont>,
}

pub(super) struct BarItem {
    pub kind: Kind,
    view: &'static dyn SectionView,
    /// Dropping the status item would remove it from the menu bar.
    _status_item: Retained<NSStatusItem>,
    button: Retained<NSStatusBarButton>,
    menu: Retained<NSMenu>,
    popup_title: Retained<NSMenuItem>,
    details: Retained<NSTextField>,
    /// The text the button shows now, to skip redrawing it when nothing changed.
    bar_text: String,
}

impl BarItem {
    /// Adds the item to the menu bar. `None` if macOS gives it no button to show text in.
    pub fn new(
        mtm: MainThreadMarker,
        kind: Kind,
        fonts: &Fonts,
        menu_delegate: &MenuDelegate,
    ) -> Option<Self> {
        // The text always has the same number of characters, in a fixed-width font, so the
        // item keeps its width as the numbers change and never moves its neighbours.
        let status_item =
            NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        let button = status_item.button(mtm)?;
        button.setFont(Some(&fonts.bar));

        let popup_title = NSMenuItem::new(mtm);
        let view = section_view(kind);
        let (details, details_container) =
            new_details_label(mtm, &fonts.popup, view.detail_line_limit());
        let list_item = NSMenuItem::new(mtm);
        list_item.setView(Some(&details_container));

        let menu = NSMenu::new(mtm);
        menu.setDelegate(Some(ProtocolObject::from_ref(menu_delegate)));
        // An item with no action is shown greyed out, which suits a title.
        menu.addItem(&popup_title);
        menu.addItem(&list_item);
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        menu.addItem(&new_quit_item(mtm));
        status_item.setMenu(Some(&menu));

        Some(BarItem {
            kind,
            view,
            _status_item: status_item,
            button,
            menu,
            popup_title,
            details,
            bar_text: String::new(),
        })
    }

    /// Shows a new reading in the menu bar. Redraws only if the text changed, because
    /// redrawing a menu bar item is by far the most expensive thing this app does.
    pub fn show_reading(&mut self, reading: &Reading, scratch: &mut String) {
        scratch.clear();
        self.view.write_bar_text(scratch, reading);
        if *scratch != self.bar_text {
            self.button.setTitle(&NSString::from_str(scratch));
            self.bar_text.clone_from(scratch);
        }
    }

    pub fn bar_text(&self) -> &str {
        &self.bar_text
    }

    pub fn owns_menu(&self, menu: &NSMenu) -> bool {
        std::ptr::eq::<NSMenu>(&*self.menu, menu)
    }

    /// Prepares the popup as it opens: its title, and details that are still being measured.
    pub fn prepare_popup(&self, reading: &Reading, scratch: &mut String) {
        scratch.clear();
        self.view.write_popup_title(scratch, reading);
        self.popup_title.setTitle(&NSString::from_str(scratch));
        self.show_details(&Details::default(), scratch);
    }

    /// Shows what was collected for the popup: for most sections, the list of top processes.
    pub fn show_details(&self, details: &Details, scratch: &mut String) {
        scratch.clear();
        self.view.write_details(scratch, details);
        self.details.setStringValue(&NSString::from_str(scratch));
    }

    /// Where the item sits and whether macOS is showing it, for the log. macOS silently hides
    /// items that do not fit beside the notch.
    pub fn describe_placement(&self) -> String {
        let Some(window) = self.button.window() else {
            return format!("{:?} item has no window", self.kind);
        };
        let frame = window.frame();
        let visible = window
            .occlusionState()
            .contains(NSWindowOcclusionState::Visible);
        let details = self.details.frame().size;
        format!(
            "{:?} item at x={:.0} width={:.0} visible={visible}, details {:.0}x{:.0}",
            self.kind, frame.origin.x, frame.size.width, details.width, details.height
        )
    }
}

/// The label that holds the popup's details, inside a container that gives it a margin. The
/// label is sized once for the most it can hold, so the popup never has to change size while
/// it is open.
fn new_details_label(
    mtm: MainThreadMarker,
    font: &NSFont,
    line_limit: usize,
) -> (Retained<NSTextField>, Retained<NSView>) {
    let widest_line = "M".repeat(LINE_WIDTH);
    let largest_text = vec![widest_line; line_limit].join("\n");

    let label = NSTextField::labelWithString(&NSString::from_str(&largest_text), mtm);
    label.setFont(Some(font));
    label.sizeToFit();
    label.setFrameOrigin(DETAILS_INSET);
    label.setStringValue(ns_string!(""));

    let label_size = label.frame().size;
    let container_size = NSSize::new(
        label_size.width + 2.0 * DETAILS_INSET.x,
        label_size.height + 2.0 * DETAILS_INSET.y,
    );
    let container_frame = NSRect::new(NSPoint::new(0.0, 0.0), container_size);
    let container = NSView::initWithFrame(NSView::alloc(mtm), container_frame);
    container.addSubview(&label);
    (label, container)
}

fn new_quit_item(mtm: MainThreadMarker) -> Retained<NSMenuItem> {
    // SAFETY: with no target, the action goes up the responder chain to the application,
    // which implements `terminate:`.
    unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            ns_string!("Quit MiniStats"),
            Some(sel!(terminate:)),
            ns_string!("q"),
        )
    }
}
