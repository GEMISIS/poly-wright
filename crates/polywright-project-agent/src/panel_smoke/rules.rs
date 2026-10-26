//! The smoke test's rules, each by the words its errors start with.

use pipeui_core::diag::{Code, Diagnostic};

/// The rules, by the word each error starts with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Rule {
    /// The engine raised an error.
    Engine,
    /// A sink a control reaches never fired.
    Unfired,
    /// A sink was sent a value it can't take.
    IllFormed,
    /// One event both created an item and dispatched an agent.
    FanOut,
    /// Two controls ask the same agent for the same thing.
    Duplicate,
    /// Nothing works with no items.
    NoFirstAction,
    /// A fixed index ignores the selection.
    FixedPick,
    /// A badge is static text.
    StaticBadge,
    /// An agent the project does not have.
    MissingAgent,
    /// A table shows records as raw JSON.
    RawCells,
    /// Two pictures in one panel show the same source.
    TwicePictured,
    /// A scroll of a fixed height hides a card or an input.
    CutOff,
    /// One event both starts a command and stops it.
    StartAndStop,
    /// A command is started on its own before its program is there.
    StartedUnbuilt,
    /// One event starts several commands side by side.
    AtOnce,
    /// A command's JSON record is shown as raw JSON.
    RawText,
    /// A button starts disabled and nothing ever enables it.
    NeverEnabled,
    /// A text or an editor shows the word null.
    NullShown,
    /// A template reads a name no item has, which they have under another.
    NeverThere,
    /// A container holds nothing: an empty area.
    EmptyArea,
    /// A Markdown view shows a file the project doesn't have.
    MissingFile,
    /// Something the user didn't do tried to start work or change things.
    OnItsOwn,
}

impl Rule {
    /// What starts the rule's errors.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Engine => "smoke test: the engine failed",
            Self::Unfired => "smoke test: never fired",
            Self::IllFormed => "smoke test: wrong value",
            Self::FanOut => "smoke test: one event does two things",
            Self::Duplicate => "smoke test: two controls do the same",
            Self::NoFirstAction => "smoke test: nothing to do when empty",
            Self::FixedPick => "smoke test: ignores the selection",
            Self::StaticBadge => "smoke test: static status",
            Self::MissingAgent => "smoke test: no such agent",
            Self::RawCells => "smoke test: raw records",
            Self::TwicePictured => "smoke test: the same picture twice",
            Self::CutOff => "smoke test: cut off by a scroll",
            Self::StartAndStop => "smoke test: starts and stops at once",
            Self::StartedUnbuilt => "smoke test: starts what isn't built",
            Self::AtOnce => "smoke test: starts commands at once",
            Self::RawText => "smoke test: raw JSON shown",
            Self::NeverEnabled => "smoke test: never enabled",
            Self::NullShown => "smoke test: shows null",
            Self::NeverThere => "smoke test: reads what is never there",
            Self::EmptyArea => "smoke test: an empty area",
            Self::MissingFile => "smoke test: shows a missing file",
            Self::OnItsOwn => "smoke test: acts on its own",
        }
    }
}

/// An error of `rule` at `at`, saying `message`, and how to fix it.
pub(crate) fn problem(rule: Rule, at: &str, message: String, hint: &str) -> Diagnostic {
    Diagnostic::new(Code::BadValue, at, format!("{}: {message}", rule.word())).with_hint(hint)
}
