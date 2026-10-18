use polywright_testkit::tracing_guard;

use super::*;

const SCAN: ActivityId = ActivityId(1);
const AGENT: ActivityId = ActivityId(2);

/// How many activities are still running.
fn running(activities: &Activities) -> usize {
    activities
        .items()
        .iter()
        .filter(|item| item.finished.is_none())
        .count()
}

fn failed(message: &str) -> ActivityOutcome {
    ActivityOutcome::Failed {
        message: message.to_string(),
    }
}

fn with_scan_and_agent() -> Activities {
    let mut activities = Activities::default();
    activities.start(
        SCAN,
        "Scanning demo".to_string(),
        ActivityKind::Background,
        false,
        1.0,
    );
    activities.start(AGENT, "Coder".to_string(), ActivityKind::Agent, true, 2.0);
    activities
}

#[test]
fn started_activities_are_listed_as_running_in_order() {
    let activities = with_scan_and_agent();
    assert_eq!(running(&activities), 2);
    let labels: Vec<&str> = activities
        .items()
        .iter()
        .map(|item| item.label.as_str())
        .collect();
    assert_eq!(labels, ["Scanning demo", "Coder"]);
    assert_eq!(activities.items()[0].state_text(), "Running");
    assert_eq!(activities.items()[0].tone(), Tone::Neutral);
}

#[test]
fn a_repeated_start_replaces_the_earlier_entry() {
    let mut activities = with_scan_and_agent();
    activities.start(
        SCAN,
        "Rescanning".to_string(),
        ActivityKind::Background,
        false,
        5.0,
    );
    assert_eq!(activities.items().len(), 2);
    assert_eq!(activities.items()[1].label, "Rescanning");
    assert_eq!(activities.items()[1].started_at, 5.0);
}

#[test]
fn elapsed_time_runs_until_the_activity_finishes() {
    let mut activities = with_scan_and_agent();
    assert_eq!(activities.items()[0].elapsed(3.5), 2.5);
    activities.finish(SCAN, ActivityOutcome::Succeeded, 4.0);
    assert_eq!(activities.items()[0].elapsed(100.0), 3.0);
    assert_eq!(activities.items()[0].elapsed(-5.0), 3.0);
    assert_eq!(activities.items()[1].elapsed(0.0), 0.0);
}

#[test]
fn finishing_sets_the_outcome_and_returns_its_cue() {
    let mut activities = with_scan_and_agent();
    assert_eq!(
        activities.finish(SCAN, ActivityOutcome::Succeeded, 3.0),
        None
    );
    assert_eq!(running(&activities), 1);
    assert_eq!(activities.items()[0].state_text(), "Done");
    assert_eq!(activities.items()[0].tone(), Tone::Success);

    assert_eq!(
        activities.finish(AGENT, failed("no key"), 3.0),
        Some(Cue::Error)
    );
    assert_eq!(activities.items()[1].state_text(), "Failed: no key");
    assert_eq!(activities.items()[1].tone(), Tone::Danger);
    assert_eq!(running(&activities), 0);
}

#[test]
fn a_finish_for_an_unknown_activity_is_ignored() {
    let _trace = tracing_guard();
    let mut activities = with_scan_and_agent();
    assert_eq!(
        activities.finish(ActivityId(99), ActivityOutcome::Succeeded, 3.0),
        None
    );
    assert_eq!(running(&activities), 2);
}

#[test]
fn the_cue_policy_sounds_failures_and_agents_only() {
    use ActivityKind::{Agent, Background};
    assert_eq!(outcome_cue(Background, &failed("x")), None);
    assert_eq!(outcome_cue(Agent, &failed("x")), Some(Cue::Error));
    assert_eq!(
        outcome_cue(Agent, &ActivityOutcome::Succeeded),
        Some(Cue::Done)
    );
    assert_eq!(outcome_cue(Background, &ActivityOutcome::Succeeded), None);
    assert_eq!(outcome_cue(Agent, &ActivityOutcome::Cancelled), None);
}

#[test]
fn only_running_cancellable_activities_offer_cancel() {
    let mut activities = with_scan_and_agent();
    assert!(!activities.items()[0].can_cancel(), "not cancellable");
    assert!(activities.items()[1].can_cancel());

    assert!(!activities.request_cancel(SCAN));
    assert!(!activities.request_cancel(ActivityId(99)));
    assert!(activities.request_cancel(AGENT));
    let agent = &activities.items()[1];
    assert!(agent.cancel_requested);
    assert!(!agent.can_cancel(), "already cancelling");
    assert_eq!(agent.state_text(), "Cancelling");
    assert!(!activities.request_cancel(AGENT));

    activities.cancels_failed();
    assert!(activities.items()[1].can_cancel());

    activities.finish(AGENT, ActivityOutcome::Cancelled, 9.0);
    let agent = &activities.items()[1];
    assert!(!agent.can_cancel(), "finished");
    assert_eq!(agent.state_text(), "Cancelled");
    assert_eq!(agent.tone(), Tone::Neutral);
}

