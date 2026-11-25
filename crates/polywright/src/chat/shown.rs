//! Choosing how pieces are shown, in the chat: `/decide`.
//!
//! A piece of a kind that more than one component can show, with none
//! chosen, is shown the general way until someone chooses. The worker
//! says which kinds have such pieces
//! ([`polywright_core::Event::Undecided`]); the chat prints them when
//! they change, and `/decide KIND` has a small model choose for that
//! kind's pieces ([`Command::DecideKind`]), as "Choose how N pieces are
//! shown" in a panel's menu does in the window. Nothing is chosen until
//! the user types it.

use polywright_core::Command;
use polywright_core::worker::UndecidedKind;

use super::capability::Act;

/// What the list of kinds is printed under.
pub const UNDECIDED: &str = "Pieces shown the general way, until you choose how:";
/// How to choose, under the list.
pub const DECIDE_HOW: &str = "/decide KIND has a small model choose how a kind's pieces are shown.";
/// What `/decide` says when no kind has a piece to choose for.
pub const NOTHING_TO_DECIDE: &str =
    "Nothing to choose: every piece already has the component that shows it.\n";

/// The kinds with pieces nobody chose a component for, as the chat knows
/// them.
#[derive(Debug, Default)]
pub struct Undecided {
    /// The kinds, as last told.
    kinds: Vec<UndecidedKind>,
}

/// One kind in a line: `  Beat (beat): screenplay, summary`.
fn line(kind: &UndecidedKind) -> String {
    format!(
        "  {} ({}): {}\n",
        kind.name,
        kind.kind,
        kind.pieces.join(", ")
    )
}

impl Undecided {
    /// The kinds, in a line each, with how to choose.
    fn listed(&self) -> String {
        let lines: String = self.kinds.iter().map(line).collect();
        format!("{UNDECIDED}\n{lines}{DECIDE_HOW}\n")
    }

    /// Fold the worker's news in: what to print for it. The list is
    /// printed when it changed and names a kind.
    pub fn apply(&mut self, kinds: Vec<UndecidedKind>) -> String {
        if kinds == self.kinds {
            return String::new();
        }
        self.kinds = kinds;
        match self.kinds.is_empty() {
            true => String::new(),
            false => self.listed(),
        }
    }

    /// `/decide [KIND]`: choose for the kind named by its id or its name,
    /// or for the only one there is.
    pub fn decide(&self, which: &str) -> Act {
        let which = which.trim();
        let found = match which.is_empty() {
            true => match self.kinds.as_slice() {
                [only] => Some(only),
                _ => None,
            },
            false => self.kinds.iter().find(|kind| {
                kind.kind.eq_ignore_ascii_case(which) || kind.name.eq_ignore_ascii_case(which)
            }),
        };
        match (found, self.kinds.is_empty()) {
            (Some(kind), _) => Act::Send(
                vec![Command::DecideKind(kind.kind.clone())],
                format!("{}.\n", kind.doing()),
            ),
            (None, true) => Act::Say(NOTHING_TO_DECIDE.to_string()),
            (None, false) => Act::Say(self.listed()),
        }
    }
}

#[cfg(test)]
#[path = "shown_tests.rs"]
mod tests;
