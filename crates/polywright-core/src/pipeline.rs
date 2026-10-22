//! A panel designer task's plan and progress, kept while it runs so that a
//! restart picks it up where it was (contract §17.8): its planner still
//! running is followed, a plan already in starts (or waits for) its builder,
//! and a builder mid-way goes on popping panels in. Nothing restarts from
//! scratch, and no panel is brought in twice.
//!
//! One record per task lives in `.polywright/local/pipelines/<task>.json`,
//! which is git ignored (it belongs to this machine), from the planner's
//! start until the task ends. Every field is optional on disk.

use serde::{Deserialize, Serialize};

use crate::TaskId;

/// The folder the plans live in, relative to `.polywright/`.
pub const PIPELINES_DIR: &str = "local/pipelines";

/// Where a panel designer task stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanPhase {
    /// Its planner runs.
    #[default]
    Planning,
    /// Its plan is in, and its builder waits to start.
    Planned,
    /// Its builder runs.
    Building,
}

/// A panel the builder brought in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BuiltPanel {
    /// Its id.
    pub id: String,
    /// Its title.
    pub title: String,
    /// Whether it has landed in the project.
    pub landed: bool,
}

/// A panel designer task's plan and progress.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelPlan {
    /// The task.
    pub task: TaskId,
    /// Where it stands.
    pub phase: PlanPhase,
    /// Whether its builder waits: a new project's starting panels wait for
    /// the scaffold to land.
    pub hold: bool,
    /// Whether the user asked for it.
    pub asked: bool,
    /// The planner's run, once the backend took it.
    pub planner_run: Option<String>,
    /// The builder's run, once the backend took it.
    pub builder_run: Option<String>,
    /// The planner's briefs, one per panel, as it wrote them.
    pub briefs: Vec<serde_json::Value>,
    /// The panels built so far, in the order they were built.
    pub built: Vec<BuiltPanel>,
    /// The builder's workers whose panel is in, by run, so their answers
    /// are not brought in again.
    pub workers: Vec<String>,
    /// What the planner said the user should know about its plan, such as
    /// a step a panel needs before it shows anything; said again when the
    /// task ends.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub notes: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_reads_back_and_tolerates_what_it_does_not_know() {
        let plan = PanelPlan {
            task: TaskId("task_1".to_string()),
            phase: PlanPhase::Building,
            hold: true,
            asked: true,
            planner_run: Some("run_p".to_string()),
            builder_run: Some("run_b".to_string()),
            briefs: vec![serde_json::json!({"id": "pipeline"})],
            built: vec![BuiltPanel {
                id: "pipeline".to_string(),
                title: "Pipeline".to_string(),
                landed: true,
            }],
            workers: vec!["run_w".to_string()],
            notes: "The view needs a client first.".to_string(),
        };
        let json = serde_json::to_string(&plan).unwrap();
        assert!(json.contains("\"phase\":\"building\""));
        assert_eq!(serde_json::from_str::<PanelPlan>(&json).unwrap(), plan);
        // A plan with nothing to say keeps no notes on disk.
        let quiet = PanelPlan {
            notes: String::new(),
            ..plan
        };
        assert!(!serde_json::to_string(&quiet).unwrap().contains("notes"));
        let later: PanelPlan =
            serde_json::from_str(r#"{"task": "task_2", "later": 1, "built": [{"id": "a"}]}"#)
                .unwrap();
        assert_eq!(later.task.0, "task_2");
        assert_eq!(later.phase, PlanPhase::Planning);
        assert_eq!(later.built[0].title, "");
    }
}
