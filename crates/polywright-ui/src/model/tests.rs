use std::path::PathBuf;

use polywright_audio::Cue;
use polywright_core::{ActivityId, ActivityKind, ActivityOutcome, Entry, EntryKind};

use super::*;

fn summary() -> ProjectSummary {
    ProjectSummary {
        name: "demo".to_string(),
        root: PathBuf::from("/work/demo"),
        polywright_dir: false,
        entries: vec![Entry {
            name: "index.html".to_string(),
            kind: EntryKind::File,
        }],
        truncated: false,
    }
}

fn started(id: u64, kind: ActivityKind) -> Event {
    Event::ActivityStarted {
        id: ActivityId(id),
        label: format!("work {id}"),
        kind,
        cancellable: true,
    }
}

fn finished(id: u64, outcome: ActivityOutcome) -> Event {
    Event::ActivityFinished {
        id: ActivityId(id),
        outcome,
    }
}

#[test]
fn the_summary_starts_loading() {
    let model = Model::default();
    assert_eq!(model.summary, SummaryState::Loading);
    assert!(model.activities.items().is_empty());
}

#[test]
fn a_loaded_summary_replaces_the_spinner() {
    let mut model = Model::default();
    let mut feedback = Feedback::default();
    model.apply(Event::SummaryLoaded(Ok(summary())), 1.0, &mut feedback);
    assert_eq!(model.summary, SummaryState::Loaded(summary()));
    assert!(feedback.cues().is_empty());
}

#[test]
fn a_failed_summary_keeps_the_reason() {
    let mut model = Model::default();
    let mut feedback = Feedback::default();
    model.apply(
        Event::SummaryLoaded(Err("permission denied".to_string())),
        1.0,
        &mut feedback,
    );
    assert_eq!(
        model.summary,
        SummaryState::Failed("permission denied".to_string())
    );
}

#[test]
fn activities_start_and_finish_with_the_cue_policy() {
    let mut model = Model::default();
    let mut feedback = Feedback::default();
    model.apply(started(1, ActivityKind::Background), 1.0, &mut feedback);
    model.apply(started(2, ActivityKind::Agent), 1.0, &mut feedback);
    model.apply(started(3, ActivityKind::Background), 1.0, &mut feedback);
    assert_eq!(model.activities.running(), 3);
    assert_eq!(model.activities.items()[0].started_at, 1.0);

    model.apply(finished(1, ActivityOutcome::Succeeded), 2.0, &mut feedback);
    assert!(feedback.cues().is_empty(), "background success is quiet");
    model.apply(finished(2, ActivityOutcome::Succeeded), 2.0, &mut feedback);
    let failure = ActivityOutcome::Failed {
        message: "boom".to_string(),
    };
    model.apply(finished(3, failure), 2.0, &mut feedback);
    assert_eq!(feedback.take(), [Cue::Done, Cue::Error]);
    assert_eq!(model.activities.running(), 0);
}

#[test]
fn sending_shows_the_pending_state_at_once() {
    let mut model = Model::default();
    let mut feedback = Feedback::default();
    model.apply(Event::SummaryLoaded(Ok(summary())), 1.0, &mut feedback);
    model.apply(started(7, ActivityKind::Agent), 1.0, &mut feedback);

    model.sent(&Command::LoadSummary);
    assert_eq!(model.summary, SummaryState::Loading);
    model.sent(&Command::Cancel(ActivityId(7)));
    assert!(model.activities.items()[0].cancel_requested);
}

#[test]
fn a_stopped_worker_undoes_the_pending_state() {
    let mut model = Model::default();
    let mut feedback = Feedback::default();
    model.apply(started(7, ActivityKind::Agent), 1.0, &mut feedback);
    model.sent(&Command::Cancel(ActivityId(7)));

    model.send_failed(&Command::Cancel(ActivityId(7)));
    assert!(!model.activities.items()[0].cancel_requested);
    model.send_failed(&Command::LoadSummary);
    assert_eq!(
        model.summary,
        SummaryState::Failed(WORKER_STOPPED.to_string())
    );
}
