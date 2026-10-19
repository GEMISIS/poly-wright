//! Specialist tasks: one bounded piece of work, done by one specialist agent.

use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::{ConversationId, TaskId};

/// Where a task stands.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum TaskStatus {
    /// Accepted by PolyWright, not yet handed to the backend.
    Queued,
    /// The backend is starting it.
    Starting,
    /// It is working.
    Running {
        /// The stage it is in, such as `implement`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stage: Option<String>,
    },
    /// It is waiting for the user: an approval, a question, or setup.
    NeedsAttention {
        /// What it is waiting for.
        reason: String,
    },
    /// It finished and did what it set out to do.
    Succeeded,
    /// It stopped with an error.
    Failed {
        /// What went wrong.
        message: String,
    },
    /// It was cancelled.
    Cancelled,
}

impl TaskStatus {
    /// Whether the task can no longer change.
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::Succeeded | Self::Failed { .. } | Self::Cancelled
        )
    }
}

/// What happened to the work a task produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskDisposition {
    /// Not decided yet: the changes wait on the task's branch.
    Pending,
    /// Merged into the project's working branch.
    Applied,
    /// Thrown away.
    Discarded,
}

/// A file a task changed.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ChangedFile {
    /// The path, relative to the project root.
    pub path: String,
    /// How it changed.
    pub change: FileChange,
}

/// How a file changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileChange {
    /// Created.
    Added,
    /// Edited.
    Modified,
    /// Deleted.
    Deleted,
    /// Renamed or otherwise changed.
    Other,
}

/// What a finished task produced.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskResult {
    /// What the specialist says it did.
    pub summary: String,
    /// The files that changed, computed by PolyWright from git, not taken on
    /// the specialist's word.
    #[serde(default)]
    pub changed_files: Vec<ChangedFile>,
    /// Artifacts the specialist named, relative to the task's working copy.
    #[serde(default)]
    pub artifacts: Vec<String>,
    /// What it cost, in millionths of a US dollar, when the backend reports it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_micros: Option<u64>,
    /// Problems PolyWright hit while collecting the result, such as a failed
    /// commit of the task's changes. A task with notes cannot be applied.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

/// Everything PolyWright records about a task, `.polywright/tasks/<id>.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRecord {
    /// The task's id.
    pub id: TaskId,
    /// The conversation that started it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation: Option<ConversationId>,
    /// The specialist doing it, such as `coder`.
    pub specialist: String,
    /// A short title.
    pub title: String,
    /// The bounded request the specialist was given.
    pub instructions: String,
    /// Constraints it must respect.
    #[serde(default)]
    pub constraints: Vec<String>,
    /// The working copy it runs in: the task's git worktree.
    pub workdir: PathBuf,
    /// The git branch holding its changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// The commit the branch started from, so its changes stay readable after
    /// they are applied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    /// When it was created.
    pub created_at: DateTime<Utc>,
    /// Where it stands.
    pub status: TaskStatus,
    /// The backend's own id for the run, such as a Leviath run id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    /// What it produced, once finished.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<TaskResult>,
    /// What happened to its changes.
    pub disposition: TaskDisposition,
    /// How many runs below the task's own run are running now: the
    /// sub-agents its specialist spawned, theirs, and so on down. 0 once the
    /// task has ended.
    #[serde(default)]
    pub sub_agents: u32,
    /// The calls PolyWright allowed for the task without asking, because the
    /// user lets agents run commands without asking, oldest first, each in
    /// a line such as `shell: npm test`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auto_approved: Vec<String>,
}

/// The word of the answer that allows a tool call once.
pub const ALLOW_ONCE: &str = "allow";
/// The word of the answer that allows every later call the request covers,
/// until the task leaves the step it asked in.
pub const ALLOW_STEP: &str = "allow-stage";
/// The word of the answer that allows every later call the request covers,
/// for the rest of the task.
pub const ALLOW_TASK: &str = "allow-run";
/// The word of the answer that refuses a tool call.
pub const DENY: &str = "deny";
/// The word of the answer that refuses a tool call and tells the agent why.
pub const DENY_WITH_NOTE: &str = "deny-feedback";

/// One way a specialist's request can be answered, as the backend lists it:
/// for a tool approval, [`ALLOW_ONCE`], [`ALLOW_STEP`], [`ALLOW_TASK`],
/// [`DENY`] and [`DENY_WITH_NOTE`], each only when the request offers it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AnswerChoice {
    /// The word that answers with it, such as `allow-stage`.
    pub id: String,
    /// The answer as the backend words it.
    pub label: String,
}

impl AnswerChoice {
    /// The choice with word `id`, labelled `label`.
    pub fn new(id: &str, label: &str) -> Self {
        Self {
            id: id.to_string(),
            label: label.to_string(),
        }
    }
}

/// The user's answer to a specialist's request.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskAnswer {
    /// One of the answers the request offers, by its
    /// [`AnswerChoice::id`]. The note goes with a refusal, as why.
    Option {
        /// The answer's word.
        id: String,
        /// Why, for a refusal.
        note: Option<String>,
    },
    /// Yes: allow a tool call once, confirm, or choose the first option. For
    /// a request that asks for words, the note is the answer.
    Allow {
        /// The answer in words, for a request that asks for them.
        note: Option<String>,
    },
    /// No, optionally saying why.
    Deny {
        /// Why, passed to the agent.
        note: Option<String>,
    },
}

