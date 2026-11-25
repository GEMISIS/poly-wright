//! The `run` tool: one of the project's own agents run on items
//! ([`RunArgs`]), beside `dispatch_specialist`, which hands work to the
//! built-in ones.

use serde::{Deserialize, Serialize};

#[cfg(doc)]
use super::{DISPATCH_SPECIALIST, DispatchCall};

/// Run one of the project's own agents on one or more of its items.
pub const RUN: &str = "run";

/// Arguments of [`RUN`]: an agent made for this project, the items it
/// fills, and what follows once they have landed. It is a
/// [`DISPATCH_SPECIALIST`] call in fewer words ([`DispatchCall`]): one
/// task an item, side by side, each step of `then` starting once the one
/// before has landed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunArgs {
    /// The agent's id: one made for this project, set up as a hookup of a
    /// block (one saved in the old format, with a graph of its own, is
    /// refused: it no longer runs).
    pub agent: String,
    /// The items it fills, each as `kind/id`: one task each.
    pub items: Vec<String>,
    /// The one piece of each item it fills, by name (`picture`); left out,
    /// whichever its output fits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub piece: Option<String>,
    /// What to make or change this time, in the user's words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// What runs after this has landed, in order: each step starts once
    /// the one before it has landed, and none when one fails.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub then: Vec<RunStep>,
}

/// One later step of a [`RunArgs`]: a run as the call's own is, with no
/// steps of its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunStep {
    /// The agent's id.
    pub agent: String,
    /// The items it fills, each as `kind/id`.
    pub items: Vec<String>,
    /// The one piece of each item it fills.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub piece: Option<String>,
    /// What to make or change this time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl RunArgs {
    /// Its own run, as a step.
    pub fn first(&self) -> RunStep {
        RunStep {
            agent: self.agent.clone(),
            items: self.items.clone(),
            piece: self.piece.clone(),
            note: self.note.clone(),
        }
    }
}

#[cfg(test)]
mod tests;
