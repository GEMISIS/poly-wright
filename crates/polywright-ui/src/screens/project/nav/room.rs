//! How the nav's height is shared: the files under a divider, and over
//! them the pages in three parts. The list that grows with the panels
//! scrolls in its own room; History, Inbox, Decisions and Agents keep
//! theirs, whole; the open files under them scroll in theirs.
//!
//! ```mermaid
//! flowchart TB
//!     list["Section label, Project start, panels, New panel (scrolls)"]
//!     tabs["History, Inbox, Decisions, Agents (always whole)"]
//!     open["Open files (scrolls)"]
//!     files["Files, under the divider"]
//!     list --> tabs --> open --> files
//! ```
//!
//! Every height is worked out from the metrics on the frame it is used,
//! so a panel just added never pushes the tabs under the files. When all
//! of it fits, each part is as tall as what it shows and they stack as one
//! list would.

use crate::theme::{control, shell, space};
use crate::widgets::{FILE_ROW, SECTION_HEADER};

/// The space between two rows of the nav.
pub(crate) const GAP: f32 = 2.0;

/// The space either side of the divider over the files.
pub(crate) const SPLIT_GAP: f32 = 6.0;

/// A row and the space after it.
const STEP: f32 = control::NAV_ROW + GAP;

/// The least the files keep unless folded: their header and three rows.
pub(crate) const FILES_LEAST: f32 = SECTION_HEADER + 3.0 * FILE_ROW;

/// The four tabs' part: the space and hairline over them, then the rows.
pub(crate) const TABS: f32 = GAP + space::S12 + 1.0 + GAP + space::S12 + 4.0 * STEP - GAP;

/// What the pages show, which sets how tall they need to be.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Lists {
    /// How tall the panel list's label is at the nav's width.
    pub(crate) label: f32,
    /// How tall the open files' label is at the nav's width.
    pub(crate) open_label: f32,
    /// How many panels there are.
    pub(crate) panels: usize,
    /// How many files the open-files group lists.
    pub(crate) open: usize,
}

/// How tall each part of the pages is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Heights {
    /// The list of panels.
    pub(crate) list: f32,
    /// The open files.
    pub(crate) open: f32,
}

impl Lists {
    /// The panel list with `rows` rows: the label, Project start, the
    /// panels and New panel being `panels + 2`.
    fn list(&self, rows: usize) -> f32 {
        space::S4 + self.label + GAP + space::S8 + rows as f32 * STEP - GAP
    }

    /// The open files with `rows` rows, nothing when there are none.
    fn open(&self, rows: usize) -> f32 {
        match self.open {
            0 => 0.0,
            _ => GAP + space::S12 + self.open_label + GAP + space::S8 + rows as f32 * STEP - GAP,
        }
    }

    /// How tall the panel list is in full.
    fn list_need(&self) -> f32 {
        self.list(self.panels + 2)
    }

    /// The least the panel list keeps: its label and two rows, or one
    /// when open files share the room.
    fn list_least(&self) -> f32 {
        self.list(if self.open == 0 { 2 } else { 1 })
    }

    /// How tall the open files are in full.
    fn open_need(&self) -> f32 {
        self.open(self.open)
    }

    /// The least the open files keep: their label and a row.
    fn open_least(&self) -> f32 {
        self.open(1)
    }

    /// How tall the pages need to be to show everything.
    pub(crate) fn need(&self) -> f32 {
        self.list_need() + TABS + self.open_need()
    }

    /// The least the pages keep: the tabs whole, and a little of each
    /// list.
    pub(crate) fn least(&self) -> f32 {
        self.list_least() + TABS + self.open_least()
    }

    /// Share `room` between the lists, the tabs keeping theirs. Each list
    /// gets its least, then what is left is shared evenly, each up to what
    /// it needs and what one does not need going to the other. Short of
    /// both leasts, the open files give way first, then the panel list,
    /// which shows at least its label and a row or nothing.
    pub(crate) fn share(&self, room: f32) -> Heights {
        let rest = (room - TABS).max(0.0);
        let (list_least, open_least) = (self.list_least(), self.open_least());
        if rest < list_least + open_least {
            let list = match rest >= self.list(1) {
                true => rest.min(self.list_need()),
                false => 0.0,
            };
            return Heights { list, open: 0.0 };
        }
        let spare = rest - list_least - open_least;
        let list_more = self.list_need() - list_least;
        let open_more = self.open_need() - open_least;
        let open_extra = (spare / 2.0).max(spare - list_more).min(open_more);
        let list_extra = (spare - open_extra).min(list_more);
        Heights {
            list: list_least + list_extra,
            open: open_least + open_extra,
        }
    }
}

/// The least and the most the files may be in a nav `height` tall, over
/// which the pages keep `pages`: at least their header and three rows
/// where that leaves the pages their room; where it does not, whole rows
/// given up down to their header alone; never more than the nav.
fn files_range(height: f32, pages: f32) -> (f32, f32) {
    let room = (height - 2.0 * SPLIT_GAP).max(0.0);
    let most = height - pages - 2.0 * SPLIT_GAP;
    if most >= FILES_LEAST {
        return (FILES_LEAST.min(room), most.min(room));
    }
    let rows = ((most - SECTION_HEADER) / FILE_ROW).floor().max(0.0);
    let files = (SECTION_HEADER + rows * FILE_ROW).min(room);
    (files, files)
}

/// How tall the files are in a nav `height` tall, under pages that need
/// `need` and keep at least `least`: their share of it, within
/// [`files_range`]; just their header while folded. At the share they
/// start with they give way to all the pages need; a share the user
/// dragged to stands while it leaves the pages their least.
pub(crate) fn files_height(
    height: f32,
    files: crate::prefs::FilesPrefs,
    need: f32,
    least: f32,
) -> f32 {
    if files.folded {
        return SECTION_HEADER.min((height - 2.0 * SPLIT_GAP).max(0.0));
    }
    let (fewest, most) = files_range(height, least);
    let most = match files.share == shell::FILES_SHARE {
        true => (height - need - 2.0 * SPLIT_GAP).clamp(fewest, most),
        false => most,
    };
    (height * files.share).clamp(fewest, most)
}

/// The share of a nav `height` tall a divider dragged to `share` is held
/// to: within the bounds the user may drag to and within the
/// [`files_range`] that leaves the pages, which keep at least `least`,
/// their room.
pub(crate) fn held_share(share: f32, height: f32, least: f32) -> f32 {
    let height = height.max(1.0);
    let (fewest, most) = files_range(height, least);
    share
        .clamp(shell::FILES_SHARE_MIN, shell::FILES_SHARE_MAX)
        .clamp(fewest / height, most / height)
}

#[cfg(test)]
mod tests;
