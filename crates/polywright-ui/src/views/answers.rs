//! The ways to answer a specialist's request, the same in the permission
//! dialog and on a task's card: **Deny ▾** and **Allow ▾**, each a split
//! button. Allow's menu holds the scopes the request offers ("for the rest
//! of this step", "for the rest of this task"), each with what it covers
//! when the backend says that is narrower ("· covers npm test": for a
//! compound command it may be only part of it); Deny's holds "Deny and
//! tell it why". "Allow everything from now on" lets agents run commands without
//! asking, after the same confirmation Settings asks for, and allows this
//! request for the rest of its task.

use std::collections::BTreeSet;

use eframe::egui::{Response, Ui};
use polywright_core::task::{ALLOW_STEP, ALLOW_TASK, COVERS_ONLY, ONLY_ONCE};
use polywright_core::task::{keeps_nothing, offers_scope, scope_offers};
use polywright_core::{Command, TaskAnswer, TaskId};

use crate::model::tasks::NeedsInput;
use crate::views::settings_view::autonomy::UNATTENDED_CONFIRM;
use crate::widgets::{Size, SplitButton, confirm_popover_end};

/// What Allow says when the request offers wider scopes.
pub(crate) const ALLOW_ONCE: &str = "Allow once";

/// What Allow's chevron is called.
pub(crate) const MORE_ALLOW: &str = "More ways to allow";

/// What Deny says.
pub(crate) const DENY: &str = "Deny";

/// What Deny's chevron is called.
pub(crate) const MORE_DENY: &str = "More ways to deny";

/// Allow, for the rest of the step the task is in.
pub(crate) const FOR_STEP: &str = "Allow for the rest of this step";

/// Allow, for the rest of the task.
pub(crate) const FOR_TASK: &str = "Allow for the rest of this task";

/// Deny with a note.
pub(crate) const DENY_WHY: &str = "Deny and tell it why";

/// Let agents run commands without asking, from now on.
pub(crate) const ALLOW_ALL: &str = "Allow everything from now on";

/// What the user picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pick {
    /// Allow (once, for a tool).
    Allow,
    /// Allow for a wider scope, by its word.
    Scope(&'static str),
    /// Deny.
    Deny,
    /// Open the note for Deny.
    Tell,
    /// Let agents run commands without asking (confirmed).
    AllowAll,
}

/// What a task card keeps between frames about answering.
#[derive(Debug, Default)]
pub(crate) struct AnswersUi {
    /// The tasks whose note for Deny is open.
    pub(crate) telling: BTreeSet<TaskId>,
    /// The task whose "Allow everything from now on" is being confirmed.
    pub(crate) confirming: Option<TaskId>,
    /// The option chosen for each task's question with options; until the
    /// user chooses, its first.
    pub(crate) chosen: std::collections::BTreeMap<TaskId, String>,
}

/// The wider scopes `request` offers, as menu labels with their words:
/// PolyWright's own wording, with what the scope covers when the backend
/// says it is narrower ("Allow for the rest of this task · covers npm
/// test", `scope_covers`). A scope whose approval keeps nothing is left
/// out ([`scope_offers`]): it would allow the call only once.
pub(crate) fn scopes(request: &NeedsInput) -> Vec<(&'static str, String)> {
    scope_offers(&request.options)
        .into_iter()
        .filter(|offer| offer.keeps)
        .map(|offer| {
            let ours = match offer.id {
                ALLOW_STEP => FOR_STEP,
                _ => FOR_TASK,
            };
            match offer.covers {
                Some(what) => (offer.id, format!("{ours} · covers {what}")),
                None => (offer.id, ours.to_string()),
            }
        })
        .collect()
}

/// What the request says under its buttons about how long an approval
/// lasts: why it can only be allowed once when its scopes keep nothing
/// ([`ONLY_ONCE`]), or what a scope that names programs leaves out
/// ([`COVERS_ONLY`]). The chat says the same under its offer.
pub(crate) fn reach_note(request: &NeedsInput) -> Option<&'static str> {
    if keeps_nothing(&request.options) {
        return Some(ONLY_ONCE);
    }
    scope_offers(&request.options)
        .iter()
        .any(|offer| offer.keeps && offer.covers.is_some())
        .then_some(COVERS_ONLY)
}

