use std::path::PathBuf;

use polywright_core::{
    ActivityId, ActivityKind, ActivityOutcome, Entry, EntryKind, ProjectSummary,
};

use super::overview::{entry_count, entry_text, marker_text};
use super::top_bar::{
    ACTIVITY_CHARS, indicator, truncate_end, truncate_start, volume_hint, volume_text,
};
use super::*;
use crate::activity::{Activities, Tone};
use crate::model::SummaryState;

fn summary(polywright_dir: bool) -> ProjectSummary {
    ProjectSummary {
        name: "demo".to_string(),
        root: PathBuf::from("/work/demo"),
        polywright_dir,
        entries: Vec::new(),
        truncated: false,
    }
}

fn entry(name: &str, kind: EntryKind) -> Entry {
    Entry {
        name: name.to_string(),
        kind,
    }
}

#[test]
fn every_view_has_a_label_and_conversation_comes_first() {
    let labels: Vec<&str> = ViewId::BUILT_IN.iter().map(ViewId::label).collect();
    assert_eq!(
        labels,
        [
            "Conversation",
            "Overview",
            "Changes",
            "Decisions",
            "Settings"
        ]
    );
    assert_eq!(ViewId::default(), ViewId::Conversation);
    assert_eq!(
        ViewId::Generated("todos".to_string()).label(),
        "Generated view"
    );
}

#[test]
fn generated_views_are_marked_until_accepted() {
    assert_eq!(super::nav::generated_label("Todos", true), "Todos");
    assert_eq!(
        super::nav::generated_label("Todos", false),
        "Todos (Proposed)"
    );
}

#[test]
fn agents_at_work_lead_the_indicator_in_the_accent() {
    let mut activities = Activities::default();
    start(&mut activities, SCAN, "Scanning todo-web", 1.0);
    activities.start(CODER, "Coder".to_string(), ActivityKind::Agent, true, 1.0);
    assert_eq!(
        indicator(&activities),
        ("1 agent + 1 more running".to_string(), Tone::Agent)
    );
    activities.start(
        ActivityId(3),
        "PA".to_string(),
        ActivityKind::Agent,
        true,
        1.0,
    );
    activities.finish(SCAN, ActivityOutcome::Succeeded, 2.0);
    assert_eq!(
        indicator(&activities),
        ("2 agents running".to_string(), Tone::Agent)
    );
}

#[test]
fn short_paths_are_shown_whole() {
    assert_eq!(truncate_start("/work/demo", 48), "/work/demo");
    assert_eq!(truncate_start("abcdef", 6), "abcdef");
}

#[test]
fn long_paths_keep_their_end() {
    assert_eq!(
        truncate_start("/Users/someone/projects/demo", 12),
        "...ects/demo"
    );
    assert_eq!(truncate_start("abcdefgh", 6), "...fgh");
    assert_eq!(truncate_start("abcdefgh", 2), "...");
}

#[test]
fn truncation_counts_characters_not_bytes() {
    assert_eq!(
        truncate_start("\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}", 4),
        "...\u{e9}"
    );
}

#[test]
fn long_labels_keep_their_start() {
    assert_eq!(truncate_end("Scanning todo-web", 32), "Scanning todo-web");
    assert_eq!(truncate_end("abcdef", 6), "abcdef");
    assert_eq!(truncate_end("abcdefgh", 6), "abc...");
    assert_eq!(truncate_end("abcdefgh", 2), "...");
    assert_eq!(
        truncate_end("\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}", 4),
        "\u{e9}..."
    );
}

const SCAN: ActivityId = ActivityId(1);
const CODER: ActivityId = ActivityId(2);

fn start(activities: &mut Activities, id: ActivityId, label: &str, now: f64) {
    activities.start(id, label.to_string(), ActivityKind::Background, false, now);
}

fn failed(message: &str) -> ActivityOutcome {
    ActivityOutcome::Failed {
        message: message.to_string(),
    }
}

#[test]
fn the_indicator_says_idle_with_nothing_to_show() {
    assert_eq!(
        indicator(&Activities::default()),
        ("Idle".to_string(), Tone::Neutral)
    );
}

#[test]
fn the_indicator_counts_running_work_ahead_of_finished_work() {
    let mut activities = Activities::default();
    start(&mut activities, SCAN, "Scanning todo-web", 1.0);
    assert_eq!(
        indicator(&activities),
        ("1 running".to_string(), Tone::Neutral)
    );
    start(&mut activities, CODER, "Coder", 1.0);
    activities.finish(SCAN, ActivityOutcome::Succeeded, 2.0);
    assert_eq!(
        indicator(&activities),
        ("1 running".to_string(), Tone::Neutral)
    );
    start(&mut activities, ActivityId(3), "Indexing", 2.0);
    assert_eq!(
        indicator(&activities),
        ("2 running".to_string(), Tone::Neutral)
    );
}

