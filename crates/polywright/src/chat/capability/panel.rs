//! Proposed panels in `polywright chat`.
//!
//! A panel the Project Agent proposes is in the workspace, marked as not
//! accepted ([`ViewSpec::accepted`]), and the window shows it with a
//! banner: "The Project Agent proposed this panel.", with Keep it
//! ([`Command::AcceptView`]) and Remove ([`Command::RemoveView`]). Before
//! this, the chat had neither (the table in `coverage_tests.rs` marked it
//! as a gap, #243).
//!
//! The chat reads the workspace as it opens (`ReadWorkspace`, which starts
//! no panel host), and each panel proposed prints once, by name and what
//! it is for, numbered from the same count as the model requests:
//! `/accept [N]` keeps it and `/decline N` (or `/dismiss N`) removes it.
//! Removing takes the number, as the window's Remove is a button on that
//! one panel: a bare `/decline` or `/dismiss` is for what it always was,
//! and never removes a panel. The service answers with the workspace again
//! (the panel accepted, or gone); until then the answer is under way. A
//! workspace sent for another reason that still shows it proposed changes
//! nothing; only the panel's own refusal ([`Subject::View`]) puts it back
//! to waiting, and a refusal because it is gone comes after the workspace
//! that no longer holds it, so it puts nothing back.
//!
//! A proposed panel holds nothing of setting up up: setting up finishes
//! whether or not it is kept.
//!
//! [`ViewSpec::accepted`]: polywright_core::workspace::ViewSpec::accepted
//! [`Subject::View`]: polywright_core::Subject::View

use std::collections::BTreeSet;

use polywright_core::Command;
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use polywright_ui::asks_text;

use super::{Act, Requests, Stage, numbered};

/// A panel proposed.
#[derive(Debug, Clone)]
pub(super) struct Proposed {
    view: ViewSpec,
    stage: Stage,
}

impl Requests {
    /// The workspace as the service sent it: what to print of its proposed
    /// panels.
    pub fn workspace(&mut self, workspace: &WorkspaceManifest) -> String {
        let proposed: Vec<&ViewSpec> = workspace
            .views
            .iter()
            .filter(|view| !view.accepted)
            .collect();
        let ids: BTreeSet<&str> = proposed.iter().map(|view| view.id.as_str()).collect();
        let mut text = String::new();
        for (&number, known) in &mut self.panels {
            if ids.contains(known.view.id.as_str()) {
                continue;
            }
            if known.stage == Stage::Waiting {
                // Only that it no longer waits is known: kept or removed
                // in the window, or by a change this session didn't type.
                text.push_str(&format!(
                    "proposed panel {number} no longer waits for you.\n"
                ));
            }
            known.stage = Stage::Gone;
        }
        for view in proposed {
            text.push_str(&self.panel_proposed(view));
        }
        text
    }

    /// One panel proposed: printed when it is new or proposed again; a
    /// repeat, or a workspace that still shows a panel being answered,
    /// prints nothing.
    fn panel_proposed(&mut self, view: &ViewSpec) -> String {
        let number = numbered(&mut self.panel_numbers, &mut self.given, &view.id);
        let before = self.panels.get(&number).map(|known| known.stage);
        let text = match before {
            Some(Stage::Waiting | Stage::Answering) => return String::new(),
            Some(Stage::Gone) => format!(
                "proposed panel {number} waits for you again: {}",
                shown(view)
            ),
            None => format!("proposed panel {number}: {}", shown(view)),
        };
        let stage = Stage::Waiting;
        self.panels.insert(
            number,
            Proposed {
                view: view.clone(),
                stage,
            },
        );
        format!("{text}  {}\n", how(number))
    }

    /// The service refused keeping or removing the panel `id`: it waits
    /// again, with what to print. A panel not being answered changes
    /// nothing.
    pub fn view_refused(&mut self, id: &str) -> String {
        let Some(&number) = self.panel_numbers.get(id) else {
            return String::new();
        };
        let known = self.panels.get_mut(&number).expect("numbered when known");
        if known.stage != Stage::Answering {
            return String::new();
        }
        known.stage = Stage::Waiting;
        format!(
            "proposed panel {number} waits for you again: {}\n",
            how(number)
        )
    }

    /// Whether a proposed panel waits for the user's answer.
    pub(super) fn panels_wait(&self) -> bool {
        self.latest_panel().is_some()
    }

    /// Whether keeping or removing a panel is under way.
    pub(super) fn panels_busy(&self) -> bool {
        self.panels
            .values()
            .any(|known| known.stage == Stage::Answering)
    }

    /// Whether `number` is a proposed panel's.
    pub(super) fn is_panel(&self, number: usize) -> bool {
        self.panels.contains_key(&number)
    }

    /// Each panel waiting, by number: its phrase, and what `/requests`
    /// lists.
    pub(super) fn panels_waiting(&self) -> impl Iterator<Item = (usize, String, String)> + '_ {
        self.panels
            .iter()
            .filter(|(_, known)| known.stage == Stage::Waiting)
            .map(|(&number, known)| {
                let said = format!("proposed panel {number} ({})", known.view.title);
                let listed = format!(
                    "proposed panel {number}: {}  {}\n",
                    shown(&known.view),
                    how(number)
                );
                (number, said, listed)
            })
    }

    /// The latest panel waiting.
    pub(super) fn latest_panel(&self) -> Option<usize> {
        self.panels_waiting().map(|(number, ..)| number).last()
    }

    /// `/accept N` (keep) or `/decline N` (remove) on proposed panel
    /// `number`.
    pub(super) fn answer_panel(&mut self, number: usize, keep: bool, typed: &str) -> Act {
        let known = self.panels.get_mut(&number).expect("a panel's number");
        if known.stage != Stage::Waiting {
            return Act::Say(format!(
                "Proposed panel {number} isn't waiting for {typed}.\n"
            ));
        }
        known.stage = Stage::Answering;
        let id = known.view.id.clone();
        let (command, label) = match keep {
            true => (Command::AcceptView(id), asks_text::KEEP_IT),
            false => (Command::RemoveView(id), asks_text::REMOVE),
        };
        Act::Send(
            vec![command],
            format!("proposed panel {number}: {label}.\n"),
        )
    }
}

/// A proposed panel as its banner shows it: its name, the banner's note,
/// and what the panel is for.
fn shown(view: &ViewSpec) -> String {
    let mut text = format!("{} ({})\n", view.title, asks_text::PROPOSED_NOTE);
    if !view.description.trim().is_empty() {
        text.push_str(&format!("  {}\n", view.description.trim()));
    }
    text
}

/// The commands that answer proposed panel `number`, in the banner's words.
fn how(number: usize) -> String {
    format!(
        "/accept {number}: {}; /decline {number}: {}.",
        asks_text::KEEP_IT,
        asks_text::REMOVE
    )
}

#[cfg(test)]
#[path = "panel_tests.rs"]
mod tests;
