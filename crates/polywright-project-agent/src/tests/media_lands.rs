//! A media agent's file lands, or its task says what is missing, on the
//! Music Composer of a real project setup: its compose stage made a 744 KB
//! mp3 that Leviath kept, its report stage's answer named no file, and the
//! task said "succeeded, no files changed" with nothing in the project.

use polywright_backend::TaskEvent;
use polywright_core::capability::ModelInfo;
use polywright_core::clock::Timestamp;
use polywright_core::kind::KindRef;
use polywright_core::specialist::{ProjectSpecialist, SPECIALIST_SCHEMA};
use polywright_core::store::StateStore;
use polywright_core::task::{RunOutput, TaskResult, TaskStatus};
use polywright_core::{Event, TaskId};
use serde_json::{Value, json};

use super::following::running_in;
use super::kinds::*;
use super::support::*;

/// The project's sound kind, as the setup made it.
pub(crate) const SOUND: &str = r#"
id = "sound"
name = "Sound"
description = "A piece of music, a sound effect or ambience."
[[parts]]
name = "audio"
accepts = ["audio/*"]
[layout]
folder = "sounds"
file = "{id}-{slot}.{ext}"
"#;

/// The composer's graph as its creator designed it, trimmed: a brief on
/// Muse Spark, music on Lyria in a stage that routes nothing, and a report
/// that hands back only text.
fn composer_graph() -> Value {
    json!({
        "entry": "brief",
        "inputs": [task_input()],
        "layout": layout(vec![
            pinned("task"),
            pinned("brief"),
            pinned("findings"),
            json!({"name": "conversation", "kind": {"kind": "sliding_window", "max_items": 40}, "budget": "30%"}),
        ]),
        "stages": [
            {"name": "brief", "tools": ["read_file", "context_append"],
             "model": {"models": [{"model": "muse-spark-1.3"}]}},
            {"name": "compose", "tools": [],
             "model": {"models": [{"model": "lyria-3-clip-preview"}]}},
            {"name": "report", "mode": "output", "allow_complete": true,
             "require_output": true, "tools": ["submit_output"],
             "model": {"models": [{"model": "muse-spark-1.3"}]},
             "output": {"format": "markdown",
                        "instructions": "Sections, in order: Composed; File and links."}},
        ],
        "edges": [
            {"name": "compose", "from": "brief", "to": "compose",
             "gate": {"require_regions": ["brief"], "message": "Write the brief."}},
            {"name": "verify", "from": "compose", "to": "report"},
        ],
    })
}

pub(crate) fn composer() -> ProjectSpecialist {
    ProjectSpecialist {
        schema: SPECIALIST_SCHEMA,
        id: "composer".to_string(),
        name: "Music Composer".to_string(),
        description: "Composes level music as Sound items.".to_string(),
        read_only: false,
        focus: None,
        needs: Vec::new(),
        consumes: Vec::new(),
        produces: vec![KindRef {
            kind: kind("sound"),
            slot: Some("audio".to_string()),
        }],
        route: None,
        regions: Vec::new(),
        model_reason: "Lyria makes music.".to_string(),
        graph: composer_graph(),
        stages: Vec::new(),
        roles: Vec::new(),
        created_at: Timestamp::now(),
    }
}

pub(crate) fn lyria() -> ModelInfo {
    ModelInfo {
        provider: "google".to_string(),
        model: "lyria-3-clip-preview".to_string(),
        display_name: None,
        input_types: vec!["text/*".to_string()],
        output_types: vec!["text/*".to_string(), "audio/*".to_string()],
        supports_tools: false,
        context_window: None,
        configured: true,
        pricing: None,
    }
}

/// [`timed_sound`] asking `seconds`.
pub(crate) fn timed_sound_of(seconds: u32) -> String {
    format!(
        "{}\ncontract = \"audio@1\"\nspec = {{ seconds = {seconds}, loop = true }}\n[layout]{}",
        SOUND.split("[layout]").next().unwrap(),
        SOUND.split("[layout]").nth(1).unwrap()
    )
}

/// The run ends with `summary` as its answer, handing back `outputs`.
pub(crate) fn finish(h: &Harness, task: &TaskId, summary: &str, outputs: Vec<RunOutput>) {
    running_in(h, task, "Music-Composer-1793005905-57702a5df581", "report");
    h.rig.backend.emit(
        task,
        TaskEvent::Finished {
            task: task.clone(),
            status: TaskStatus::Succeeded,
            result: Some(TaskResult {
                summary: summary.to_string(),
                outputs,
                ..TaskResult::default()
            }),
        },
    );
}

/// A report whose check passed, with `report` its words.
pub(crate) fn passed(report: &str) -> String {
    serde_json::json!({"verdict": "pass", "findings": [], "report": report, "beyond_focus": []})
        .to_string()
}

/// The task's record once it has ended.
pub(crate) fn ended(h: &mut Harness, task: &TaskId) -> polywright_core::task::TaskRecord {
    let task = task.clone();
    h.until("the task ends", &|seen: &[Event]| {
        seen.iter().any(|e| {
            matches!(e, Event::TaskUpdated(record)
                if record.id == task && record.status.is_terminal()
                    && record.result.is_some())
        })
    });
    let saved = h.rig.store.inner.load_tasks().unwrap();
    saved.into_iter().find(|record| record.id == task).unwrap()
}
