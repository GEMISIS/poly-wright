use serde_json::json;

use super::*;

#[test]
fn a_last_run_says_how_it_ended_when_and_a_failure_s_error_lines() {
    let last = |status: &str, errors: Value| {
        json!({"status": status, "ended": "2026-11-13T15:00:00+00:00", "said": "It said",
            "errors": errors})
    };
    let at = "at 2026-11-13T15:00:00+00:00: It said";
    assert_eq!(
        last_run_text(&last("succeeded", json!([]))),
        format!("last run succeeded {at}")
    );
    assert_eq!(
        last_run_text(&last("failed", json!(["boom", "and more"]))),
        format!("last run failed {at}; its error lines:\n    boom\n    and more")
    );
    assert_eq!(
        last_run_text(&last("cancelled", json!([]))),
        format!("last run was stopped {at}")
    );
    assert_eq!(
        last_run_text(&last("timed_out", json!(["slow"]))),
        format!("last run ran out of time {at}; its error lines:\n    slow")
    );
    // A run that succeeded says no error lines; a record from another
    // version says its status as it is.
    assert_eq!(
        last_run_text(&last("succeeded", json!(["noise"]))),
        format!("last run succeeded {at}")
    );
    assert_eq!(
        last_run_text(&json!({"status": "lost"})),
        "last run lost at : "
    );
}