impl TaskAnswer {
    /// The answer with word `id` and no note.
    pub fn option(id: &str) -> Self {
        Self::Option {
            id: id.to_string(),
            note: None,
        }
    }

    /// Whether it lets the agent go ahead.
    pub fn allows(&self) -> bool {
        match self {
            Self::Option { id, .. } => !id.starts_with(DENY),
            Self::Allow { .. } => true,
            Self::Deny { .. } => false,
        }
    }
}

/// What became of a message sent to a running task, such as "use port 3000
/// instead".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageDelivery {
    /// It reached the task, which reads it on its next turn.
    Delivered,
    /// The step the task is on does not take messages.
    NotTaking,
    /// The task had already finished.
    Finished,
}

impl MessageDelivery {
    /// What it means, in a few words for the user.
    pub fn words(self) -> &'static str {
        match self {
            Self::Delivered => "Delivered",
            Self::NotTaking => "Its current step doesn't take messages",
            Self::Finished => "It had already finished",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_s_delivery_reads_as_words() {
        assert_eq!(MessageDelivery::Delivered.words(), "Delivered");
        assert_eq!(
            MessageDelivery::NotTaking.words(),
            "Its current step doesn't take messages"
        );
        assert_eq!(MessageDelivery::Finished.words(), "It had already finished");
        let json = serde_json::to_value(MessageDelivery::NotTaking).unwrap();
        assert_eq!(json, serde_json::json!("not_taking"));
    }

    fn every_status() -> [(TaskStatus, bool); 7] {
        [
            (TaskStatus::Queued, false),
            (TaskStatus::Starting, false),
            (
                TaskStatus::Running {
                    stage: Some("implement".to_string()),
                },
                false,
            ),
            (
                TaskStatus::NeedsAttention {
                    reason: "approve npm install".to_string(),
                },
                false,
            ),
            (TaskStatus::Succeeded, true),
            (
                TaskStatus::Failed {
                    message: "tests failed".to_string(),
                },
                true,
            ),
            (TaskStatus::Cancelled, true),
        ]
    }

    fn record() -> TaskRecord {
        TaskRecord {
            id: TaskId("task_1".to_string()),
            conversation: Some(ConversationId("conv_1".to_string())),
            specialist: "coder".to_string(),
            title: "Add a clear button".to_string(),
            instructions: "Add a button that clears done todos".to_string(),
            constraints: vec!["no new dependencies".to_string()],
            workdir: PathBuf::from("/p/.polywright/worktrees/task_1"),
            branch: Some("polywright/task_1".to_string()),
            base: Some("0123abcd".to_string()),
            created_at: DateTime::from_timestamp(1_700_000_000, 0).unwrap(),
            status: TaskStatus::Succeeded,
            run_id: Some("run_9".to_string()),
            result: Some(TaskResult {
                summary: "Added it".to_string(),
                changed_files: vec![
                    ChangedFile {
                        path: "app.js".to_string(),
                        change: FileChange::Modified,
                    },
                    ChangedFile {
                        path: "new.css".to_string(),
                        change: FileChange::Added,
                    },
                ],
                artifacts: vec!["notes.md".to_string()],
                cost_micros: Some(1200),
                notes: vec!["the commit failed: hook rejected it".to_string()],
            }),
            disposition: TaskDisposition::Applied,
            sub_agents: 2,
            auto_approved: vec!["shell: npm test".to_string()],
        }
    }

    #[test]
    fn only_succeeded_failed_and_cancelled_are_terminal() {
        for (status, terminal) in every_status() {
            assert_eq!(status.is_terminal(), terminal, "{status:?}");
        }
    }

    #[test]
    fn statuses_are_tagged_by_state() {
        let json: Vec<String> = every_status()
            .iter()
            .map(|(status, _)| serde_json::to_string(status).unwrap())
            .collect();
        assert_eq!(
            json,
            [
                r#"{"state":"queued"}"#,
                r#"{"state":"starting"}"#,
                r#"{"state":"running","stage":"implement"}"#,
                r#"{"state":"needs_attention","reason":"approve npm install"}"#,
                r#"{"state":"succeeded"}"#,
                r#"{"state":"failed","message":"tests failed"}"#,
                r#"{"state":"cancelled"}"#,
            ]
        );
        let running: TaskStatus = serde_json::from_str(r#"{"state":"running"}"#).unwrap();
        assert_eq!(running, TaskStatus::Running { stage: None });
        assert_eq!(
            serde_json::to_string(&running).unwrap(),
            r#"{"state":"running"}"#
        );
    }

    #[test]
    fn task_records_round_trip() {
        let record = record();
        let json = serde_json::to_string_pretty(&record).unwrap();
        let back: TaskRecord = serde_json::from_str(&json).unwrap();
        assert_eq!(back, record);
        let value = serde_json::to_value(&record).unwrap();
        assert_eq!(value["base"], "0123abcd");
        assert_eq!(
            value["result"]["notes"],
            serde_json::json!(["the commit failed: hook rejected it"])
        );
    }

    #[test]
    fn a_record_written_before_bases_and_notes_still_loads() {
        let mut old = serde_json::to_value(record()).unwrap();
        let fields = old.as_object_mut().unwrap();
        fields.remove("base");
        fields["result"].as_object_mut().unwrap().remove("notes");
        let loaded: TaskRecord = serde_json::from_value(old).unwrap();
        assert_eq!(loaded.base, None);
        assert_eq!(loaded.result.as_ref().unwrap().notes, Vec::<String>::new());
        let mut expected = record();
        expected.base = None;
        expected.result.as_mut().unwrap().notes.clear();
        assert_eq!(loaded, expected);
    }

    #[test]
    fn a_record_without_a_base_or_notes_writes_neither() {
        let mut record = record();
        record.base = None;
        record.result.as_mut().unwrap().notes.clear();
        let value = serde_json::to_value(&record).unwrap();
        assert_eq!(value.get("base"), None);
        assert_eq!(value["result"].get("notes"), None);
    }

    #[test]
    fn a_minimal_record_takes_its_defaults() {
        let json = serde_json::json!({
            "id": "task_2",
            "specialist": "investigator",
            "title": "Look around",
            "instructions": "Find the entry point",
            "workdir": "/p",
            "created_at": "2024-01-01T00:00:00Z",
            "status": {"state": "queued"},
            "disposition": "pending",
        });
        let record: TaskRecord = serde_json::from_value(json).unwrap();
        assert_eq!(record.conversation, None);
        assert_eq!(record.constraints, Vec::<String>::new());
        assert_eq!(record.branch, None);
        assert_eq!(record.base, None);
        assert_eq!(record.run_id, None);
        assert_eq!(record.result, None);
        assert_eq!(record.disposition, TaskDisposition::Pending);
        assert_eq!(record.sub_agents, 0);
    }

    #[test]
    fn a_record_written_before_sub_agents_still_loads_with_none() {
        let mut old = serde_json::to_value(record()).unwrap();
        assert_eq!(old["sub_agents"], 2);
        old.as_object_mut().unwrap().remove("sub_agents");
        let loaded: TaskRecord = serde_json::from_value(old).unwrap();
        assert_eq!(loaded.sub_agents, 0);
    }

    #[test]
    fn calls_allowed_without_asking_are_kept_and_left_out_when_there_are_none() {
        let mut saved = serde_json::to_value(record()).unwrap();
        assert_eq!(
            saved["auto_approved"],
            serde_json::json!(["shell: npm test"])
        );
        saved.as_object_mut().unwrap().remove("auto_approved");
        let loaded: TaskRecord = serde_json::from_value(saved).unwrap();
        assert!(loaded.auto_approved.is_empty());
        let written = serde_json::to_value(&loaded).unwrap();
        assert!(written.get("auto_approved").is_none());
    }

    #[test]
    fn answers_say_whether_they_let_the_agent_go_ahead() {
        let cases = [
            (TaskAnswer::option(ALLOW_ONCE), true),
            (TaskAnswer::option(ALLOW_STEP), true),
            (TaskAnswer::option(ALLOW_TASK), true),
            (TaskAnswer::option(DENY), false),
            (
                TaskAnswer::Option {
                    id: DENY_WITH_NOTE.to_string(),
                    note: Some("tests only".to_string()),
                },
                false,
            ),
            (TaskAnswer::Allow { note: None }, true),
            (TaskAnswer::Deny { note: None }, false),
        ];
        for (answer, allows) in cases {
            assert_eq!(answer.allows(), allows, "{answer:?}");
            let json = serde_json::to_string(&answer).unwrap();
            assert_eq!(serde_json::from_str::<TaskAnswer>(&json).unwrap(), answer);
        }
        let choice = AnswerChoice::new(ALLOW_STEP, "Allow for this stage");
        assert_eq!(choice.id, "allow-stage");
        assert_eq!(choice.label, "Allow for this stage");
    }

    #[test]
    fn an_empty_result_has_no_files_and_no_cost() {
        let result: TaskResult = serde_json::from_str(r#"{"summary":"done"}"#).unwrap();
        assert_eq!(
            result,
            TaskResult {
                summary: "done".to_string(),
                ..TaskResult::default()
            }
        );
        assert_eq!(
            serde_json::to_string(&result).unwrap(),
            r#"{"summary":"done","changed_files":[],"artifacts":[]}"#
        );
    }

    #[test]
    fn changes_and_dispositions_serialize_in_snake_case() {
        let changes: Vec<String> = [
            FileChange::Added,
            FileChange::Modified,
            FileChange::Deleted,
            FileChange::Other,
        ]
        .iter()
        .map(|change| serde_json::to_string(change).unwrap())
        .collect();
        assert_eq!(
            changes,
            [r#""added""#, r#""modified""#, r#""deleted""#, r#""other""#]
        );
        assert_eq!(
            serde_json::to_string(&TaskDisposition::Discarded).unwrap(),
            r#""discarded""#
        );
    }
}
