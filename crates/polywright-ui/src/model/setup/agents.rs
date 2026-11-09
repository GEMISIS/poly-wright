//! PolyWright's agents in Leviath, as the worker last said: read only when
//! the user asks, and brought up to date only by their buttons.

use std::collections::BTreeSet;

use polywright_core::blueprints::{AgentBlueprint, BlueprintState};

/// What the window knows of PolyWright's built-in agents in Leviath.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct AgentsInLeviath {
    /// Each built-in, where it stands, or why that couldn't be read;
    /// `None` until the user asked.
    pub(crate) rows: Option<Result<Vec<AgentBlueprint>, String>>,
    /// Whether a check was asked for and has not been answered.
    pub(crate) checking: bool,
    /// The blueprints being installed or replaced, by name.
    pub(crate) installing: BTreeSet<String>,
}

impl AgentsInLeviath {
    /// The worker said where each stands, answering the install of
    /// `installed` (`None`: a check): only what it answers stops waiting.
    pub(crate) fn arrived(
        &mut self,
        rows: Result<Vec<AgentBlueprint>, String>,
        installed: Option<&str>,
    ) {
        self.rows = Some(rows);
        match installed {
            Some(name) => {
                self.installing.remove(name);
            }
            None => self.checking = false,
        }
    }

    /// The rows an "Update all" updates: every outdated one the user did
    /// not keep, and is not being updated already.
    pub(crate) fn outdated(&self) -> Vec<&AgentBlueprint> {
        self.attention()
            .into_iter()
            .filter(|row| row.state == BlueprintState::Outdated)
            .filter(|row| !self.installing.contains(&row.name))
            .collect()
    }

    /// The worker stopped: nothing it was doing will be answered.
    pub(crate) fn worker_stopped(&mut self) {
        self.checking = false;
        self.installing.clear();
    }

    /// The rows that want the user: an update, or a copy changed outside
    /// PolyWright that they have not chosen to keep. A missing one installs
    /// itself the first time its agent runs.
    pub(crate) fn attention(&self) -> Vec<&AgentBlueprint> {
        let rows = self.rows.as_ref().and_then(|rows| rows.as_ref().ok());
        rows.into_iter()
            .flatten()
            .filter(|row| row.state.overwrites() && !row.kept)
            .collect()
    }

    /// How many rows are up to date, out of how many.
    pub(crate) fn current(&self) -> Option<(usize, usize)> {
        let rows = self.rows.as_ref()?.as_ref().ok()?;
        let current = rows
            .iter()
            .filter(|row| row.state == BlueprintState::Current)
            .count();
        Some((current, rows.len()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn row(name: &str, state: BlueprintState, kept: bool) -> AgentBlueprint {
        AgentBlueprint {
            name: name.to_string(),
            agent: name.to_string(),
            state,
            kept,
            installed_version: None,
            installed_digest: None,
            changes: Vec::new(),
        }
    }

    #[test]
    fn rows_that_would_replace_something_want_the_user_unless_kept() {
        let mut agents = AgentsInLeviath {
            checking: true,
            installing: ["a".to_string()].into(),
            ..AgentsInLeviath::default()
        };
        assert!(agents.attention().is_empty());
        assert_eq!(agents.current(), None);
        agents.arrived(
            Ok(vec![
                row("a", BlueprintState::Current, false),
                row("b", BlueprintState::Outdated, false),
                row("c", BlueprintState::Modified, true),
                row("d", BlueprintState::Missing, false),
                row("e", BlueprintState::Outdated, false),
                row("f", BlueprintState::Modified, false),
            ]),
            None,
        );
        assert!(!agents.checking);
        assert!(
            agents.installing.contains("a"),
            "a check answers no install"
        );
        agents.installing.insert("e".to_string());
        let outdated: Vec<&str> = agents.outdated().iter().map(|r| r.name.as_str()).collect();
        assert_eq!(outdated, ["b"]);
        agents.checking = true;
        agents.arrived(Ok(Vec::new()), Some("e"));
        assert!(agents.checking, "an install answers no check");
        assert!(!agents.installing.contains("e"));
        assert!(agents.installing.contains("a"));
        agents.arrived(
            Ok(vec![
                row("a", BlueprintState::Current, false),
                row("b", BlueprintState::Outdated, false),
                row("c", BlueprintState::Modified, true),
                row("d", BlueprintState::Missing, false),
            ]),
            Some("a"),
        );
        assert!(agents.installing.is_empty());
        let names: Vec<&str> = agents.attention().iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["b"]);
        assert_eq!(agents.current(), Some((1, 4)));
        agents.arrived(Err("down".to_string()), None);
        assert!(agents.attention().is_empty());
        assert_eq!(agents.current(), None);
        agents.checking = true;
        agents.installing.insert("b".to_string());
        agents.worker_stopped();
        assert!(!agents.checking && agents.installing.is_empty());
    }
}
