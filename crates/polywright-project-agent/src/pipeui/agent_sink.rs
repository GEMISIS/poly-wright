//! What an `agent` sink's message says to the Project Agent.
//!
//! A sink either asks the agent something about its panel
//! ([`AgentMode::Ask`]), or hands it a change request
//! ([`AgentMode::Change`]): a mock's "Apply to project" sends the changes
//! the user made in it, for the agent to make in the real source, so the
//! mock then redraws from that source.

use pipeui_core::doc::AgentMode;

/// What the Project Agent reads from the `agent` sink `node` of the panel
/// `panel`, titled `title`: `body`, framed by what it asks (`mode`). A
/// change request is framed apart, so the agent dispatches the change rather
/// than only redrawing the panel.
pub(crate) fn sink_text(
    mode: AgentMode,
    title: &str,
    panel: &str,
    node: &str,
    body: &str,
) -> String {
    match mode {
        AgentMode::Ask => format!("[panel \"{title}\" · {node}] {body}"),
        AgentMode::Change => {
            format!("[change request from panel \"{title}\" ({panel}) · {node}] {body}")
        }
    }
}

#[cfg(test)]
mod tests;
