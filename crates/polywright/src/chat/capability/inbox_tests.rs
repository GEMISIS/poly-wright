use super::super::NO_REQUESTS;
use super::*;
use crate::fakes::{inbox_entry as entry, specialist};

fn say(text: &str) -> Act {
    Act::Say(text.to_string())
}

/// Entry `in_1`, as the chat prints it.
const FIRST: &str = "\
inbox entry 1: Deleted note/a, waiting for you
  From run run_1
    - a
    + b
  Goes to note/b.
  /accept 1 applies it there; /retarget 1 KIND/ID points it at another item; /reject 1 drops it.
";

#[test]
fn an_entry_prints_once_as_the_window_s_card_and_waits() {
    let mut requests = Requests::default();
    let text = requests.inbox(vec![entry("in_1", Some("note/b"), "- a\n+ b")]);
    assert_eq!(text, FIRST);
    assert_eq!(requests.also_waiting(), ["inbox entry 1"]);
    assert!(
        !requests.holds_setup(),
        "an entry holds setting up back for nothing"
    );
    assert_eq!(requests.waiting(), Vec::<String>::new());
    assert!(!requests.busy());
    assert_eq!(requests.list(), FIRST, "/requests shows it again");
    // The same inbox again: nothing new, and the same number.
    let again = requests.inbox(vec![entry("in_1", Some("note/b"), "- a\n+ b")]);
    assert_eq!(again, "");
    // A second entry takes the next number of the one count.
    let next = requests.inbox(vec![
        entry("in_1", Some("note/b"), "- a\n+ b"),
        entry("in_2", None, ""),
    ]);
    assert_eq!(
        next,
        "inbox entry 2: Deleted note/a, waiting for you\n  From run run_1\n  No place \
         suggested yet.\n  /accept 2 applies it there; /retarget 2 KIND/ID points it at another \
         item; /reject 2 drops it.\n"
    );
}

#[test]
fn each_answer_sends_the_window_s_command_and_waits_for_the_inbox() {
    let mut requests = Requests::default();
    requests.inbox(vec![entry("in_1", None, ""), entry("in_2", None, "")]);
    // Without a number, the latest.
    assert_eq!(
        requests.accept(None),
        Act::Send(
            vec![Command::InboxAccept("in_2".to_string())],
            "inbox entry 2: accepting it.\n".to_string()
        )
    );
    assert!(requests.busy(), "the answer is under way");
    assert_eq!(
        requests.accept(Some(2)),
        say("Inbox entry 2 isn't waiting for /accept.\n")
    );
    assert_eq!(
        requests.retarget(Some(1), "note/c".to_string()),
        Act::Send(
            vec![Command::InboxRetarget {
                id: "in_1".to_string(),
                target: "note/c".to_string(),
            }],
            "inbox entry 1: pointing it at note/c.\n".to_string()
        )
    );
    assert!(
        requests.also_waiting().is_empty(),
        "both are being answered"
    );
    assert_eq!(
        requests.reject(None),
        say("No inbox entry is waiting for /reject.\n")
    );
    // An inbox sent for another reason, holding both as they were, is no
    // answer: nothing prints, and both are still being answered.
    let unrelated = requests.inbox(vec![entry("in_1", None, ""), entry("in_2", None, "")]);
    assert_eq!(unrelated, "");
    assert!(requests.busy());
    // The inbox after both: the accepted one is gone, which says nothing;
    // the retargeted one is pointed where it was asked, and waits.
    let text = requests.inbox(vec![entry("in_1", Some("note/c"), "")]);
    assert_eq!(
        text,
        "inbox entry 1 now goes to note/c, and waits for you: /accept 1 applies it there; \
         /retarget 1 KIND/ID points it at another item; /reject 1 drops it.\n"
    );
    assert!(!requests.busy());
    assert_eq!(
        requests.reject(Some(1)),
        Act::Send(
            vec![Command::InboxReject("in_1".to_string())],
            "inbox entry 1: rejecting it.\n".to_string()
        )
    );
    assert_eq!(requests.inbox(Vec::new()), "");
    assert_eq!(requests.list(), NO_REQUESTS);
    assert_eq!(
        requests.reject(Some(7)),
        say("There is no inbox entry 7; /requests lists what is open.\n")
    );
}

#[test]
fn an_entry_answered_elsewhere_stops_being_offered_and_keeps_its_number() {
    let mut requests = Requests::default();
    requests.inbox(vec![entry("in_1", None, "")]);
    assert_eq!(
        requests.inbox(Vec::new()),
        "inbox entry 1 is no longer waiting: it was answered elsewhere or withdrawn.\n"
    );
    assert!(
        requests.also_waiting().is_empty(),
        "it is no longer counted"
    );
    assert_eq!(requests.waiting(), Vec::<String>::new());
    assert_eq!(
        requests.accept(Some(1)),
        say("Inbox entry 1 isn't waiting for /accept.\n")
    );
    assert_eq!(requests.inbox(Vec::new()), "", "said once");
    // Back in the inbox (an accept that couldn't be placed), it keeps its
    // number.
    assert_eq!(
        requests.inbox(vec![entry("in_1", None, "")]),
        "inbox entry 1 waits for you again: No place suggested yet.\n  /accept 1 applies it \
         there; /retarget 1 KIND/ID points it at another item; /reject 1 drops it.\n"
    );
}

#[test]
fn only_its_own_refusal_puts_an_answered_entry_back() {
    let mut requests = Requests::default();
    requests.inbox(vec![entry("in_1", None, "")]);
    assert_eq!(requests.inbox_refused("in_1"), "", "nothing was under way");
    assert_eq!(requests.inbox_refused("in_9"), "", "an entry never seen");
    let _ = requests.accept(Some(1));
    assert_eq!(
        requests.inbox_refused("in_1"),
        "inbox entry 1 waits for you again: No place suggested yet.\n  /accept 1 applies it \
         there; /retarget 1 KIND/ID points it at another item; /reject 1 drops it.\n"
    );
    assert_eq!(requests.inbox_refused("in_1"), "", "said once");
    assert!(!requests.busy());
    assert_eq!(requests.also_waiting(), ["inbox entry 1"]);
}

#[test]
fn decline_and_dismiss_say_what_an_entry_s_number_is() {
    let mut requests = Requests::default();
    requests.inbox(vec![entry("in_1", None, "")]);
    for command in ["/decline", "/dismiss"] {
        let act = match command {
            "/decline" => requests.decline(Some(1)),
            _ => requests.dismiss(Some(1)),
        };
        assert_eq!(
            act,
            say(&format!(
                "{command} doesn't answer inbox entry 1: /accept 1, /retarget 1 KIND/ID or \
                 /reject 1 answers it.\n"
            ))
        );
    }
}

#[test]
fn accept_takes_the_proposal_or_the_entry_its_number_names() {
    let mut requests = Requests::default();
    requests.proposed(
        polywright_core::SpecialistProposalId("prop_1".to_string()),
        specialist("writer", "Writer"),
        Vec::new(),
    );
    requests.inbox(vec![entry("in_1", None, "")]);
    // The latest of either: the entry, numbered 2.
    assert_eq!(
        requests.accept(None),
        Act::Send(
            vec![Command::InboxAccept("in_1".to_string())],
            "inbox entry 2: accepting it.\n".to_string()
        )
    );
    // Then the proposal, the only one left.
    assert_eq!(
        requests.accept(None),
        Act::Send(
            vec![Command::AcceptSpecialist(
                polywright_core::SpecialistProposalId("prop_1".to_string())
            )],
            "agent proposal 1: adding Writer.\n".to_string()
        )
    );
}
