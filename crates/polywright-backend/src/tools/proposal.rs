//! The Panel Proposer's tools, and the Project Agent's tool that opens a
//! proposal: names and argument types ([`polywright_core::panel_proposal`]).

use serde::{Deserialize, Serialize};

/// Panel Proposer: write what the proposed panel is for and holds.
pub const SET_PROPOSAL: &str = "set_proposal";
/// Panel Proposer: write the proposed panel's draft spec, checked before
/// it is kept.
pub const DRAFT_PANEL: &str = "draft_panel";
/// Panel Proposer: the panel components, packs and transforms there are,
/// each with its props.
pub const DESCRIBE_CATALOG: &str = "describe_catalog";

/// Project Agent: open a proposal for a new panel, or for a rework of one
/// that exists, which the Panel Proposer agrees with the user.
pub const PROPOSE_PANEL: &str = "propose_panel";

/// Arguments of [`PROPOSE_PANEL`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposePanelArgs {
    /// What the user wants the panel for, as far as they said.
    pub goal: String,
    /// The existing panel to rework, by id; left out for a new panel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel: Option<String>,
    /// What the Project Agent found that the proposer should know.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub findings: Option<String>,
}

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

/// Arguments of [`SET_PROPOSAL`]: the proposal's brief, whole.
pub type SetProposalArgs = polywright_core::panel_proposal::ProposalBrief;

/// Arguments of [`DRAFT_PANEL`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftPanelArgs {
    /// The panel's spec, whole, as YAML.
    pub spec: String,
}

/// Panel Proposer: take one panel out of a set of proposed panels.
pub const DROP_PANEL: &str = "drop_panel";

/// Arguments of [`DROP_PANEL`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DropPanelArgs {
    /// The id of the panel to drop from the set.
    pub panel_id: String,
}

/// Arguments of [`DESCRIBE_CATALOG`]: none.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DescribeCatalogArgs {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_proposer_s_tools_are_named_in_snake_case_and_take_what_they_say() {
        assert_eq!(
            [SET_PROPOSAL, DRAFT_PANEL, DESCRIBE_CATALOG, DROP_PANEL],
            [
                "set_proposal",
                "draft_panel",
                "describe_catalog",
                "drop_panel"
            ]
        );
        let dropped: DropPanelArgs = serde_json::from_str(r#"{"panel_id": "sprites"}"#).unwrap();
        assert_eq!(dropped.panel_id, "sprites");
        assert_eq!(PROPOSE_PANEL, "propose_panel");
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
        let asked: ProposePanelArgs = serde_json::from_str(r#"{"goal": "play the game"}"#).unwrap();
        assert_eq!(
            asked,
            ProposePanelArgs {
                goal: "play the game".to_owned(),
                ..ProposePanelArgs::default()
            }
        );
        assert_eq!(
            serde_json::to_string(&asked).unwrap(),
            r#"{"goal":"play the game"}"#
        );
        let draft: DraftPanelArgs = serde_json::from_str(r#"{"spec": "panel_id: a"}"#).unwrap();
        assert_eq!(draft.spec, "panel_id: a");
        let none: DescribeCatalogArgs = serde_json::from_str("{}").unwrap();
        assert_eq!(none, DescribeCatalogArgs::default());
        let brief: SetProposalArgs = serde_json::from_str(
            r#"{"title": "T", "panel_id": "t", "purpose": "P", "sections": []}"#,
        )
        .unwrap();
        assert_eq!(brief.title, "T");
    }
}
