//! A project agent's verdict on its own work.

use super::*;

/// The Sprite Artist's report from a real slice, trimmed: its check found
/// no sheet it could verify.
const SPRITE_REPORT: &str = "## Sprites\nFAIL — no verified sheet. Candidates are 4960x496 webp \
    strips on solid magenta #FF00FF, not keyed to transparent.\n\n## Style\nPartial pass.";

#[test]
fn a_failed_verdict_says_what_failed_and_a_pass_says_nothing() {
    let report =
        format!("Verdict: FAIL - no verified sheet (magenta background)\n\n{SPRITE_REPORT}");
    assert_eq!(
        failed(&report).as_deref(),
        Some("The agent's own check of its work failed: no verified sheet (magenta background)")
    );
    assert_eq!(
        failed("## Report\n**Verdict:** failed: wrong frame size").as_deref(),
        Some("The agent's own check of its work failed: wrong frame size")
    );
    assert_eq!(
        failed("> verdict: FAIL").as_deref(),
        Some("The agent's own check of its work failed.")
    );
    assert_eq!(failed("Verdict: PASS\n\n## Composed\nA loop."), None);
    assert_eq!(failed("Verdict: `FAILSAFE` engaged"), None);
    // Words in a report's own sections are not its verdict.
    assert_eq!(failed(SPRITE_REPORT), None);
    assert_eq!(failed("Ver"), None);
    assert_eq!(failed("Verdict:"), None);
}

#[test]
fn each_reporting_output_stage_is_asked_for_its_verdict_once() {
    let mut graph = json!({"stages": [
        {"name": "brief"},
        {"name": "report", "mode": "output", "output": {"format": "markdown",
            "instructions": " Sections: Made; Checks. "}},
        {"name": "bare", "mode": "output"},
        {"name": "draw", "mode": "output",
            "output": {"artifacts": [{"name": "image", "mime_type": "image/*"}]}},
    ]});
    assert!(ask(&mut graph));
    assert_eq!(
        graph["stages"][1]["output"]["instructions"],
        format!("{VERDICT_RULE} Sections: Made; Checks.")
    );
    assert_eq!(graph["stages"][2]["output"]["instructions"], VERDICT_RULE);
    assert_eq!(graph["stages"][0].get("output"), None);
    assert_eq!(graph["stages"][3]["output"].get("instructions"), None);
    let asked = graph.clone();
    assert!(!ask(&mut graph), "already asked");
    assert_eq!(graph, asked);
    assert!(!ask(&mut json!({})));
}
