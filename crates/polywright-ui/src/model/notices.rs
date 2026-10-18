//! Notices from the worker that belong to no conversation, such as why
//! changes could not be applied.

use polywright_audio::Cue;
use polywright_core::worker::NoticeLevel;

use crate::widgets::Feedback;

/// The most notices shown at once; older ones drop off.
pub(crate) const MAX_NOTICES: usize = 4;

/// One notice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Notice {
    /// Its id, for dismissing it.
    pub(crate) id: u64,
    /// How prominent it is.
    pub(crate) level: NoticeLevel,
    /// What it says.
    pub(crate) text: String,
}

/// The notices on show, oldest first.
#[derive(Debug, Default)]
pub(crate) struct Notices {
    items: Vec<Notice>,
    next: u64,
}

impl Notices {
    /// The notices on show, oldest first.
    pub(crate) fn items(&self) -> &[Notice] {
        &self.items
    }

    /// Show a notice; an error sounds.
    pub(crate) fn push(&mut self, level: NoticeLevel, text: String, feedback: &mut Feedback) {
        if level == NoticeLevel::Error {
            feedback.push(Cue::Error);
        }
        self.next += 1;
        self.items.push(Notice {
            id: self.next,
            level,
            text,
        });
        let excess = self.items.len().saturating_sub(MAX_NOTICES);
        self.items.drain(..excess);
    }

    /// Stop showing the notice `id`.
    pub(crate) fn dismiss(&mut self, id: u64) {
        self.items.retain(|notice| notice.id != id);
    }
}

#[cfg(test)]
mod tests;
