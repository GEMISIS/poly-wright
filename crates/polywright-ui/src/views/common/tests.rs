use super::*;
use crate::tests::fixtures::{task_at, time};

#[test]
fn task_states_read_naturally_with_their_tone() {
    let cases = [
        (TaskStatus::Queued, "Queued", Tone::Accent),
        (TaskStatus::Starting, "Starting", Tone::Accent),
        (
            TaskStatus::Running {
                stage: Some("implement".to_string()),
            },
            "Running: implement",
            Tone::Accent,
        ),
        (TaskStatus::Running { stage: None }, "Running", Tone::Accent),
        (
            TaskStatus::NeedsAttention {
                reason: "an approval".to_string(),
            },
            "Needs your input: an approval",
            Tone::Warning,
        ),
        (TaskStatus::Succeeded, "Succeeded", Tone::Success),
        (
            TaskStatus::Failed {
                message: "tests fail".to_string(),
            },
            "Failed: tests fail",
            Tone::Danger,
        ),
        (TaskStatus::Cancelled, "Cancelled", Tone::Neutral),
    ];
    for (status, text, tone) in cases {
        assert_eq!(status_text(&status), text);
        assert_eq!(status_tone(&status), tone);
    }
}

#[test]
fn dispositions_read_naturally() {
    let mut record = task_at("t", "T", TaskStatus::Running { stage: None }, 0);
    assert_eq!(disposition_text(&record), "In progress");
    record.status = TaskStatus::Succeeded;
    assert_eq!(disposition_text(&record), "Waiting for your review");
    record.disposition = TaskDisposition::Applied;
    assert_eq!(disposition_text(&record), "Applied");
    record.disposition = TaskDisposition::Discarded;
    assert_eq!(disposition_text(&record), "Discarded");
}

#[test]
fn elapsed_time_runs_to_now_then_stops_at_the_finish() {
    let mut record = task_at("t", "T", TaskStatus::Running { stage: None }, 100);
    assert_eq!(task_elapsed(&record, None, time(165)), Some(65.0));
    assert_eq!(
        task_elapsed(&record, Some(time(500)), time(165)),
        Some(65.0)
    );
    assert_eq!(
        task_elapsed(&record, None, time(10)),
        Some(0.0),
        "clock skew"
    );
    record.status = TaskStatus::Succeeded;
    assert_eq!(task_elapsed(&record, None, time(165)), None);
    assert_eq!(
        task_elapsed(&record, Some(time(130)), time(999)),
        Some(30.0)
    );
}

#[test]
fn every_category_has_a_name() {
    let all = [
        (DecisionCategory::Product, "Product"),
        (DecisionCategory::Design, "Design"),
        (DecisionCategory::Code, "Code"),
        (DecisionCategory::Testing, "Testing"),
        (DecisionCategory::Dependencies, "Dependencies"),
        (DecisionCategory::Architecture, "Architecture"),
        (DecisionCategory::Data, "Data"),
        (DecisionCategory::Destructive, "Destructive"),
        (DecisionCategory::External, "External"),
        (DecisionCategory::Spending, "Spending"),
        (DecisionCategory::Security, "Security"),
        (DecisionCategory::Licensing, "Licensing"),
        (DecisionCategory::Environment, "Environment"),
        (DecisionCategory::Other, "Other"),
    ];
    for (category, name) in all {
        assert_eq!(category_label(category), name);
    }
}

#[test]
fn who_decided_and_where_it_stands_read_naturally() {
    assert_eq!(decided_by_label(DecidedBy::User), "Decided by you");
    assert_eq!(
        decided_by_label(DecidedBy::Agent),
        "Assumed by the Project Agent"
    );
    assert_eq!(
        decision_status(DecisionStatus::Pending),
        ("Pending", Tone::Warning)
    );
    assert_eq!(
        decision_status(DecisionStatus::Accepted),
        ("Accepted", Tone::Success)
    );
    assert_eq!(
        decision_status(DecisionStatus::Rejected),
        ("Rejected", Tone::Danger)
    );
    assert_eq!(
        decision_status(DecisionStatus::Superseded),
        ("Superseded", Tone::Neutral)
    );
}
