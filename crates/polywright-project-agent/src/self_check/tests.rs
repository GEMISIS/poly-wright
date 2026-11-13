//! A project agent's verdict on its own work, in fields.

use polywright_core::report::{Finding, Verdict};

use super::*;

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

#[test]
fn each_reporting_output_stage_is_held_to_the_verdict_schema_once() {
    let mut graph = json!({"stages": [
        {"name": "brief"},
        {"name": "report", "mode": "output", "output": {"format": "markdown",
            "instructions": " Sections: Made; Checks. "}},
        {"name": "bare", "mode": "output"},
        {"name": "draw", "mode": "output",
            "output": {"artifacts": [{"name": "image", "mime_type": "image/*"}]}},
    ]});
    assert!(hold(&mut graph));
    let report = &graph["stages"][1]["output"];
    assert_eq!(report["format"], VERDICT_FORMAT);
    assert_eq!(report["schema"], CheckedReport::schema());
    assert_eq!(
        report["instructions"],
        format!("{VERDICT_RULE} {VERDICT_SCOPE} Sections: Made; Checks.")
    );
    // It is told to hand its answer in whole, and shown one.
    assert!(VERDICT_RULE.starts_with(polywright_core::report::WHOLE_IN_CONTENT));
    assert_eq!(report["example"], CheckedReport::example());
    let bare = &graph["stages"][2]["output"];
    assert_eq!(
        bare["instructions"],
        format!("{VERDICT_RULE} {VERDICT_SCOPE}")
    );
    assert_eq!(bare["schema"], CheckedReport::schema());
    assert_eq!(graph["stages"][0].get("output"), None);
    assert_eq!(graph["stages"][3]["output"].get("schema"), None);
    let held = graph.clone();
    assert!(!hold(&mut graph), "already held");
    assert_eq!(graph, held);
    // A stage whose output was written as something else is held too.
    let mut odd = json!({"stages": [{"name": "report", "mode": "output", "output": "markdown"}]});
    assert!(hold(&mut odd));
    assert_eq!(
        odd["stages"][0]["output"]["schema"],
        CheckedReport::schema()
    );
    assert!(!hold(&mut json!({})));
}

#[test]
fn a_report_held_before_the_verdict_s_scope_was_said_gets_it_once() {
    let lead = format!("{VERDICT_RULE} {VERDICT_SCOPE}");
    // A saved agent's report, held by the rule alone, gets the scope after
    // it, its own sections kept, and never a second rule.
    let older = format!("{VERDICT_RULE} Sections: Made; Checks.");
    assert_eq!(
        held_instructions(&older),
        format!("{lead} Sections: Made; Checks.")
    );
    assert_eq!(held_instructions(VERDICT_RULE), lead);
    assert_eq!(held_instructions(&lead), lead);
    // One held under the rule's older words ("a check failed") is moved on
    // to the rule, never given a second one.
    let oldest = format!("{OLDER_RULE} Sections: Made; Checks.");
    assert_eq!(
        held_instructions(&oldest),
        format!("{lead} Sections: Made; Checks.")
    );
    assert!(VERDICT_RULE.contains("`fail` when a check of it failed"));
    assert!(!OLDER_RULE.contains("a check of it failed"));
}
