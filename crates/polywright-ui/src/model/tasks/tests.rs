use polywright_core::task::{TaskDisposition, TaskLanding};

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
        options: vec![polywright_core::AnswerChoice::new(
            "allow-run",
            "Allow for the run",
        )],
        call: None,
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
    assert_eq!(change_cue(Some(&done), &applied), None);
    assert_eq!(change_cue(Some(&done), &discarded), None);
    assert_eq!(change_cue(Some(&applied), &applied), None);
}

#[test]
fn an_update_replaces_the_record_and_settles_what_it_answers() {
    let mut tasks = Tasks::default();
    let mut cues = Vec::new();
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
    tasks.acting.insert(id("t"), TaskAction::Undo);

    // Still waiting: the request stays.
    let still = task(
        "t",
        "T",
        TaskStatus::NeedsAttention {
            reason: "approval".to_string(),
        },
    );
    cues.extend(tasks.updated(still));
    assert!(tasks.needs_input.contains_key(&id("t")));
    assert!(tasks.answering.contains(&id("t")));

    // Moving on clears the request; finishing clears the cancel; deciding
    // clears the action.
    cues.extend(tasks.updated(task("t", "T", TaskStatus::Running { stage: None })));
    assert!(tasks.needs_input.is_empty() && tasks.answering.is_empty());
    assert!(tasks.cancelling.contains(&id("t")));
    cues.extend(tasks.updated(task("t", "T", TaskStatus::Cancelled)));
    assert!(tasks.cancelling.is_empty());
    assert!(tasks.acting.contains_key(&id("t")));
    let mut discarded = task("t", "T", TaskStatus::Cancelled);
    discarded.disposition = TaskDisposition::Discarded;
    cues.extend(tasks.updated(discarded.clone()));
    assert!(tasks.acting.is_empty());
    assert_eq!(tasks.records, [discarded.clone()]);
    // A conflict settling changes the landing alone, and that answers too.
    let mut settling = discarded.clone();
    settling.landing = Some(TaskLanding::default());
    tasks.acting.insert(id("t"), TaskAction::Resolve);
    cues.extend(tasks.updated(settling));
    assert!(tasks.acting.is_empty());
    cues.extend(tasks.updated(discarded.clone()));
    assert_eq!(tasks.records, [discarded]);
    assert_eq!(
        tasks.get(&id("t")).map(|r| r.status.clone()),
        Some(TaskStatus::Cancelled)
    );
    assert_eq!(tasks.get(&id("nope")), None);
    assert!(cues.is_empty());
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
fn diffs_load_or_fail() {
    let mut tasks = Tasks::default();
    tasks.diff(id("a"), Ok(String::new()));
    tasks.diff(id("b"), Err("gone".to_string()));
    assert_eq!(
        tasks.diffs.get(&id("a")),
        Some(&DiffState::Loaded(Vec::new()))
    );
    assert_eq!(
        tasks.diffs.get(&id("b")),
        Some(&DiffState::Failed("gone".to_string()))
    );
}

#[test]
fn a_refusal_settles_everything_the_task_waited_on() {
    let mut tasks = Tasks::default();
    tasks.answering.insert(id("t"));
    tasks.cancelling.insert(id("t"));
    tasks.acting.insert(id("t"), TaskAction::Land);
    tasks.diffs.insert(id("t"), DiffState::Loading);
    tasks.refused(id("t"), "No.".to_string());
    assert!(tasks.answering.is_empty() && tasks.cancelling.is_empty());
    assert!(tasks.acting.is_empty());
    assert_eq!(
        tasks.diffs.get(&id("t")),
        Some(&DiffState::Failed("No.".to_string()))
    );
    assert_eq!(
        tasks.refusals.get(&id("t")).map(String::as_str),
        Some("No.")
    );
    assert_eq!(tasks.action_refusal(&id("t")), None, "the diff says it");

    tasks
        .diffs
        .insert(id("loaded"), DiffState::Loaded(Vec::new()));
    tasks.refused(id("loaded"), "Not now.".to_string());
    assert_eq!(
        tasks.diffs.get(&id("loaded")),
        Some(&DiffState::Loaded(Vec::new())),
        "a diff already read stays"
    );
    assert_eq!(tasks.action_refusal(&id("loaded")), Some("Not now."));

    tasks
        .diffs
        .insert(id("failed"), DiffState::Failed("gone".to_string()));
    tasks.refused(id("failed"), "Other.".to_string());
    assert_eq!(tasks.action_refusal(&id("failed")), Some("Other."));
    assert_eq!(tasks.action_refusal(&id("none")), None);
}

/// What `ask` reads out of `prompt`.
fn asked(text: &str, options: &[&str], approve: Option<&str>) -> Ask {
    Ask {
        text: text.to_string(),
        options: options.iter().map(|option| option.to_string()).collect(),
        approve: approve.map(str::to_string),
    }
}

#[test]
fn a_plain_request_is_shown_as_it_is() {
    assert_eq!(
        ask("May I run npm test?\nshell: npm test"),
        asked("May I run npm test?\nshell: npm test", &[], None)
    );
}

#[test]
fn options_are_read_inline_or_as_a_list() {
    assert_eq!(
        ask("Which one?\nOptions: a,  b , ,c\nThen go."),
        asked("Which one?\nThen go.", &["a", "b", "c"], Some("a"))
    );
    assert_eq!(
        ask("Which one?\nOptions:\n- a\n* b\n\n- not an option"),
        asked("Which one?\n\n- not an option", &["a", "b"], Some("a"))
    );
}

#[test]
fn the_approve_line_names_its_choice_in_quotes() {
    assert_eq!(
        ask("Pick.\nOptions: a, b\nApprove chooses \"b\"."),
        asked("Pick.\nApprove chooses \"b\".", &["a", "b"], Some("b"))
    );
    assert_eq!(
        ask("Say it.\nApprove sends \"yes\" unless you write a note."),
        asked(
            "Say it.\nApprove sends \"yes\" unless you write a note.",
            &[],
            Some("yes")
        )
    );
    // Only the first Approve line counts.
    assert_eq!(
        ask("Approve picks \"a\".\nApprove picks \"b\".")
            .approve
            .as_deref(),
        Some("a")
    );
}

#[test]
fn a_quote_inside_the_quoted_text_does_not_end_it() {
    assert_eq!(
        quoted("Approve runs \"shell: cd \"$DIR\" && ls\" once").as_deref(),
        Some("shell: cd \"$DIR\" && ls")
    );
    assert_eq!(
        ask("Pick.\nOptions: a\nApprove chooses \"Keep \"mine\"\"")
            .approve
            .as_deref(),
        Some("Keep \"mine\"")
    );
    assert_eq!(quoted("none"), None);
    assert_eq!(quoted("one \" only"), None);
}

#[test]
fn an_approve_line_without_a_whole_quote_names_nothing() {
    for line in [
        "Approve sends your note.",
        "Approve sends \"half",
        "Approve sends \"\" quietly",
    ] {
        assert_eq!(ask(line).approve, None, "{line}");
    }
    assert_eq!(
        ask("Approve sends your note.\nOptions: x")
            .approve
            .as_deref(),
        Some("x"),
        "the first option otherwise"
    );
}

#[test]
fn a_stopped_worker_drops_only_what_was_waiting() {
    let mut tasks = Tasks {
        loading: true,
        ..Tasks::default()
    };
    tasks.answering.insert(id("t"));
    tasks.cancelling.insert(id("t"));
    tasks.acting.insert(id("t"), TaskAction::Resolve);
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

fn message(text: &str, state: MessageState) -> SentMessage {
    SentMessage {
        text: text.to_string(),
        state,
    }
}

#[test]
fn a_message_waits_for_its_answer_and_the_agent_s_are_added() {
    let mut tasks = Tasks::default();
    tasks.sending(&id("t"), "use port 3000");
    tasks.sending(&id("t"), "and dark mode");
    tasks.messaged(
        id("t"),
        "and dark mode".to_string(),
        MessageDelivery::NotTaking,
    );
    // One the Project Agent sent, which the shell had not seen.
    tasks.messaged(
        id("t"),
        "skip the tests".to_string(),
        MessageDelivery::Delivered,
    );
    assert_eq!(
        tasks.messages[&id("t")],
        [
            message("use port 3000", MessageState::Sending),
            message(
                "and dark mode",
                MessageState::Done(MessageDelivery::NotTaking)
            ),
            message(
                "skip the tests",
                MessageState::Done(MessageDelivery::Delivered)
            ),
        ]
    );
    // Refused: what was still being sent was not sent.
    tasks.refused(id("t"), "offline".to_string());
    assert_eq!(tasks.messages[&id("t")][0].state, MessageState::NotSent);
    assert_eq!(
        tasks.messages[&id("t")][1].state,
        MessageState::Done(MessageDelivery::NotTaking)
    );
    tasks.sending(&id("u"), "hello");
    tasks.worker_stopped();
    assert_eq!(tasks.messages[&id("u")][0].state, MessageState::NotSent);
}

#[test]
fn only_a_no_closes_a_task_to_messages() {
    let mut tasks = Tasks::default();
    assert!(tasks.takes(&id("t")), "unknown is not a no");
    tasks.takes_messages(id("t"), Some(false));
    assert!(!tasks.takes(&id("t")));
    tasks.takes_messages(id("t"), Some(true));
    assert!(tasks.takes(&id("t")));
    tasks.takes_messages(id("t"), Some(false));
    tasks.takes_messages(id("t"), None);
    assert!(tasks.takes(&id("t")));
}
