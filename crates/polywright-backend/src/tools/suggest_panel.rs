//! The Project Agent's tool that suggests a panel: its name and argument
//! type.

use serde::{Deserialize, Serialize};

/// Project Agent: suggest a panel worth adding, shown to the user as a
/// card they can add; it opens nothing.
pub const SUGGEST_PANEL: &str = "suggest_panel";

/// Arguments of [`SUGGEST_PANEL`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestPanelArgs {
    /// What the panel is called, a few words.
    pub title: String,
    /// What it shows and why it would help, in a sentence.
    pub why: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggest_panel_is_named_in_snake_case_and_takes_what_it_says() {
        assert_eq!(SUGGEST_PANEL, "suggest_panel");
        let suggested: SuggestPanelArgs =
            serde_json::from_str(r#"{"title": "Task board", "why": "What is left."}"#).unwrap();
        assert_eq!(
            suggested,
            SuggestPanelArgs {
                title: "Task board".to_owned(),
                why: "What is left.".to_owned(),
            }
        );
    }
}
