//! Leviath's words for a run that ended without its output, said plainly.

use polywright_core::report::CodeReport;
use serde_json::json;

use super::*;

#[test]
fn leviaths_words_for_an_ending_without_output_are_replaced() {
    let said = "ran out of replies before submitting";
    let run = format!("{RUN_WITHOUT_OUTPUT}; {STAGE_NEVER_SUBMITTED}");
    assert_eq!(reword(&run, said), said);
    assert_eq!(
        reword(&format!("stage summary: {STAGE_NEVER_SUBMITTED}"), said),
        format!("stage summary: {said}")
    );
    assert_eq!(
        reword(&format!("panel-1: {WORKER_WITHOUT_OUTPUT}"), said),
        format!("panel-1: {said}")
    );
    assert_eq!(reword("API error: 404", said), "API error: 404");
}

#[test]
fn a_run_that_ended_without_its_output_says_so_plainly() {
    let leviath = format!("{RUN_WITHOUT_OUTPUT}; {STAGE_NEVER_SUBMITTED}");
    assert_eq!(
        plain(
            TaskStatus::Failed { message: leviath },
            &RefusedOutput::default()
        ),
        TaskStatus::Failed {
            message: RUN_ENDED.to_string()
        }
    );
    assert_eq!(
        plain(TaskStatus::Succeeded, &RefusedOutput::default()),
        TaskStatus::Succeeded
    );
}

/// Live run 15's coder, as its task's failure read: its nine submissions
/// passed the report's fields as the tool's arguments, with prose as
/// `content`, which Leviath read as the JSON.
const RUN15: &str = "the run finished without the final output it requires; stage 'summary' \
                     submitted 9 times, every submission was refused; last refusal: [error] the \
                     final output is not valid json: expected value at line 1 column 1";

/// A refusal record for a graph whose output stage declares the coder's
/// report, after calls that sent `keys`.
fn refused(keys: &[&str]) -> RefusedOutput {
    let graph = json!({"stages": [
        {"name": "work", "mode": "agent"},
        {"name": "summary", "mode": "output", "output": {"schema": CodeReport::schema()}},
    ]});
    let mut refused = RefusedOutput::default();
    declare(&mut refused, &graph);
    refused.keys.extend(keys.iter().map(|key| key.to_string()));
    refused
}

fn failed(message: &str) -> TaskStatus {
    TaskStatus::Failed {
        message: message.to_string(),
    }
}

#[test]
fn arguments_holding_the_schema_s_fields_name_the_fix() {
    let sent = ["beyond_focus", "blocked", "caveats", "content", "files"];
    assert_eq!(
        plain(failed(RUN15), &refused(&sent)),
        failed(&format!("{RUN15}; {FIELDS_AS_ARGUMENTS}"))
    );
}

#[test]
fn arguments_showing_nothing_of_the_schema_leave_the_failure_as_it_is() {
    // Only `content`, which every call has: Leviath's own words already
    // say every submission was refused, and show the last refusal.
    assert_eq!(plain(failed(RUN15), &refused(&["content"])), failed(RUN15));
    assert_eq!(
        plain(failed(RUN15), &RefusedOutput::default()),
        failed(RUN15)
    );
}

#[test]
fn the_fix_needs_every_submission_refused_as_not_json() {
    let sent = refused(&["files"]);
    let other = format!("{EVERY_REFUSED}; last refusal: [error] missing field `verdict`");
    assert_eq!(with_fix(&other, &sent), other);
    let never = format!("{RUN_WITHOUT_OUTPUT}; {NOT_JSON}");
    assert_eq!(with_fix(&never, &sent), never);
}

#[test]
fn only_an_output_stage_declares_fields() {
    let mut refused = RefusedOutput::default();
    declare(
        &mut refused,
        &json!({"stages": [
            {"mode": "agent", "output": {"schema": {"properties": {"files": {}}}}},
            {"mode": "output", "output": {"format": "markdown"}},
        ]}),
    );
    refused.keys.insert("files".to_string());
    assert!(!sent_fields(&refused));
}
