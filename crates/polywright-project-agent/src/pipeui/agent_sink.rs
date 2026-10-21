//! What an `agent` sink's message says to the Project Agent.
//!
//! A sink either asks the agent something about its panel, or hands it a
//! change request: a mock's "Apply to project" sends the changes the user
//! made in it, for the agent to make in the real source, so the mock then
//! redraws from that source. pipeui-core's agent sink is gaining a mode on
//! its delivery (`"ask" | "change"`); [`SinkMode`] is PolyWright's side of
//! it, and [`delivered_mode`] reads it off the delivery.

use pipeui_core::driver::DriverEvent;

/// What an `agent` sink's message asks of the Project Agent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum SinkMode {
    /// A question or request about the panel.
    #[default]
    Ask,
    /// A change for the agent to make in the project's real source, which
    /// the panel then redraws from.
    Change,
}

impl SinkMode {
    /// The mode a sink's `mode` word names: `"change"` is a change
    /// request, anything else (or none) asks.
    pub(crate) fn of(word: Option<&str>) -> Self {
        match word {
            Some("change") => Self::Change,
            _ => Self::Ask,
        }
    }
}

/// The mode the agent sink's delivery `event` carries. The delivery has no
/// mode yet, so every message asks until pipeui-core's agent sink hands
/// one over.
pub(crate) fn delivered_mode(_event: &DriverEvent) -> SinkMode {
    SinkMode::of(None)
}

/// What the Project Agent reads from the `agent` sink `node` of the panel
/// `panel`, titled `title`: `body`, framed by what it asks. A change request
/// is framed apart, so the agent dispatches the change rather than only
/// redrawing the panel.
pub(crate) fn sink_text(
    mode: SinkMode,
    title: &str,
    panel: &str,
    node: &str,
    body: &str,
) -> String {
    match mode {
        SinkMode::Ask => format!("[panel \"{title}\" · {node}] {body}"),
        SinkMode::Change => {
            format!("[change request from panel \"{title}\" ({panel}) · {node}] {body}")
        }
    }
}

#[cfg(test)]
mod tests;
