use super::*;
use crate::tests::fixtures::task;

fn id(name: &str) -> TaskId {
    TaskId(name.to_string())
}

fn request() -> NeedsInput {
    NeedsInput {
        interaction: "i1".to_string(),
        prompt: "Run it?".to_string(),
        door: Door::OneWay,
    }
}

fn failed() -> TaskStatus {
    TaskStatus::Failed {
        message: "tests fail".to_string(),
    }
}

#[test]
fn cues_mark_success_failure_and_applying() {
    let running = task("t", "T", TaskStatus::Running { stage: None });
    let done = task("t", "T", TaskStatus::Succeeded);
    let failed = task("t", "T", failed());
    let mut applied = done.clone();
    applied.disposition = TaskDisposition::Applied;
    let mut discarded = done.clone();
    discarded.disposition = TaskDisposition::Discarded;

    assert_eq!(change_cue(None, &running), None);
    assert_eq!(change_cue(None, &done), Some(Cue::Done));
    assert_eq!(change_cue(Some(&running), &done), Some(Cue::Done));
    assert_eq!(change_cue(Some(&running), &failed), Some(Cue::Error));
    assert_eq!(change_cue(Some(&running), &running), None);
    assert_eq!(change_cue(Some(&done), &done), None);
    assert_eq!(change_cue(Some(&done), &applied), Some(Cue::Confirm));
    assert_eq!(change_cue(Some(&done), &discarded), None);
    assert_eq!(change_cue(Some(&applied), &applied), None);
}

#[test]
fn an_update_replaces_the_record_and_settles_what_it_answers() {
    let mut tasks = Tasks::default();
    let mut feedback = Feedback::default();
    tasks.loaded(vec![task(
        "t",
        "T",
        TaskStatus::NeedsAttention {
            reason: "approval".to_string(),
        },
    )]);
    tasks.needs(id("t"), request());
    tasks.answering.insert(id("t"));
    tasks.cancelling.insert(id("t"));
    tasks.acting.insert(id("t"), TaskAction::Apply);

    // Still waiting: the request stays.
    let still = task(
        "t",
        "T",
        TaskStatus::NeedsAttention {
            reason: "approval".to_string(),
        },
    );
    tasks.updated(still, &mut feedback);
    assert!(tasks.needs_input.contains_key(&id("t")));
    assert!(tasks.answering.contains(&id("t")));

    // Moving on clears the request; finishing clears the cancel; deciding
    // clears the action.
    tasks.updated(
        task("t", "T", TaskStatus::Running { stage: None }),
        &mut feedback,
    );
    assert!(tasks.needs_input.is_empty() && tasks.answering.is_empty());
    assert!(tasks.cancelling.contains(&id("t")));
    tasks.updated(task("t", "T", TaskStatus::Cancelled), &mut feedback);
    assert!(tasks.cancelling.is_empty());
    assert!(tasks.acting.contains_key(&id("t")));
    let mut discarded = task("t", "T", TaskStatus::Cancelled);
    discarded.disposition = TaskDisposition::Discarded;
    tasks.updated(discarded.clone(), &mut feedback);
    assert!(tasks.acting.is_empty());
    assert_eq!(tasks.records, [discarded]);
    assert_eq!(
        tasks.get(&id("t")).map(|r| r.status.clone()),
        Some(TaskStatus::Cancelled)
    );
    assert_eq!(tasks.get(&id("nope")), None);
    assert!(feedback.cues().is_empty());
}

#[test]
fn a_new_request_supersedes_an_answered_one() {
    let mut tasks = Tasks::default();
    tasks.answering.insert(id("t"));
    tasks.needs(id("t"), request());
    assert!(tasks.answering.is_empty());
    assert_eq!(tasks.needs_input.get(&id("t")), Some(&request()));
}

#[test]
fn diffs_load_or_fail_with_an_error_cue() {
    let mut tasks = Tasks::default();
    let mut feedback = Feedback::default();
    tasks.diff(id("a"), Ok(String::new()), &mut feedback);
    tasks.diff(id("b"), Err("gone".to_string()), &mut feedback);
    assert_eq!(
        tasks.diffs.get(&id("a")),
        Some(&DiffState::Loaded(Vec::new()))
    );
    assert_eq!(
        tasks.diffs.get(&id("b")),
        Some(&DiffState::Failed("gone".to_string()))
    );
    assert_eq!(feedback.take(), [Cue::Error]);
}

#[test]
fn a_stopped_worker_drops_only_what_was_waiting() {
    let mut tasks = Tasks {
        loading: true,
        ..Tasks::default()
    };
    tasks.answering.insert(id("t"));
    tasks.cancelling.insert(id("t"));
    tasks.acting.insert(id("t"), TaskAction::Discard);
    tasks.diffs.insert(id("loading"), DiffState::Loading);
    tasks
        .diffs
        .insert(id("loaded"), DiffState::Loaded(Vec::new()));
    tasks.notice();
    assert!(tasks.acting.is_empty());
    tasks.worker_stopped();
    assert!(!tasks.loading && tasks.answering.is_empty() && tasks.cancelling.is_empty());
    let left: Vec<&TaskId> = tasks.diffs.keys().collect();
    assert_eq!(left, [&id("loaded")]);
}