#[test]
fn finished_activities_linger_then_disappear() {
    let mut activities = with_scan_and_agent();
    assert_eq!(activities.next_expiry(3.0), None);
    activities.finish(SCAN, ActivityOutcome::Succeeded, 3.0);
    activities.finish(AGENT, ActivityOutcome::Succeeded, 4.0);
    assert_eq!(activities.next_expiry(5.0), Some(2.0));

    activities.prune(3.0 + LINGER_SECS - 0.01);
    assert_eq!(activities.items().len(), 2);
    activities.prune(3.0 + LINGER_SECS);
    assert_eq!(activities.items().len(), 1);
    assert_eq!(activities.next_expiry(100.0), Some(0.0));
    activities.prune(100.0);
    assert!(activities.items().is_empty());
}

#[test]
fn running_activities_never_expire() {
    let mut activities = with_scan_and_agent();
    activities.prune(1_000.0);
    assert_eq!(running(&activities), 2);
}

#[test]
fn kinds_and_durations_read_naturally() {
    assert_eq!(kind_label(ActivityKind::Background), "Background");
    assert_eq!(kind_label(ActivityKind::Agent), "Agent");
    assert_eq!(format_elapsed(0.0), "0.0 s");
    assert_eq!(format_elapsed(3.24), "3.2 s");
    assert_eq!(format_elapsed(59.9), "59.9 s");
    assert_eq!(format_elapsed(125.0), "2 min 05 s");
}

#[test]
fn the_latest_finished_activity_is_the_one_that_ended_last() {
    let mut activities = with_scan_and_agent();
    assert_eq!(activities.latest_finished(), None);
    activities.finish(AGENT, failed("no key"), 5.0);
    activities.finish(SCAN, ActivityOutcome::Succeeded, 3.0);
    let (item, finished) = activities.latest_finished().expect("two finished");
    assert_eq!(item.id, AGENT);
    assert_eq!(finished.at, 5.0);
    assert_eq!(outcome_word(&finished.outcome), "Failed");
    assert_eq!(outcome_word(&ActivityOutcome::Succeeded), "Done");
    assert_eq!(outcome_word(&ActivityOutcome::Cancelled), "Cancelled");
}

#[test]
fn updates_record_what_a_running_activity_is_doing() {
    let mut activities = with_scan_and_agent();
    activities.update(AGENT, "implement".to_string());
    activities.update(ActivityId(99), "ignored".to_string());
    assert_eq!(activities.items()[0].detail, None);
    assert_eq!(activities.items()[1].detail.as_deref(), Some("implement"));
    activities.start(AGENT, "Coder".to_string(), ActivityKind::Agent, true, 3.0);
    assert_eq!(
        activities.items()[1].detail,
        None,
        "a restart starts afresh"
    );
}

#[test]
fn a_refused_cancel_runs_again_with_its_reason_until_asked_again() {
    let mut activities = with_scan_and_agent();
    assert!(activities.request_cancel(AGENT));
    activities.cancel_refused(AGENT, "Too late.".to_string());
    activities.cancel_refused(ActivityId(99), "ignored".to_string());
    let agent = &activities.items()[1];
    assert!(!agent.cancel_requested && agent.can_cancel());
    assert_eq!(agent.cancel_refusal.as_deref(), Some("Too late."));
    assert_eq!(agent.state_text(), "Running");
    assert!(activities.request_cancel(AGENT));
    assert_eq!(activities.items()[1].cancel_refusal, None);
}

#[test]
fn only_running_agents_count_as_agents_running() {
    let mut activities = with_scan_and_agent();
    assert_eq!(activities.agents_running(), 1);
    activities.start(
        ActivityId(3),
        "Investigator".to_string(),
        ActivityKind::Agent,
        false,
        2.0,
    );
    assert_eq!(activities.agents_running(), 2);
    activities.finish(AGENT, ActivityOutcome::Succeeded, 3.0);
    assert_eq!(activities.agents_running(), 1);
    assert_eq!(running(&activities), 2);
}
