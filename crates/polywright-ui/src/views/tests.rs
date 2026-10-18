use std::path::PathBuf;

use polywright_core::{Entry, EntryKind, ProjectSummary};

use super::overview::{entry_count, entry_text, marker_text};
use super::top_bar::{running_text, truncate_start, volume_hint, volume_text};
use super::*;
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
fn every_view_has_a_label() {
    let labels: Vec<&str> = ViewId::ALL.iter().map(|view| view.label()).collect();
    assert_eq!(labels, ["Overview"]);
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
fn the_indicator_says_idle_or_how_many_run() {
    assert_eq!(running_text(0), "Idle");
    assert_eq!(running_text(1), "1 running");
    assert_eq!(running_text(12), "12 running");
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
