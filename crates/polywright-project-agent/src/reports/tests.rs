//! A finished task's answer, read into its fields.

use std::path::PathBuf;

use polywright_core::TaskId;
use polywright_core::clock::Timestamp;
use polywright_core::report::{CheckedReport, Outcome};
use polywright_core::store::StateStore;
use polywright_core::task::{TaskDisposition, TaskStatus};
use serde_json::json;

use super::*;
use crate::tests::routing::mine;
use crate::tests::support::*;

/// A finished task of `specialist`'s.
fn record(specialist: &str) -> TaskRecord {
    TaskRecord {
        id: TaskId("task_r".to_string()),
        conversation: None,
        specialist: specialist.to_string(),
        title: "Fix the dialog".to_string(),
        instructions: "Fix the save dialog.".to_string(),
        constraints: Vec::new(),
        workdir: PathBuf::new(),
        branch: None,
        base: None,
        created_at: Timestamp::now(),
        status: TaskStatus::Succeeded,
        run_id: None,
        result: None,
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
        runs_as: None,
        inputs: Default::default(),
        refused: Default::default(),
        never_launched: false,
    }
}

/// The coder's answer, in its fields.
fn coded() -> String {
    let step = |outcome: &str| json!({"outcome": outcome, "command": "make test", "detail": ""});
    json!({
        "outcome": "The dialog saves.",
        "files": [{"path": "src/dialog.rs", "what": "Saves."}],
        "verified": {
            "build": step("passed"),
            "tests": step("passed"),
            "run": step("not_run"),
            "exercise": step("failed"),
        },
        "beyond_focus": [{"path": "src/core.rs", "why": "Its save path was wrong."}],
        "blocked": [],
        "caveats": [],
    })
    .to_string()
}

#[test]
fn the_coder_s_answer_is_read_into_its_fields_and_said_in_words() {
    let unit = Rig::new(Vec::new()).unit();
    let mut result = TaskResult {
        summary: coded(),
        ..TaskResult::default()
    };
    unit.service
        .read_report(&record(CODER), &TaskStatus::Succeeded, &mut result);
    let Some(TaskReport::Code(report)) = &result.report else {
        panic!("a code report: {:?}", result.report)
    };
    assert_eq!(report.verified.exercise.outcome, Outcome::Failed);
    assert_eq!(result.beyond_focus()[0].path, "src/core.rs");
    assert_eq!(result.summary, report.said());
    assert!(result.summary.starts_with("The dialog saves."));
    // An answer that is not one is left as it is: nothing is read out of
    // its prose.
    let prose = "Done.\n## Beyond the focus\nsrc/core.rs";
    let mut plain = TaskResult {
        summary: prose.to_string(),
        ..TaskResult::default()
    };
    unit.service
        .read_report(&record(CODER), &TaskStatus::Succeeded, &mut plain);
    assert_eq!((plain.summary.as_str(), plain.report), (prose, None));
}

#[test]
fn a_cancelled_run_has_no_report_to_read() {
    let unit = Rig::new(Vec::new()).unit();
    let mut result = TaskResult {
        summary: "{\"partial\":".to_string(),
        ..TaskResult::default()
    };
    unit.service
        .read_report(&record(CODER), &TaskStatus::Cancelled, &mut result);
    assert_eq!(
        (result.summary.as_str(), result.report),
        ("{\"partial\":", None)
    );
}

#[test]
fn a_project_agent_s_answer_is_its_checked_report_and_others_are_left_alone() {
    let unit = Rig::new(Vec::new()).unit();
    unit.rig
        .store
        .inner
        .save_specialist(&mine("tidy", Vec::new(), false))
        .unwrap();
    let answer = json!({
        "verdict": "pass",
        "findings": [],
        "report": "## Tidied",
        "beyond_focus": [],
    })
    .to_string();
    let mut result = TaskResult {
        summary: answer.clone(),
        ..TaskResult::default()
    };
    unit.service
        .read_report(&record("tidy"), &TaskStatus::Succeeded, &mut result);
    assert_eq!(result.summary, "## Tidied");
    assert_eq!(
        result.report,
        Some(TaskReport::Checked(CheckedReport::parse(&answer).unwrap()))
    );
    // The investigator answers in prose, read by people.
    let mut investigated = TaskResult {
        summary: answer.clone(),
        ..TaskResult::default()
    };
    unit.service.read_report(
        &record("investigator"),
        &TaskStatus::Succeeded,
        &mut investigated,
    );
    assert_eq!((investigated.summary, investigated.report), (answer, None));
}
