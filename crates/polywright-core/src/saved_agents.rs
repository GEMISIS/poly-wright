//! Agents installed in Leviath beside PolyWright's own built-ins: project
//! agents the user saved there, and any other blueprint installed, which
//! every project lists ([`crate::specialist::AgentSummary::installed`]).
//!
//! PolyWright records the project agents the user saved there before
//! ([`SavedAgent`], in the user's settings), and offers to remove only
//! those. It never changes an installed agent's models or providers.

use serde::{Deserialize, Serialize};

use crate::blueprints::NAME_PREFIX;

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
