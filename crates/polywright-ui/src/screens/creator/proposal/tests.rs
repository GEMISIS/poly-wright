use polywright_core::QuestionId;
use polywright_core::conversation::{QuestionOption, Role};

use super::*;
use crate::tests::fixtures::{conv, message, question};

/// The question the Project Creator asks to end the interview.
pub(crate) fn proposal_question(prompt: &str) -> Question {
    Question {
        id: QuestionId("proposal".to_string()),
        prompt: prompt.to_string(),
        options: vec![
            QuestionOption {
                label: "Create it".to_string(),
                description: String::new(),
            },
            QuestionOption {
                label: CHANGE.to_string(),
                description: String::new(),
            },
        ],
        ..question("proposal")
    }
}

const NEW: &str = "Create \"Northstar\"?\n\nA local-first planning app.\n\nSecond line.\n\n\
    Kind: desktop app\nTools: Tauri, TypeScript, \nWhy: Offline first.\n\nThis saves it.";

#[test]
fn a_new_project_proposal_reads_back_its_facts() {
    let proposal = parse(&proposal_question(NEW)).expect("a proposal");
    assert_eq!(
        proposal,
        Proposal {
            action: Action::Create,
            name: "Northstar".to_string(),
            description: "A local-first planning app.\n\nSecond line.".to_string(),
            kind: "desktop app".to_string(),
            tools: vec!["Tauri".to_string(), "TypeScript".to_string()],
            why: "Offline first.".to_string(),
            note: "This saves it.".to_string(),
        }
    );
}

#[test]
fn a_proposal_for_any_kind_of_project_reads_the_same_and_older_ones_still_read() {
    let channel = "Create \"Cooking with Sam\"?\n\nA weekly cooking video.\n\nKind: a weekly \
                   YouTube channel\nTools: DaVinci Resolve, YouTube Studio\nWhy: What you use \
                   now.\n\nThis saves it.";
    let proposal = parse(&proposal_question(channel)).expect("a proposal");
    assert_eq!(proposal.kind, "a weekly YouTube channel");
    assert_eq!(proposal.tools, ["DaVinci Resolve", "YouTube Studio"]);
    let older = NEW.replace("Tools:", "Stack:");
    let proposal = parse(&proposal_question(&older)).expect("a proposal");
    assert_eq!(
        proposal.tools,
        ["Tauri", "TypeScript"],
        "an older proposal's stack"
    );
}

#[test]
fn a_set_up_proposal_may_leave_facts_out() {
    let prompt = "Set up \"todo\"?\n\nKind: web app\n\nNothing else changes.";
    let proposal = parse(&proposal_question(prompt)).expect("a proposal");
    assert_eq!(proposal.action, Action::SetUp);
    assert_eq!(proposal.name, "todo");
    assert!(proposal.description.is_empty());
    assert!(proposal.tools.is_empty());
    assert!(proposal.why.is_empty());
    assert_eq!(proposal.note, "Nothing else changes.");
}

#[test]
fn other_questions_are_not_proposals() {
    assert_eq!(parse(&question("q")), None, "no Change something");
    let two_way = Question {
        door: Door::TwoWay,
        ..proposal_question(NEW)
    };
    assert_eq!(parse(&two_way), None, "not a one-way door");
    let one_option = Question {
        options: vec![proposal_question(NEW).options[1].clone()],
        ..proposal_question(NEW)
    };
    assert_eq!(parse(&one_option), None);
    for prompt in [
        "Delete \"x\"?\n\nKind: a",
        "Create \"x\"\n\nKind: a",
        "Create \"x\"?\n\nno facts",
    ] {
        assert_eq!(parse(&proposal_question(prompt)), None, "{prompt}");
    }
}

#[test]
fn a_proposal_is_open_until_it_is_answered_or_sent_back() {
    let mut conversation = Conversation::default();
    assert!(open(&conversation).is_none(), "no conversation");
    conversation.opened(conv(), Vec::new(), Default::default());
    assert!(open(&conversation).is_none(), "no question");
    let asked = proposal_question(NEW);
    conversation.added(
        &conv(),
        message(Role::Agent, MessageContent::Question(asked.clone())),
    );
    assert_eq!(
        open(&conversation).map(|(_, q, _)| q.id.clone()),
        Some(asked.id.clone())
    );
    conversation
        .answering
        .insert(asked.id.clone(), Answer::Option(0));
    assert!(open(&conversation).is_some(), "accepting keeps it on show");
    conversation
        .answering
        .insert(asked.id.clone(), Answer::Text("smaller".to_string()));
    assert!(open(&conversation).is_none(), "sent back to the interview");
    conversation.answering.clear();
    conversation.added(
        &conv(),
        message(Role::Agent, MessageContent::Question(question("later"))),
    );
    assert!(open(&conversation).is_none(), "a later question is not one");
}
