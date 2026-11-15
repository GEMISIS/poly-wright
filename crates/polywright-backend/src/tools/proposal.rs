//! The Panel Proposer's tools: names and argument types
//! ([`polywright_core::panel_proposal`]).

use serde::{Deserialize, Serialize};

/// Panel Proposer: write what the proposed panel is for and holds.
pub const SET_PROPOSAL: &str = "set_proposal";
/// Panel Proposer: write the proposed panel's draft spec, checked before
/// it is kept.
pub const DRAFT_PANEL: &str = "draft_panel";
/// Panel Proposer: the panel components, packs and transforms there are,
/// each with its props.
pub const DESCRIBE_CATALOG: &str = "describe_catalog";

/// Arguments of [`SET_PROPOSAL`]: the proposal's brief, whole.
pub type SetProposalArgs = polywright_core::panel_proposal::ProposalBrief;

/// Arguments of [`DRAFT_PANEL`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftPanelArgs {
    /// The panel's spec, whole, as YAML.
    pub spec: String,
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
            [SET_PROPOSAL, DRAFT_PANEL, DESCRIBE_CATALOG],
            ["set_proposal", "draft_panel", "describe_catalog"]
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