/// Whether Allow reads [`ALLOW_ONCE`]: when `scopes`, the request's wider
/// scopes, are on offer beside it, or when the request can only be allowed
/// once ([`keeps_nothing`]), so the button says what it gives.
pub(crate) fn allows_once(request: &NeedsInput, scopes: &[(&'static str, String)]) -> bool {
    !scopes.is_empty() || keeps_nothing(&request.options)
}

/// What answering the request shows: Allow's label, the scopes offered,
/// the size, and which half is on its way.
pub(crate) struct Buttons<'a> {
    /// Allow's label.
    pub(crate) allow: &'a str,
    /// The scopes in Allow's menu.
    pub(crate) scopes: &'a [(&'static str, String)],
    /// Whether Allow's menu ends with [`ALLOW_ALL`].
    pub(crate) allow_all: bool,
    /// How big the buttons are.
    pub(crate) size: Size,
    /// What was sent, while it is on its way: `Some(true)` for an allow.
    pub(crate) sending: Option<bool>,
    /// Whether an answer is on its way, from here or elsewhere.
    pub(crate) answering: bool,
}

/// What [`buttons`] drew: the pick, and Allow's chevron for a popover to
/// hang from.
pub(crate) struct Drawn {
    /// What the user picked this frame.
    pub(crate) pick: Option<Pick>,
    /// Allow's chevron, when it has a menu.
    pub(crate) allow_menu: Option<Response>,
}

/// **Deny ▾** and **Allow ▾**, laid out right to left in a right-to-left
/// `ui`, so Allow ends the row.
pub(crate) fn buttons(ui: &mut Ui, buttons: &Buttons<'_>) -> Drawn {
    let mut items: Vec<&str> = buttons
        .scopes
        .iter()
        .map(|(_, label)| label.as_str())
        .collect();
    if buttons.allow_all {
        items.push(ALLOW_ALL);
    }
    let allow = SplitButton::primary(buttons.allow, MORE_ALLOW)
        .items(&items)
        .size(buttons.size)
        .loading(buttons.sending == Some(true) && buttons.answering)
        .enabled(!buttons.answering)
        .show(ui);
    let deny_items = [DENY_WHY];
    let deny = SplitButton::secondary(DENY, MORE_DENY)
        .items(&deny_items)
        .size(buttons.size)
        .loading(buttons.sending == Some(false) && buttons.answering)
        .enabled(!buttons.answering)
        .show(ui);
    let scoped = allow.chosen.map(|index| match buttons.scopes.get(index) {
        Some((id, _)) => Pick::Scope(id),
        None => Pick::AllowAll,
    });
    let pick = if allow.main.clicked() {
        Some(Pick::Allow)
    } else if deny.main.clicked() {
        Some(Pick::Deny)
    } else if deny.chosen.is_some() {
        Some(Pick::Tell)
    } else {
        scoped
    };
    Drawn {
        pick,
        allow_menu: allow.chevron,
    }
}

/// The confirmation before letting agents run commands without asking,
/// the one Settings asks for, under `anchor` while `open`, lined up with
/// its right edge. Returns whether the user confirmed this frame.
pub(crate) fn confirm_all(anchor: &Response, open: &mut bool) -> bool {
    confirm_popover_end(anchor, open, UNATTENDED_CONFIRM) == Some(true)
}

/// The command that answers `request` of `task`, a question with options,
/// with `option`: the user's choice, whichever it is.
pub(crate) fn choose(task: &TaskId, request: &NeedsInput, option: String) -> Command {
    Command::AnswerTask {
        task: task.clone(),
        interaction: request.interaction.clone(),
        answer: TaskAnswer::Choose { option },
    }
}

/// The commands that send `pick` for `request` of `task`, with `note` for
/// a refusal or for a question asking for words. [`Pick::Tell`] sends
/// nothing: it opens the note.
pub(crate) fn commands(
    task: &TaskId,
    request: &NeedsInput,
    pick: Pick,
    note: Option<String>,
) -> Vec<Command> {
    let answer = |answer| Command::AnswerTask {
        task: task.clone(),
        interaction: request.interaction.clone(),
        answer,
    };
    match pick {
        Pick::Allow => vec![answer(TaskAnswer::Allow { note })],
        Pick::Scope(id) => vec![answer(TaskAnswer::option(id))],
        Pick::Deny => vec![answer(TaskAnswer::Deny { note })],
        Pick::Tell => Vec::new(),
        Pick::AllowAll => {
            let this = if offers_scope(&request.options, ALLOW_TASK) {
                TaskAnswer::option(ALLOW_TASK)
            } else {
                TaskAnswer::Allow { note: None }
            };
            vec![answer(this), Command::SetRunWithoutAsking(true)]
        }
    }
}

#[cfg(test)]
mod tests;
