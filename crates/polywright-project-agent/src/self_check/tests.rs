//! A project agent's verdict on its own work, in fields.

use polywright_core::report::{Finding, Verdict};

use super::*;
use serde_json::{Value, json};

/// A report answering in fields: `verdict`, with `findings`.
pub(crate) fn answer(verdict: &str, findings: &[(&str, &str, &str)]) -> String {
    let findings: Vec<Value> = findings
        .iter()
        .map(|(part, problem, fix)| json!({"part": part, "problem": problem, "fix": fix}))
        .collect();
    json!({
        "verdict": verdict,
        "findings": findings,
        "report": "## Made\nThe sheet.",
        "beyond_focus": [],
    })
    .to_string()
}

#[test]
fn only_the_verdict_field_says_a_check_failed_and_no_verdict_is_a_failure() {
    // Prose is never read for a verdict: a "Verdict:" line, in any form, is
    // no verdict at all, and fails the task.
    for prose in [
        "Verdict: PASS\n\n## Composed\nA loop.",
        "**Verdict**: FAIL",
        "Verdict: \u{274c} FAIL",
        "Verdict: partial pass",
        "## Report\nAll good.",
        "",
    ] {
        let mut result = TaskResult {
            summary: prose.to_string(),
            ..TaskResult::default()
        };
        read(&mut result);
        assert_eq!(result.report, None, "{prose}");
        assert_eq!(failure(&result).as_deref(), Some(NO_VERDICT), "{prose}");
    }
    // A pass in its field passes, and its report is the summary.
    let mut passed = TaskResult {
        summary: answer("pass", &[]),
        ..TaskResult::default()
    };
    read(&mut passed);
    assert_eq!(passed.summary, "## Made\nThe sheet.");
    assert_eq!(failure(&passed), None);
    // A fail says what its check found.
    let mut failed = TaskResult {
        summary: answer("fail", &[("frog's sheet", "Two hop frames.", "Draw four.")]),
        ..TaskResult::default()
    };
    read(&mut failed);
    let Some(TaskReport::Checked(report)) = &failed.report else {
        panic!("a checked report: {:?}", failed.report)
    };
    assert_eq!(report.verdict, Verdict::Fail);
    assert_eq!(
        report.findings,
        [Finding {
            part: "frog's sheet".to_string(),
            problem: "Two hop frames.".to_string(),
            fix: "Draw four.".to_string(),
        }]
    );
    assert_eq!(
        failure(&failed).as_deref(),
        Some(
            "The agent's own check of its work failed: frog's sheet: Two hop frames (fix: Draw \
             four)."
        )
    );
    // A run that hands back the files its media stage made is judged by what
    // lands, not by a verdict.
    let handed = TaskResult {
        artifacts: vec!["art/frog.png".to_string()],
        ..TaskResult::default()
    };
    assert_eq!(failure(&handed), None);
}

/// A usable picture was thrown away because its agent's own check found a
/// detail off: a part that landed holding its contract is kept, and what
/// the check found leads the summary.
#[test]
fn a_part_that_landed_holding_its_contract_is_kept_with_what_its_check_found() {
    let failed = || {
        let mut result = TaskResult {
            summary: answer(
                "fail",
                &[(
                    "frame's picture",
                    "The wave is beside the path.",
                    "Draw it over.",
                )],
            ),
            ..TaskResult::default()
        };
        read(&mut result);
        result
    };
    // Nothing landed that holds: the verdict stands.
    let mut stands = failed();
    keep_held(&mut stands, false);
    assert!(failure(&stands).is_some());
    assert_eq!(stands.summary, "## Made\nThe sheet.");
    // It landed and holds: kept, a pass, its findings said first.
    let mut kept = failed();
    keep_held(&mut kept, true);
    assert_eq!(failure(&kept), None);
    assert_eq!(
        kept.summary,
        format!(
            "{KEPT_TO_JUDGE}\nThe agent's own check of its work failed: frame's picture: The wave \
             is beside the path (fix: Draw it over).\n\n\
             ## Made\nThe sheet."
        )
    );
    // A pass is left as it is, and so is an answer with no verdict.
    let mut passed = TaskResult {
        summary: answer("pass", &[]),
        ..TaskResult::default()
    };
    read(&mut passed);
    keep_held(&mut passed, true);
    assert_eq!(passed.summary, "## Made\nThe sheet.");
    let mut prose = TaskResult {
        summary: "All good.".to_string(),
        ..TaskResult::default()
    };
    keep_held(&mut prose, true);
    assert_eq!(prose.summary, "All good.");
    assert_eq!(failure(&prose).as_deref(), Some(NO_VERDICT));
}
