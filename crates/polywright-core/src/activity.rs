//! Activities: the units of work the shell shows as running.
//!
//! Every piece of work that takes time, from scanning a project to an agent
//! run, is reported as an activity so the user can always see what is in
//! flight. The worker announces an activity when it starts and again when it
//! finishes; the UI owns the clock and decides how long finished ones linger.

use serde::{Deserialize, Serialize};

/// Identifies one activity for its whole life.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ActivityId(pub u64);

/// What kind of work an activity is, which decides how the shell presents it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityKind {
    /// Work the shell does for itself, such as scanning the project.
    Background,
    /// An agent at work: a Project Agent turn or a specialist run.
    Agent,
}

/// How an activity ended.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityOutcome {
    /// It finished and did what it set out to do.
    Succeeded,
    /// It stopped with an error.
    Failed {
        /// What went wrong, in words the user can act on.
        message: String,
    },
    /// The user, or PolyWright on their behalf, stopped it.
    Cancelled,
}

/// Hands out activity ids that are unique within one worker.
#[derive(Debug, Default)]
pub struct ActivityIds {
    last: u64,
}

impl ActivityIds {
    /// The next unused id. Ids start at 1 and only increase.
    pub fn allocate(&mut self) -> ActivityId {
        self.last += 1;
        ActivityId(self.last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_start_at_one_and_increase() {
        let mut ids = ActivityIds::default();
        assert_eq!(ids.allocate(), ActivityId(1));
        assert_eq!(ids.allocate(), ActivityId(2));
    }

    #[test]
    fn outcomes_serialize_in_snake_case() {
        let failed = ActivityOutcome::Failed {
            message: "disk full".to_string(),
        };
        assert_eq!(
            serde_json::to_string(&failed).unwrap(),
            r#"{"failed":{"message":"disk full"}}"#
        );
        assert_eq!(
            serde_json::to_string(&ActivityKind::Background).unwrap(),
            r#""background""#
        );
    }
}
