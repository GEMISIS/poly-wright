//! Tests for the bug report and crash report types.

use super::*;

fn item(kind: BundleItemKind, selected_by_default: bool) -> BundleItem {
    BundleItem {
        kind,
        label: String::new(),
        detail: String::new(),
        size_bytes: None,
        sensitive: false,
        selected_by_default,
    }
}

#[test]
fn a_report_starts_with_its_defaults_and_what_it_was_opened_for_never_a_conversation() {
    let crashes = ["c1".to_string()];
    let runs = [TaskId("task_1".to_string())];
    let chosen = |kind, default| item(kind, default).starts_chosen(&crashes, &runs);
    assert!(chosen(BundleItemKind::AppLogs, true));
    assert!(!chosen(BundleItemKind::Settings, false));
    assert!(chosen(BundleItemKind::CrashReport("c1".to_string()), false));
    assert!(!chosen(
        BundleItemKind::CrashReport("c2".to_string()),
        false
    ));
    assert!(chosen(run(), false));
    let other = BundleItemKind::Run {
        run: "run_2".to_string(),
        task: None,
        title: "Untracked".to_string(),
    };
    assert!(!chosen(other.clone(), false));
    assert!(!chosen(conversation(), true));
    let kinds = [
        run(),
        other,
        BundleItemKind::CrashReport("c1".to_string()),
        BundleItemKind::AppLogs,
    ];
    assert_eq!(runs_in(&kinds), [TaskId("task_1".to_string())]);
    assert_eq!(crashes_in(&kinds), ["c1"]);
}

fn run() -> BundleItemKind {
    BundleItemKind::Run {
        run: "run_1".to_string(),
        task: Some(TaskId("task_1".to_string())),
        title: "Add login".to_string(),
    }
}

fn conversation() -> BundleItemKind {
    BundleItemKind::Conversation {
        id: ConversationId("conv_1".to_string()),
        title: "Planning".to_string(),
    }
}

#[test]
fn runs_and_conversations_are_sensitive_and_only_conversations_need_confirming() {
    for kind in [
        BundleItemKind::SystemInfo,
        BundleItemKind::AppLogs,
        BundleItemKind::CrashReport("c".to_string()),
        BundleItemKind::Settings,
        BundleItemKind::ProjectConfig,
        BundleItemKind::LeviathDiagnostics,
    ] {
        assert!(!kind.is_sensitive(), "{kind:?}");
        assert!(!kind.is_conversation(), "{kind:?}");
    }
    assert!(run().is_sensitive());
    assert!(!run().is_conversation());
    assert!(conversation().is_sensitive());
    assert!(conversation().is_conversation());
}

#[test]
fn item_kinds_are_tagged_on_the_wire() {
    let json = serde_json::to_value(run()).unwrap();
    assert_eq!(json["kind"], "run");
    assert_eq!(json["run"], "run_1");
    let back: BundleItemKind = serde_json::from_value(json).unwrap();
    assert_eq!(back, run());
    let crash = serde_json::to_value(BundleItemKind::CrashReport("c1".to_string()));
    assert!(
        crash.is_err(),
        "a newtype variant cannot be internally tagged"
    );
}

#[test]
fn a_crash_report_round_trips_and_leaves_out_what_it_lacks() {
    let report = CrashReport {
        id: "20261019T143012Z-4f2a".to_string(),
        at: DateTime::from_timestamp(1_800_000_000, 0).unwrap(),
        version: "0.1.0 (development build)".to_string(),
        os: "macos aarch64".to_string(),
        message: UNCLEAN_EXIT.to_string(),
        backtrace: String::new(),
        unclean_exit: true,
        contained: false,
        thread: None,
        location: None,
        log_tail: Vec::new(),
    };
    let json = serde_json::to_value(&report).unwrap();
    assert!(json.get("thread").is_none());
    assert!(json.get("log_tail").is_none());
    let back: CrashReport = serde_json::from_value(json).unwrap();
    assert_eq!(back, report);
}

#[test]
fn a_draft_defaults_to_leaving_the_conversation_and_runs_out() {
    let draft: BugDraft =
        serde_json::from_str(r#"{"title": "Crash", "description": "It broke"}"#).unwrap();
    assert!(!draft.include_conversation);
    assert!(draft.runs.is_empty());
}

#[test]
fn a_request_without_a_display_scale_reads() {
    let request: BundleRequest = serde_json::from_str(
        r#"{"project": null, "items": [{"kind": "system_info"}], "title": "", "description": "x"}"#,
    )
    .unwrap();
    assert_eq!(request.items, [BundleItemKind::SystemInfo]);
    assert_eq!(request.display_scale, None);
}

#[test]
fn percent_encoding_keeps_only_the_unreserved_bytes() {
    assert_eq!(percent_encode("a-Z.0_~"), "a-Z.0_~");
    assert_eq!(percent_encode("a b&c=d/é"), "a%20b%26c%3Dd%2F%C3%A9");
    assert_eq!(percent_encode("#\n"), "%23%0A");
}

#[test]
fn an_issue_url_carries_the_title_and_body() {
    assert_eq!(
        issue_url("It crashed", "Steps:\n1. Open"),
        format!("{ISSUES_URL}?title=It%20crashed&body=Steps%3A%0A1.%20Open")
    );
}

#[test]
fn a_long_body_is_cut_to_fit_and_says_so() {
    let body = "é".repeat(5_000);
    let url = issue_url("T", &body);
    assert!(url.len() <= MAX_ISSUE_URL, "{}", url.len());
    assert!(url.ends_with(&percent_encode(TRUNCATED)));
    // As much of the body as fits is kept: one more character would not.
    let kept = (url.len() - percent_encode(TRUNCATED).len())
        .saturating_sub(format!("{ISSUES_URL}?title=T&body=").len())
        / percent_encode("é").len();
    let one_more = format!("{}{TRUNCATED}", "é".repeat(kept + 1));
    assert!(issue_url_untruncated("T", &one_more).len() > MAX_ISSUE_URL);
}

/// The URL `issue_url` would make without cutting anything.
fn issue_url_untruncated(title: &str, body: &str) -> String {
    format!(
        "{ISSUES_URL}?title={}&body={}",
        percent_encode(title),
        percent_encode(body)
    )
}

#[test]
fn a_long_title_is_cut_too() {
    let url = issue_url(&"t".repeat(1_000), "");
    let title = format!("title={}&", "t".repeat(MAX_ISSUE_TITLE));
    assert!(url.contains(&title), "{url}");
}
