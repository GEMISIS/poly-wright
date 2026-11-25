//! Agents for every project beside PolyWright's own built-ins: project
//! agents the user saved for every project, and any other blueprint
//! installed in Leviath, which every project lists
//! ([`crate::specialist::AgentSummary::installed`]).
//!
//! A project agent with a blueprint of its own is saved as a copy of that
//! blueprint installed in Leviath under a shared name; one that is a block
//! with its instructions is saved as a preset PolyWright keeps, since the
//! block is in Leviath already. PolyWright records each ([`SavedAgent`],
//! in the user's settings) with the agent's hookup, which another project
//! hooks to its own kinds, and offers to remove only those. A name already
//! taken by something else is never replaced without the user
//! ([`NameTaken`]). It never changes an installed agent's models or
//! providers.

use serde::{Deserialize, Serialize};

use crate::blueprints::NAME_PREFIX;
use crate::hookup::Hookup;

/// An agent for every project, as PolyWright lists it: a blueprint
/// installed in Leviath, or a preset PolyWright keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeviathCopy {
    /// The name it is installed or kept under.
    pub name: String,
    /// Its revision's digest, which replacing or removing it is pinned to.
    pub digest: String,
    /// Its `[blueprint] version`; empty for a preset.
    pub version: String,
    /// Whether the user saved it from PolyWright, so PolyWright may remove
    /// it when they ask.
    pub saved: bool,
    /// Whether it is a preset PolyWright keeps (a block with its
    /// instructions) rather than a blueprint installed in Leviath.
    pub preset: bool,
}

/// What PolyWright recorded of a project agent it saved for every project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedAgent {
    /// The digest of the revision it saved: Leviath's, for a copy
    /// installed there; its hookup's, for a preset.
    pub digest: String,
    /// The project it was saved from, by its folder.
    pub project: String,
    /// The project agent's id.
    pub agent: String,
    /// The agent's hookup as it was saved (a hookup file's text), which
    /// another project hooks to its own kinds; none for one saved before
    /// agents were hookups.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hookup: Option<String>,
    /// The digest of what PolyWright wrote when it saved it, which tells
    /// whether the agent changed since.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
}

impl SavedAgent {
    /// The hookup it was saved with, when it has one that can be read.
    pub fn template(&self) -> Option<Hookup> {
        let text = self.hookup.as_deref()?;
        toml::from_str(text).ok()
    }

    /// Whether it is a preset PolyWright keeps: a hookup of one of
    /// PolyWright's own blocks, with nothing installed in Leviath.
    pub fn is_preset(&self) -> bool {
        self.template()
            .is_some_and(|hookup| is_built_in(&hookup.blueprint))
    }

    /// Whether it was saved from the agent `agent` of the project at
    /// `project`.
    pub fn from(&self, project: &str, agent: &str) -> bool {
        self.project == project && self.agent == agent
    }
}

/// Something else holds the name a project agent is saved under for every
/// project: the page asks whether to replace it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameTaken {
    /// The name.
    pub name: String,
    /// The revision there, which replacing it is pinned to.
    pub digest: String,
    /// Whether the user saved that one from PolyWright, from another
    /// agent or project.
    pub saved: bool,
}

/// Where an agent a project lists comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// It ships with PolyWright.
    BuiltIn,
    /// It was made for this project.
    Project,
    /// It is for every project: installed in Leviath, or saved from a
    /// project.
    Installed,
}

impl Origin {
    /// Where it comes from, in a few plain words.
    pub fn words(self) -> &'static str {
        match self {
            Self::BuiltIn => "Built in",
            Self::Project => "This project",
            Self::Installed => "For every project",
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
        assert_eq!(Origin::Installed.words(), "For every project");
    }

    #[test]
    fn a_saved_agent_reads_its_hookup_and_where_it_came_from() {
        let mut saved = SavedAgent {
            digest: "d".to_string(),
            project: "/work/game".to_string(),
            agent: "artist".to_string(),
            hookup: None,
            source: String::new(),
        };
        assert!(saved.template().is_none() && !saved.is_preset());
        assert!(saved.from("/work/game", "artist"));
        assert!(!saved.from("/work/game", "other") && !saved.from("/else", "artist"));
        let preset = Hookup::new(
            "artist",
            "Artist",
            "polywright-make-image",
            crate::kind::KindId::new("shot").unwrap(),
        );
        saved.hookup = Some(preset.to_toml());
        assert!(saved.is_preset());
        let copy = Hookup::new(
            "artist",
            "Artist",
            "artist",
            crate::kind::KindId::new("shot").unwrap(),
        );
        saved.hookup = Some(copy.to_toml());
        assert_eq!(saved.template().unwrap().blueprint, "artist");
        assert!(!saved.is_preset());
        saved.hookup = Some("not a hookup".to_string());
        assert!(saved.template().is_none());
    }
}
