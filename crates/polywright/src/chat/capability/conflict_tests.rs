use polywright_core::task::TaskDisposition;

use super::super::NO_REQUESTS;
use super::*;
use crate::fakes::{conflicted, inbox_entry};

fn say(text: &str) -> Act {
    Act::Say(text.to_string())
}

#[test]
fn resolve_says_what_any_other_kind_of_number_is() {
    let mut requests = Requests::default();
    requests.needed(
        polywright_core::CapabilityRequestId("cap_1".to_string()),
        String::new(),
        Vec::new(),
        polywright_core::capability::CapabilityStatus::Unknown,
    );
    requests.proposed(
        polywright_core::SpecialistProposalId("prop_1".to_string()),
        crate::fakes::specialist("writer", "Writer"),
        Vec::new(),
    );
    requests.workspace(&crate::fakes::workspace_with(&[(
        "notes", "Notes", "", false,
    )]));
    let said = [
        "model request 1: /requests shows how to answer it",
        "agent proposal 2: /accept 2 or /decline 2 answers it",
        "proposed panel 3: /accept 3 or /decline 3 answers it",
    ];
    for (number, what) in said.iter().enumerate() {
        assert_eq!(
            requests.resolve(Some(number + 1), true),
            say(&format!("/resolve doesn't answer {what}.\n"))
        );
    }
}

fn task(id: &str) -> TaskId {
    TaskId(id.to_string())
}

/// `notes.md` of `task_1`, as the chat prints it.
const FIRST: &str = "\
conflict 1: This task and your edits both changed notes.md
  From “Add due dates”
  docs/notes.md
  Both rewrote the intro.
  /resolve 1 mine: Keep mine; /resolve 1 theirs: Use the task's; /compare 1 shows the two versions.
";

#[test]
fn a_file_left_to_the_user_prints_once_in_the_sheet_s_words() {
    let mut requests = Requests::default();
    let record = conflicted(
        "task_1",
        &[("docs/notes.md", "Both rewrote the intro.")],
        false,
    );
    assert_eq!(requests.task_conflicts(&record), FIRST);
    assert_eq!(requests.task_conflicts(&record), "", "a repeat");
    assert_eq!(requests.also_waiting(), ["conflict 1 (docs/notes.md)"]);
    assert!(
        !requests.holds_setup(),
        "a conflict holds setting up back for nothing"
    );
    assert_eq!(requests.list(), FIRST);
    // Another task's news leaves it alone.
    let other = conflicted("task_2", &[], false);
    assert_eq!(requests.task_conflicts(&other), "");
    assert_eq!(requests.also_waiting().len(), 1);
}

#[test]
fn an_undo_s_binary_file_without_a_reason_reads_as_the_sheet_does() {
    let mut record = conflicted("task_1", &[("logo.png", " ")], true);
    record.landing.as_mut().unwrap().conflicts[0].binary = true;
    let text = Requests::default().task_conflicts(&record);
    assert_eq!(
        text,
        format!(
            "conflict 1: Undoing “Add due dates” and your edits both changed logo.png\n  From \
             “Add due dates”\n  logo.png\n  {}\n  {}\n  /resolve 1 mine: Keep mine; /resolve 1 \
             theirs: Undo it anyway; /compare 1 shows the two versions.\n",
            asks_text::NO_REASON,
            asks_text::BINARY
        )
    );
}

#[test]
fn resolve_sends_the_sheet_s_choice_and_waits_for_the_task() {
    let mut requests = Requests::default();
    let record = conflicted("task_1", &[("a.txt", "x"), ("b.txt", "y")], false);
    requests.task_conflicts(&record);
    assert_eq!(
        requests.resolve(Some(1), true),
        Act::Send(
            vec![Command::ResolveConflict {
                task: task("task_1"),
                path: "a.txt".to_string(),
                choice: ConflictChoice::KeepMine,
            }],
            "conflict 1: Keep mine.\n".to_string()
        )
    );
    assert!(requests.busy());
    assert_eq!(
        requests.resolve(Some(1), false),
        say("Conflict 1 isn't waiting for /resolve.\n")
    );
    // Without a number, the latest: b.txt.
    assert_eq!(
        requests.resolve(None, false),
        Act::Send(
            vec![Command::ResolveConflict {
                task: task("task_1"),
                path: "b.txt".to_string(),
                choice: ConflictChoice::UseTheirs,
            }],
            "conflict 2: Use the task's.\n".to_string()
        )
    );
    // News from before the answer, still listing both, changes nothing.
    assert_eq!(requests.task_conflicts(&record), "");
    assert!(requests.busy());
    // The answer: a.txt is settled; b.txt is refused by its own name.
    let left = conflicted("task_1", &[("b.txt", "y")], false);
    assert_eq!(requests.task_conflicts(&left), "");
    assert_eq!(
        requests.conflict_refused(&task("task_1"), "a.txt"),
        "",
        "settled"
    );
    assert_eq!(
        requests.conflict_refused(&task("task_9"), "b.txt"),
        "",
        "unknown"
    );
    assert_eq!(
        requests.conflict_refused(&task("task_1"), "b.txt"),
        "conflict 2 waits for you again: /resolve 2 mine: Keep mine; /resolve 2 theirs: Use the \
         task's; /compare 2 shows the two versions.\n"
    );
    assert!(!requests.busy());
    assert_eq!(requests.also_waiting(), ["conflict 2 (b.txt)"]);
    // No longer listed (settled in the window, or the task discarded):
    // only that it no longer waits is said.
    let mut landed = conflicted("task_1", &[], false);
    landed.disposition = TaskDisposition::Landed;
    assert_eq!(
        requests.task_conflicts(&landed),
        "conflict 2 no longer waits for you.\n"
    );
    assert_eq!(requests.list(), NO_REQUESTS);
    assert_eq!(
        requests.resolve(None, true),
        say("No conflict is waiting for /resolve.\n")
    );
    // Back again (the project's copy changed): the same number.
    let back = requests.task_conflicts(&left);
    assert!(
        back.starts_with("conflict 2 waits for you again: This task"),
        "{back}"
    );
}

