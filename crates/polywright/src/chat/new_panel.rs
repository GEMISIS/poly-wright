//! `/panel TEXT` in the chat: has the panel builder arrange a panel from
//! the user's words, as "New panel" does in the window. Its task prints
//! as any task's does, then the panel it made.

use polywright_core::Command;
use polywright_core::worker::PanelCommand;

use super::capability::Act;

/// How `/panel` is used.
pub const PANEL_USAGE: &str = "Use /panel TEXT: say what you want to do in the panel.\n";
/// What `/panel` says as it asks for the panel.
pub const STARTING: &str = "Arranging the panel. Its task prints here, then the panel.\n";

/// `/panel TEXT`: have a panel arranged for `words`.
pub fn start(words: &str) -> Act {
    let words = words.trim();
    if words.is_empty() {
        return Act::Say(PANEL_USAGE.to_string());
    }
    let build = PanelCommand::Build {
        request: words.to_string(),
        panel: None,
    };
    Act::Send(vec![Command::Panel(build)], STARTING.to_string())
}

#[cfg(test)]
mod tests;
