use super::*;

#[test]
fn elapsed_time_reads_in_seconds_then_minutes_then_hours() {
    assert_eq!(elapsed_text(0.4), "0 s");
    assert_eq!(elapsed_text(59.9), "59 s");
    assert_eq!(elapsed_text(60.0), "1 min");
    assert_eq!(elapsed_text(3599.0), "59 min");
    assert_eq!(elapsed_text(3600.0 + 5.0 * 60.0), "1 h 05 min");
}

#[test]
fn sub_agents_show_only_while_there_are_some() {
    assert_eq!(sub_agents_text(0), None);
    assert_eq!(sub_agents_text(1).as_deref(), Some("+1 sub-agent"));
    assert_eq!(sub_agents_text(3).as_deref(), Some("+3 sub-agents"));
}

#[test]
fn each_state_has_a_word_a_tone_and_a_line() {
    let failed = TaskStatus::Failed {
        message: "Tests failed\nstack".to_string(),
    };
    let waiting = TaskStatus::NeedsAttention {
        reason: "An approval".to_string(),
    };
    let staged = TaskStatus::Running {
        stage: Some(" implement ".to_string()),
    };
    let cases = [
        (TaskStatus::Queued, "Queued", Tone::Neutral, true),
        (TaskStatus::Starting, "Starting", Tone::Info, true),
        (staged.clone(), "Working", Tone::Info, true),
        (
            TaskStatus::Running { stage: None },
            "Working",
            Tone::Info,
            false,
        ),
        (waiting, "Waiting for you", Tone::Warning, true),
        (TaskStatus::Succeeded, "Done", Tone::Success, false),
        (failed.clone(), "Failed", Tone::Danger, true),
        (TaskStatus::Cancelled, "Cancelled", Tone::Neutral, false),
    ];
    for (status, word, tone, has_line) in cases {
        assert_eq!(status_word(&status), (word, tone), "{status:?}");
        assert_eq!(stage_detail(&status).is_some(), has_line, "{status:?}");
    }
    assert_eq!(stage_detail(&failed).as_deref(), Some("Tests failed"));
    assert_eq!(stage_detail(&staged).as_deref(), Some("implement"));
    let empty = TaskStatus::NeedsAttention {
        reason: String::new(),
    };
    assert_eq!(stage_detail(&empty).as_deref(), Some(""));
}

#[test]
fn specialists_get_an_icon_by_name() {
    assert_eq!(specialist_icon("coder"), Icon::Diff);
    assert_eq!(specialist_icon("Tester"), Icon::Check);
    assert_eq!(specialist_icon("investigator"), Icon::Search);
    assert_eq!(specialist_icon("someone"), Icon::Sparkle);
}

#[test]
fn allow_says_what_it_chooses() {
    assert_eq!(approve_label(None), "Allow");
    assert_eq!(approve_label(Some("vitest")), "Allow: vitest");
}

#[test]
fn a_request_reads_in_one_short_line() {
    let line = |prompt: &str| request_line(&request::read(prompt));
    let tool = |name: &str, arguments: &str| {
        format!(
            "Allow tool call: `{name}`?\n{name}: {arguments}\nApprove runs \"{name}: \
             {arguments}\" once"
        )
    };
    assert_eq!(
        line(&tool("shell", "npm  test --run")),
        "Run npm test --run"
    );
    assert_eq!(line(&tool("write_file", "docs/a.md")), "Write docs/a.md");
    assert_eq!(line(&tool("edit_file", "src/b.rs")), "Edit src/b.rs");
    assert_eq!(
        line(&tool("fetch", "https://example.com")),
        "Use the fetch tool: https://example.com"
    );
    assert_eq!(
        line("Allow tool call: `read_file`?"),
        "Use the read_file tool"
    );
    assert_eq!(line("Which runner?\nMore words"), "Which runner?");
    assert_eq!(auto_approved_text(1), "1 call allowed without asking");
    assert_eq!(auto_approved_text(4), "4 calls allowed without asking");
}
