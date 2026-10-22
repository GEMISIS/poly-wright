//! A project of any kind: the Project Creator sets up a bakery's social
//! media the way it sets up software, with its kind and tools in the user's
//! words, a starting setup made for that kind of work, and no stack, test
//! runner or test command anywhere.

use polywright_backend::tools::{ASK_USER, CHECK_ENVIRONMENT, PROPOSE_PROJECT};
use polywright_core::conversation::{Answer, CreatorMode};
use polywright_core::store::StateStore;
use polywright_core::{Command, Event, MARKER_DIR};
use serde_json::{Value, json};

use super::creator::{creator_rig, start_creator};
use super::support::*;

/// The Project Creator's proposal for a bakery's social media.
fn bakery() -> Value {
    json!({
        "name": "Sweet Crumbs",
        "description": "Weekly posts for a neighbourhood bakery.",
        "kind": "social media for a bakery",
        "tools": ["Instagram", "Canva", "Google Sheets"],
        "rationale": "What the bakery already posts with, as they said.",
        "autonomy": "balanced",
        "starting_setup": "Create posts/ for each week's drafts, a post template, a content \
                           calendar and a publishing checklist, with a README on how a week's \
                           posts get made."
    })
}

/// A two-way product question.
fn ask(question: &str) -> Value {
    json!({
        "question": question, "door": "two_way", "category": "product", "impact": "high"
    })
}

#[test]
fn a_bakery_s_social_media_gets_a_starting_setup_with_no_stack_or_tests() {
    let rig = creator_rig(vec![
        calls(vec![call("env", CHECK_ENVIRONMENT, json!({}))]),
        calls(vec![call(
            "outcome",
            ASK_USER,
            ask("What should the posts do for the bakery?"),
        )]),
        calls(vec![call(
            "automate",
            ASK_USER,
            ask("Which stages should agents take on: ideas, drafts or the calendar?"),
        )]),
        calls(vec![call("p", PROPOSE_PROJECT, bakery())]),
    ]);
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "Social media for my bakery");
    let mut asked = Vec::new();
    for answer in ["Bring people in on weekends", "Ideas and drafts"] {
        let question = h.question();
        asked.push(question.prompt.clone());
        h.send(Command::AnswerQuestion {
            conversation: creator.clone(),
            question: question.id,
            answer: Answer::Text(answer.to_string()),
        });
    }
    let proposal = h.question();
    // Its questions were about the outcome and the workflow, not a stack
    // (the creator's instructions are tested where they are written).
    for question in &asked {
        for word in ["stack", "test", "framework", "language"] {
            assert!(!question.to_lowercase().contains(word), "{question}");
        }
    }
    assert_eq!(
        proposal.prompt,
        "Create \"Sweet Crumbs\"?\n\nWeekly posts for a neighbourhood bakery.\n\nKind: social \
         media for a bakery\nTools: Instagram, Canva, Google Sheets\nWhy: What the bakery \
         already posts with, as they said.\nHow much I check with you: Balanced, as your settings \
         say. Choose \"Change something\" to pick another.\n\nThis saves the project's configuration in its \
         folder, and starts setting it up."
    );
    h.send(Command::AnswerQuestion {
        conversation: creator.clone(),
        question: proposal.id,
        answer: Answer::Option(0),
    });
    h.next("the state", &|e| *e == Event::ProjectStateReady);
    h.task_started();

    let manifest = h.rig.store.inner.load_manifest().unwrap().unwrap();
    assert_eq!(manifest.kind.as_deref(), Some("social media for a bakery"));
    assert_eq!(manifest.tools, ["Instagram", "Canva", "Google Sheets"]);
    let setup = &h.rig.backend.wait_started(1)[0];
    assert_eq!(setup.specialist, "scaffolder");
    assert_eq!(setup.title, "Set up Sweet Crumbs");
    assert!(
        setup
            .instructions
            .starts_with("Create posts/ for each week's drafts")
    );
    assert!(setup.acceptance.is_empty(), "no test to pass");
    let project = setup
        .context
        .iter()
        .find(|(name, _)| name == "project")
        .map(|(_, text)| text.as_str())
        .unwrap_or_default();
    assert!(
        project.contains("kind = \"social media for a bakery\""),
        "{project}"
    );
    assert!(project.contains("tools = [\"Instagram\""), "{project}");
    // What the panel designer will be asked, once the setup is in.
    let record = h.rig.store.inner.load_creation().unwrap().unwrap();
    let request = record.panels_request.unwrap_or_default();
    assert!(
        request.contains("Kind: social media for a bakery\nTools: Instagram, Canva, Google Sheets")
    );
    assert!(request.contains("\nStarting setup: Create posts/"));
    for text in [&proposal.prompt, &setup.instructions, &request] {
        for word in ["Stack", "stack", "Scaffold", "test command"] {
            assert!(!text.contains(word), "{word} in {text}");
        }
    }
}

#[test]
fn a_new_project_in_an_empty_folder_is_not_mapped_and_has_no_map_to_keep() {
    let rig = creator_rig(vec![calls(vec![call("p", PROPOSE_PROJECT, bakery())])]);
    let root = rig.project.root.clone();
    std::fs::remove_file(root.join("index.html")).unwrap();
    std::fs::remove_dir_all(root.join("src")).unwrap();
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    // Nothing to read, so no explorer runs.
    h.say(&creator, "Social media for my bakery");
    let proposal = h.question();
    h.send(Command::AnswerQuestion {
        conversation: creator.clone(),
        question: proposal.id,
        answer: Answer::Option(0),
    });
    h.next("the state", &|e| *e == Event::ProjectStateReady);
    h.task_started();
    assert!(h.rig.store.inner.load_manifest().unwrap().is_some());
    assert!(
        !root
            .join(MARKER_DIR)
            .join(polywright_core::project_map::PROJECT_MAP_FILE)
            .exists()
    );
    let setup = &h.rig.backend.wait_started(1)[0];
    assert_eq!(setup.specialist, "scaffolder");
}