#[test]
fn a_finished_activity_shows_its_outcome_while_it_lingers() {
    let mut activities = Activities::default();
    start(&mut activities, SCAN, "Scanning todo-web", 1.0);
    activities.finish(SCAN, ActivityOutcome::Succeeded, 1.0);
    assert_eq!(
        indicator(&activities),
        ("Done: Scanning todo-web".to_string(), Tone::Good)
    );

    start(&mut activities, SCAN, "Scanning todo-web", 2.0);
    activities.finish(SCAN, failed("permission denied"), 2.5);
    assert_eq!(
        indicator(&activities),
        ("Failed: Scanning todo-web".to_string(), Tone::Bad)
    );

    start(&mut activities, CODER, "Coder", 3.0);
    activities.finish(CODER, ActivityOutcome::Cancelled, 3.5);
    assert_eq!(
        indicator(&activities),
        ("Cancelled: Coder".to_string(), Tone::Neutral)
    );

    activities.prune(3.5 + crate::activity::LINGER_SECS);
    assert_eq!(indicator(&activities).0, "Idle");
}

#[test]
fn the_indicator_shows_the_latest_finish_with_its_label_cut_short() {
    let mut activities = Activities::default();
    let long = "Coder: add a button to the header that opens settings";
    start(&mut activities, SCAN, "Scanning todo-web", 1.0);
    start(&mut activities, CODER, long, 1.0);
    activities.finish(CODER, ActivityOutcome::Succeeded, 3.0);
    activities.finish(SCAN, failed("x"), 2.0);
    let (text, tone) = indicator(&activities);
    assert_eq!(text, "Done: Coder: add a button to the he...");
    assert_eq!(text.chars().count(), "Done: ".len() + ACTIVITY_CHARS);
    assert_eq!(tone, Tone::Good);

    // Of two that finish together, the one that started last.
    activities.finish(SCAN, failed("x"), 3.0);
    assert_eq!(
        indicator(&activities).0,
        "Done: Coder: add a button to the he..."
    );
    let mut together = Activities::default();
    start(&mut together, SCAN, "First", 1.0);
    start(&mut together, CODER, "Second", 1.0);
    together.finish(CODER, ActivityOutcome::Succeeded, 2.0);
    together.finish(SCAN, ActivityOutcome::Succeeded, 2.0);
    assert_eq!(indicator(&together).0, "Done: Second");
}

#[test]
fn volume_reads_as_a_percentage_with_a_hint() {
    assert_eq!(volume_text(0.6), "60%");
    assert_eq!(volume_text(0.0), "0%");
    assert_eq!(volume_text(1.0), "100%");
    assert_ne!(volume_hint(true), volume_hint(false));
}

#[test]
fn the_marker_line_follows_the_summary() {
    assert_eq!(marker_text(&SummaryState::Loading), "Checking...");
    assert_eq!(marker_text(&SummaryState::Loaded(summary(true))), "Present");
    assert!(marker_text(&SummaryState::Loaded(summary(false))).starts_with("Not created yet"));
    assert_eq!(
        marker_text(&SummaryState::Failed("x".to_string())),
        "Unknown"
    );
}

#[test]
fn entries_show_their_kind() {
    assert_eq!(entry_text(&entry("src", EntryKind::Dir)).text(), "src/");
    assert_eq!(
        entry_text(&entry("index.html", EntryKind::File)).text(),
        "index.html"
    );
    assert_eq!(
        entry_text(&entry("link", EntryKind::Other)).text(),
        "link (other)"
    );
}

#[test]
fn entry_counts_read_naturally() {
    assert_eq!(entry_count(1), "1 entry");
    assert_eq!(entry_count(3), "3 entries");
}

#[test]
fn refused_messages_go_back_into_the_composer_in_order() {
    let mut conversation = crate::model::conversation::Conversation::default();
    let mut ui_state = UiState {
        composer: "  ".to_string(),
        ..UiState::default()
    };
    conversation::return_refused(&mut conversation, &mut ui_state);
    assert_eq!(ui_state.composer, "  ", "nothing to return");

    conversation.returned = vec!["one".to_string(), "two".to_string()];
    conversation::return_refused(&mut conversation, &mut ui_state);
    assert_eq!(ui_state.composer, "one\n\ntwo", "blank drafts give way");
    assert!(conversation.returned.is_empty());
}