#[test]
fn compare_shows_the_two_versions_and_decides_nothing() {
    let mut requests = Requests::default();
    let mut record = conflicted("task_1", &[("a.txt", "x"), ("b.txt", "y")], false);
    record.landing.as_mut().unwrap().conflicts[1].compare = String::new();
    requests.task_conflicts(&record);
    assert_eq!(
        requests.compare(Some(1)),
        "conflict 1, your version against the task's:\n@@ -1 +1 @@\n-mine\n+theirs\n"
    );
    assert_eq!(
        requests.compare(None),
        "Conflict 2 has no comparison to show.\n"
    );
    assert!(!requests.busy());
    assert_eq!(
        requests.compare(Some(7)),
        "There is no conflict 7; /requests lists what is open.\n"
    );
}

#[test]
fn another_verb_on_a_conflict_s_number_says_what_it_is() {
    let mut requests = Requests::default();
    requests.task_conflicts(&conflicted("task_1", &[("a.txt", "x")], false));
    requests.inbox(vec![inbox_entry("in_1", None, "")]);
    let what = "conflict 1: /resolve 1 mine or /resolve 1 theirs answers it";
    assert_eq!(
        requests.decline(Some(1)),
        say(&format!("/decline doesn't answer {what}.\n"))
    );
    assert_eq!(
        requests.accept(Some(1)),
        say(&format!("/accept doesn't answer {what}.\n"))
    );
    assert_eq!(
        requests.resolve(Some(2), true),
        say(
            "/resolve doesn't answer inbox entry 2: /accept 2, /retarget 2 KIND/ID or /reject 2 \
             answers it.\n"
        )
    );
}

#[test]
fn a_file_gone_before_its_answer_is_dropped_and_its_refusal_says_only_that() {
    let mut requests = Requests::default();
    requests.task_conflicts(&conflicted("task_1", &[("a.txt", "x")], false));
    let _ = requests.resolve(Some(1), true);
    // The service sends the task as it stands first: the file is no longer
    // open, so the refusal that follows puts nothing back.
    assert_eq!(
        requests.task_conflicts(&conflicted("task_1", &[], false)),
        ""
    );
    assert_eq!(requests.conflict_refused(&task("task_1"), "a.txt"), "");
    assert!(requests.also_waiting().is_empty());
    // A task gone from a full listing takes its waiting files with it.
    requests.task_conflicts(&conflicted("task_2", &[("b.txt", "y")], false));
    // A listing that still holds the task, after another, keeps it waiting.
    let other = conflicted("task_3", &[], false);
    let still = conflicted("task_2", &[("b.txt", "y")], false);
    assert_eq!(requests.tasks_listed(&[other, still]), "");
    assert_eq!(
        requests.tasks_listed(&[]),
        "conflict 2 no longer waits for you.\n"
    );
    assert_eq!(requests.tasks_listed(&[]), "", "said once");
}

#[test]
fn a_waiting_file_takes_each_record_s_values_and_says_when_what_it_shows_changed() {
    let mut requests = Requests::default();
    let first = conflicted("task_1", &[("a.txt", "x")], false);
    requests.task_conflicts(&first);
    // A new comparison alone (the user edited the file) prints nothing, but
    // /compare shows it.
    let mut edited = first.clone();
    edited.landing.as_mut().unwrap().conflicts[0].compare = "@@ -1 +1 @@\n-new\n".to_string();
    assert_eq!(requests.task_conflicts(&edited), "");
    assert_eq!(
        requests.compare(Some(1)),
        "conflict 1, your version against the task's:\n@@ -1 +1 @@\n-new\n"
    );
    // An undo where there was a landing changes what the sheet shows: said.
    let text = requests.task_conflicts(&conflicted("task_1", &[("a.txt", "x")], true));
    assert!(
        text.starts_with("conflict 1 changed: Undoing “Add due dates”"),
        "{text}"
    );
    assert!(
        text.ends_with("/resolve 1 theirs: Undo it anyway; /compare 1 shows the two versions.\n"),
        "{text}"
    );
    assert_eq!(
        requests.resolve(Some(1), false),
        Act::Send(
            vec![Command::ResolveConflict {
                task: task("task_1"),
                path: "a.txt".to_string(),
                choice: ConflictChoice::UseTheirs,
            }],
            "conflict 1: Undo it anyway.\n".to_string()
        )
    );
}
