//! Bugs in PolyWright's background work are contained: a panic while
//! handling one command, running one job, driving one turn or following
//! one task fails just that, the user is told, and the service goes on.

use polywright_core::conversation::MessageContent;
use polywright_core::worker::split_details;
use polywright_core::{ActivityOutcome, Command, Event};

use super::support::*;

#[test]
fn a_command_whose_handler_panics_fails_and_the_next_still_works() {
    let rig = Rig::new(Vec::new());
    rig.store.fail.set("panic:load_decisions");
    let mut h = rig.start();
    h.send(Command::LoadDecisions);
    let notice = h.notice();
    let (plain, details) = split_details(&notice);
    assert!(
        plain.starts_with("PolyWright hit a bug while handling “load decisions”"),
        "{plain}"
    );
    assert!(plain.contains("crash report was saved"), "{plain}");
    assert_eq!(details, Some("a bug in load_decisions"));
    h.rig.store.fail.clear("panic:load_decisions");
    h.send(Command::LoadDecisions);
    h.next("the ledger", &|e| matches!(e, Event::Decisions(_)));
    h.stop();
}

#[test]
fn a_job_that_panics_ends_alone_and_the_next_job_runs() {
    let unit = Rig::new(Vec::new()).unit();
    unit.service
        .spawn(Box::new(|_| panic!("a bug in a background job")));
    unit.service
        .spawn(Box::new(|service| service.load_workspace()));
    let events = unit.events();
    let bug = events.iter().find_map(|event| match event {
        Event::Notice { text, .. } => Some(split_details(text)),
        _ => None,
    });
    let (plain, details) = bug.expect("the bug is told");
    assert!(plain.contains("while working in the background"), "{plain}");
    assert_eq!(details, Some("a bug in a background job"));
    assert!(
        events.iter().any(|e| matches!(e, Event::Workspace(_))),
        "{events:?}"
    );
}

#[test]
fn a_bug_after_a_task_ended_leaves_it_as_it_ended() {
    let unit = Rig::new(Vec::new()).unit();
    let gone = polywright_core::TaskId("gone".to_string());
    unit.service.task_hit_bug(&gone, "a bug after the end");
    assert!(unit.events().is_empty());
}

#[test]
fn a_turn_that_hits_a_bug_ends_and_the_conversation_goes_on() {
    let mut h = Rig::new(vec![panics(), reply("Fine now.")]).start();
    let conversation = h.open();
    h.say(&conversation, "Do it");
    let said = h.notice_message();
    assert!(
        said.starts_with("PolyWright hit a bug while the agent was working"),
        "{said}"
    );
    h.turn_finished();
    h.next("the failed turn", &|e| {
        matches!(e, Event::ActivityFinished { outcome: ActivityOutcome::Failed { message }, .. } if message == "PolyWright hit a bug: a bug while the model was called")
    });
    h.say(&conversation, "Again");
    h.message(
        "the reply",
        &|c| matches!(c, MessageContent::Text { text } if text == "Fine now."),
    );
    h.stop();
}
