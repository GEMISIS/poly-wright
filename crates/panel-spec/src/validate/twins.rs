//! Two buttons of one panel that do the same thing: an error, not a note.
//!
//! A button is a pack that acts when pressed ([`BUTTONS`]): it makes an
//! item, copies one, starts an agent or runs a command. Two of them with
//! the same pack and the same settings do exactly the same, whatever
//! each is labelled, and the person is left to wonder which to press. A
//! panel keeps one. Two panels may each have the same button: each panel
//! is checked on its own.
//!
//! Two that say the same and do different things are the header's
//! ([`super::Check::header_notes`]).

use super::Check;
use crate::error::{ErrorCode, PanelError};
use serde_json::Value;

use crate::binding::Binding;
use crate::spec::{ComponentInstance, PackRef};

/// The packs that are buttons, pressed to do one thing, each with the
/// setting that names what it works on. A button with none of its own
/// takes it from the view it sits on (a Run button on a command's card
/// runs that card's command), so two such on different views differ.
pub(crate) const BUTTONS: [(&str, &str); 4] = [
    ("ctl.create", "kind"),
    ("ctl.copy", "item"),
    ("ctl.invoke", "item"),
    ("ctl.run", "command"),
];

/// A button of a panel: where it is, and what it does.
struct Button<'a> {
    /// The slot of the view it sits on; `header` for one above them.
    slot: &'a str,
    /// The pack.
    pack: &'a PackRef,
    /// What its view shows, when the pack names nothing of its own to
    /// work on.
    stands_on: Option<&'a Binding>,
}

impl Button<'_> {
    /// What it does: its pack, its settings but its label, and what it
    /// stands on.
    fn act(&self) -> (&str, Vec<(&String, &Value)>, Option<&Binding>) {
        let settings = self
            .pack
            .params
            .iter()
            .filter(|(name, _)| name.as_str() != "label")
            .collect();
        (self.pack.id.as_str(), settings, self.stands_on)
    }

    /// What it is called in an error: its label, else its pack.
    fn called(&self) -> &str {
        self.pack.param_str("label").unwrap_or(&self.pack.id)
    }
}

/// The buttons `instance` carries.
fn buttons_of(instance: &ComponentInstance) -> impl Iterator<Item = Button<'_>> {
    // A copy offered in each row's menu is no button of the panel: every
    // list has its own rows.
    let in_rows = |pack: &&PackRef| pack.params.contains_key(crate::catalog::COPY_ROWS);
    let pressed = instance
        .controllers
        .iter()
        .filter(move |pack| !in_rows(pack));
    pressed.filter_map(move |pack| {
        let (_, target) = BUTTONS.iter().find(|(id, _)| *id == pack.id)?;
        Some(Button {
            slot: instance.slot.as_deref().unwrap_or("header"),
            pack,
            stands_on: instance
                .bind
                .as_ref()
                .filter(|_| !pack.params.contains_key(*target)),
        })
    })
}

impl Check<'_> {
    /// An error for each button of the panel that does what an earlier
    /// one does, where the later one is.
    pub(super) fn twin_buttons(&mut self) {
        let spec = self.spec;
        let buttons: Vec<Button<'_>> = spec
            .header
            .iter()
            .chain(&spec.components)
            .flat_map(buttons_of)
            .collect();
        for (at, button) in buttons.iter().enumerate() {
            let Some(first) = buttons[..at]
                .iter()
                .find(|other| other.act() == button.act())
            else {
                continue;
            };
            let id = &button.pack.id;
            self.push(
                PanelError::new(
                    ErrorCode::PossibleDuplicate,
                    format!(
                        "this panel has two buttons that do the same thing: {:?} and {:?} are \
                         the same {id} with the same settings",
                        first.called(),
                        button.called(),
                    ),
                )
                .expected(
                    "one button for each thing a panel does: remove one, or give it a \
                     different item, agent, command or kind",
                ),
                self.here().component(button.slot).pack(id),
            );
        }
    }
}

#[cfg(test)]
mod tests;
