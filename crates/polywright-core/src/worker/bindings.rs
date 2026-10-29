//! A broken constant binding's decision card ([`card`]): the field can't
//! be edited until it is fixed, so its item carries the ways to fix it:
//! bind it to one of the files that define the constant once, ask the
//! Project Agent to fix it, or unbind the field. The host carries out
//! the choice the user picks; the card is built here, once, so every
//! place that shows one offers the same choices.

use polywright_context::files::BrokenBinding;

use super::{ConflictCard, SettleOption};

/// How a binding's card id starts: `binding:<item>#<field>`.
pub const PREFIX: &str = "binding:";

/// How a choice that binds the constant to a file starts: `use:<path>`.
pub const USE: &str = "use:";

/// Ask the Project Agent to fix the binding.
pub const AGENT: &str = "agent";

/// Unbind the field.
pub const UNBIND: &str = "unbind";

/// Why a binding's card is open.
pub const WHY: &str = "PolyWright won't change a constant it can't find exactly once, so the \
    field can't be edited until its binding is fixed.";

/// The card `broken` shows.
pub fn card(broken: &BrokenBinding) -> ConflictCard {
    let option = |choice: String, label: String, loses: &str| SettleOption {
        choice,
        label,
        loses: loses.to_owned(),
    };
    let mut options: Vec<SettleOption> = broken
        .candidates
        .iter()
        .map(|path| {
            option(
                format!("{USE}{path}"),
                format!("Bind it to {} in {path}", broken.name),
                "Panel edits change that file's constant from now on.",
            )
        })
        .collect();
    options.push(option(
        AGENT.to_owned(),
        "Ask the Project Agent to fix it".to_owned(),
        "Nothing until the agent proposes a fix.",
    ));
    options.push(option(
        UNBIND.to_owned(),
        format!("Unbind {}", broken.label),
        "Editing the field no longer changes the code.",
    ));
    ConflictCard {
        id: format!("{PREFIX}{}#{}", broken.item, broken.field),
        item: broken.item.clone(),
        title: broken.reason(),
        why: WHY.to_owned(),
        options,
    }
}

#[cfg(test)]
mod tests;
