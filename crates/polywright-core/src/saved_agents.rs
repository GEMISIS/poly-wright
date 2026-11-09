//! Agents installed in Leviath beside PolyWright's own built-ins: project
//! agents the user saved there, and any other blueprint installed, which
//! every project lists ([`crate::specialist::AgentSummary::installed`]).
//!
//! Saving a project agent installs its graph under a name the user picks,
//! never one PolyWright keeps for its own agents ([`name_problem`]). A name
//! already taken is never replaced without the user: Leviath refuses it,
//! and the agent's page asks whether to replace it, keep it, or choose
//! another name ([`NameTaken`]). PolyWright records what it saved
//! ([`SavedAgent`], in the user's settings), and offers to remove only
//! those. It never changes an installed agent's models or providers.

use serde::{Deserialize, Serialize};

use crate::blueprints::NAME_PREFIX;

/// The most characters a saved agent's name may have.
pub const MAX_NAME_CHARS: usize = 64;

/// A blueprint installed in Leviath, as PolyWright lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeviathCopy {
    /// The name it is installed under.
    pub name: String,
    /// Its revision's digest, which replacing or removing it is pinned to.
    pub digest: String,
    /// Its `[blueprint] version`.
    pub version: String,
    /// Whether the user saved it from PolyWright, so PolyWright may remove
    /// it when they ask.
    pub saved: bool,
}

/// What PolyWright recorded of a project agent it saved into Leviath.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedAgent {
    /// The digest of the revision it saved.
    pub digest: String,
    /// The project it was saved from, by its folder.
    pub project: String,
    /// The project agent's id.
    pub agent: String,
}

/// Leviath already has an agent under the name the user chose to save one
/// as: the page asks what to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameTaken {
    /// The name.
    pub name: String,
    /// The revision installed there, which replacing it is pinned to.
    pub digest: String,
    /// Whether the user saved that one from PolyWright.
    pub saved: bool,
}

/// Where an agent a project lists comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// It ships with PolyWright.
    BuiltIn,
    /// It was made for this project.
    Project,
    /// It is installed in Leviath, for every project.
    Installed,
}

impl Origin {
    /// Where it comes from, in a few plain words.
    pub fn words(self) -> &'static str {
        match self {
            Self::BuiltIn => "Built in",
            Self::Project => "This project",
            Self::Installed => "Installed in Leviath",
        }
    }
}

/// Why `name` can't be what a project agent is saved into Leviath as, if
/// it can't: empty, one of the names PolyWright keeps for its own agents,
/// or spelled with what Leviath doesn't take.
pub fn name_problem(name: &str) -> Option<String> {
    let shaped = name.chars().count() <= MAX_NAME_CHARS
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "._-".contains(c));
    if name.is_empty() {
        Some("Give it a name to save it under.".to_string())
    } else if name.starts_with(NAME_PREFIX) {
        Some(format!(
            "Names starting with “{NAME_PREFIX}” are kept for PolyWright’s own agents. Choose \
             another."
        ))
    } else if !shaped {
        Some(format!(
            "Use up to {MAX_NAME_CHARS} lowercase letters, digits, dots, dashes or underscores."
        ))
    } else {
        None
    }
}

/// Whether `name` is one of PolyWright's own built-ins, which the project
/// lists as built in rather than as installed.
pub fn is_built_in(name: &str) -> bool {
    name.starts_with(NAME_PREFIX)
}

/// An installed agent's name to show: `Tidy reviewer` for `tidy-reviewer`.
pub fn display_name(name: &str) -> String {
    let spaced = name.replace(['-', '_', '.'], " ");
    let mut chars = spaced.trim().chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => name.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_refused_when_empty_reserved_or_misspelled() {
        assert!(name_problem("").unwrap().contains("name"));
        assert!(
            name_problem("polywright-coder")
                .unwrap()
                .contains("polywright-")
        );
        assert!(name_problem("Tidy Up").unwrap().contains("lowercase"));
        assert!(name_problem(&"a".repeat(MAX_NAME_CHARS + 1)).is_some());
        assert_eq!(name_problem("tidy-reviewer_2.1"), None);
    }

    #[test]
    fn built_ins_names_and_origins_read_plainly() {
        assert!(is_built_in("polywright-coder"));
        assert!(!is_built_in("tidy"));
        assert_eq!(display_name("tidy-reviewer"), "Tidy reviewer");
        assert_eq!(display_name("--"), "--");
        assert_eq!(Origin::BuiltIn.words(), "Built in");
        assert_eq!(Origin::Project.words(), "This project");
        assert_eq!(Origin::Installed.words(), "Installed in Leviath");
    }
}
