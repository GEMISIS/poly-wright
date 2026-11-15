//! Which way a panel request goes: a new panel and a rework open a
//! proposal, whatever the Project Agent calls; only a small change is made
//! in place.

use polywright_backend::tools::{DISPATCH_SPECIALIST, PROPOSE_PANEL};
use polywright_backend::{TurnItem, TurnRequest};
use polywright_core::Event;
use polywright_core::panel::{self, PanelStorage};
use polywright_core::panel_proposal::{PanelProposal, ProposalState};
use polywright_core::worker::ProposalEvent;
use serde_json::{Value, json};

use super::request::{ASKED, PASSED, PROPOSAL};
use super::route::{DESIGNER_REFUSED, rework_refused, reworked};
use super::tests::{shots_spec, story};
use super::*;
use crate::calls::NO_STATE;
use crate::panels::PANEL_DESIGNER;
use crate::tests::designer::with_designer;
use crate::tests::support::{Harness, Rig, Step, block, call, calls, reply};

/// What the user asks the Project Agent for.
const ASK: &str = "A panel where I can work on the shots";

/// What the test catalog's Panel Proposer is told.
const PROPOSER: &str = "You are the Panel Proposer.";

/// The proposals as next listed in `h`.
fn listed(h: &mut Harness) -> Vec<PanelProposal> {
    match h.next("the proposals", &|e| {
        matches!(e, Event::Proposal(ProposalEvent::Listed(_)))
    }) {
        Event::Proposal(ProposalEvent::Listed(proposals)) => proposals,
        other => unreachable!("{other:?}"),
    }
}

/// The Project Agent calling `tools` in one turn, then saying so.
fn agent(tools: Vec<(&str, &str, Value)>) -> Vec<Step> {
    let tools = tools
        .into_iter()
        .map(|(id, name, args)| call(id, name, args))
        .collect();
    vec![calls(tools), reply("Done.")]
}

/// What the Project Agent was told of its call `id`, and whether it was
/// refused, once the reasoner has had `count` requests.
fn told(h: &mut Harness, count: usize, id: &str) -> (String, bool) {
    let requests = h.requests(count);
    let answered = |request: &&TurnRequest| {
        request.instructions != PROPOSER
            && request
                .history
                .iter()
                .any(|item| matches!(item, TurnItem::ToolResult { id: call, .. } if call == id))
    };
    let request = requests.iter().find(answered).expect("the call's result");
    let result = request.history.iter().find_map(|item| match item {
        TurnItem::ToolResult {
            id: call,
            output,
            is_error,
        } if call == id => Some((output.clone(), *is_error)),
        _ => None,
    });
    result.unwrap()
}

/// Write the panel `id` into the project of `rig`.
fn keep_panel(rig: &Rig, id: &str) {
    let file = panel::from_text(&shots_spec(id)).unwrap();
    panel::write_panel(&rig.project.root, PanelStorage::Committed, &file).unwrap();
}

#[test]
fn the_project_agent_opens_a_proposal_with_the_user_s_words_and_what_it_found() {
    let mut steps = agent(vec![(
        "p",
        PROPOSE_PANEL,
        json!({"goal": " edit each shot ", "findings": " shots are items of the shot kind "}),
    )]);
    // The proposer's first turn, beside the Project Agent's.
    steps.push(reply("Done."));
    let mut h = story(steps).start();
    let main = h.open();
    assert_eq!(listed(&mut h), Vec::new(), "none yet");
    h.say(&main, ASK);
    let proposal = listed(&mut h).pop().unwrap();
    // Their own words, never the Project Agent's.
    assert_eq!(proposal.words, ASK);
    assert_eq!(proposal.origin, Some(main.clone()));
    assert_eq!(
        (&proposal.reworks, &proposal.state),
        (&None, &ProposalState::Open)
    );
    // The Project Agent hears at once, and is told to leave the panel be.
    let (said, refused) = told(&mut h, 3, "p");
    assert!(!refused, "{said}");
    assert!(
        said.starts_with("Opened a proposal for a new panel."),
        "{said}"
    );
    assert!(said.contains("nothing is built until they press Build it"));
    // The proposer is given what the Project Agent passed on, as no limit.
    let passed = "What they want it for: edit each shot\nWhat it found: shots are items of the \
                  shot kind";
    let proposals = Proposals::new(&h.rig.project.root);
    assert_eq!(proposals.passed(&proposal.id).as_deref(), Some(passed));
    let requests = h.requests(3);
    let proposer = requests
        .iter()
        .find(|request| request.instructions == PROPOSER)
        .unwrap();
    let region = block(proposer, PROPOSAL);
    assert!(
        region.starts_with(&format!("{ASKED}\n{ASK}\n\n{PASSED}\n{passed}\n\n")),
        "{region}"
    );
    // Its first turn is the user's words.
    let first = proposer.history.iter().find_map(|item| match item {
        TurnItem::User { text, .. } => Some(text.as_str()),
        _ => None,
    });
    assert_eq!(first, Some(ASK));
    h.stop();
}

#[test]
fn a_rework_is_proposed_on_the_panel_named_and_only_one_that_is_there() {
    let mut steps = agent(vec![
        (
            "ghost",
            PROPOSE_PANEL,
            json!({"goal": "g", "panel": "ghost"}),
        ),
        (
            "shots",
            PROPOSE_PANEL,
            json!({"goal": "g", "panel": "shots"}),
        ),
        ("blank", PROPOSE_PANEL, json!({"goal": "g", "panel": "  "})),
    ]);
    steps.extend([reply("Done."), reply("Done.")]);
    let rig = story(steps);
    keep_panel(&rig, "shots");
    let mut h = rig.start();
    let main = h.open();
    h.say(&main, ASK);
    let (ghost, refused) = told(&mut h, 4, "ghost");
    assert!(refused);
    assert_eq!(ghost, "There is no panel ghost to rework.");
    let (shots, refused) = told(&mut h, 4, "shots");
    assert!(!refused, "{shots}");
    assert!(
        shots.starts_with("Opened a proposal for a rework of the panel \"shots\"."),
        "{shots}"
    );
    // A panel named by nothing is a new one.
    let (blank, _) = told(&mut h, 4, "blank");
    assert!(blank.starts_with("Opened a proposal for a new panel."));
    let kept = Proposals::new(&h.rig.project.root).all();
    let reworks: Vec<Option<&str>> = kept
        .iter()
        .map(|proposal| proposal.reworks.as_deref())
        .collect();
    assert_eq!(reworks, [Some("shots"), None]);
    // With no finding passed on, only what it is for is.
    assert_eq!(
        Proposals::new(&h.rig.project.root)
            .passed(&kept[0].id)
            .as_deref(),
        Some("What they want it for: g")
    );
    h.stop();
}

#[test]
fn a_proposal_that_cant_be_opened_says_why_to_the_project_agent() {
    let steps = agent(vec![("p", PROPOSE_PANEL, json!({"goal": "g"}))]);
    let mut h = Rig::new(steps).without_state().start();
    let main = h.open();
    h.say(&main, ASK);
    assert_eq!(told(&mut h, 2, "p"), (NO_STATE.to_string(), true));
    h.stop();
}

#[test]
fn the_project_agent_cant_dispatch_the_designer_for_a_new_panel() {
    let designer = |title: &str, task: &str, new: Value| json!({"specialist": PANEL_DESIGNER, "title": title, "task": task, "new_panels": new});
    let steps = agent(vec![
        // A panel the project lacks.
        (
            "new",
            DISPATCH_SPECIALIST,
            designer("Gameplay", "A panel to play the game in.", json!([])),
        ),
        // One that exists, with a new one beside it.
        (
            "beside",
            DISPATCH_SPECIALIST,
            designer("Shots", "Change the shots panel.", json!(["levels"])),
        ),
    ]);
    let rig = with_designer(story(steps));
    keep_panel(&rig, "shots");
    let mut h = rig.start();
    let main = h.open();
    h.say(&main, "Make me a gameplay panel");
    for id in ["new", "beside"] {
        assert_eq!(told(&mut h, 2, id), (DESIGNER_REFUSED.to_string(), true));
    }
    h.turn_finished();
    assert!(h.rig.backend.started().is_empty(), "nothing started");
    h.stop();
}

#[test]
fn a_change_is_a_rework_by_what_the_two_specs_show() {
    let doc = |text: &str| panel::from_text(text).unwrap().doc;
    let before = doc(&shots_spec("shots"));
    // The same panel, retitled.
    let mut retitled = before.clone();
    retitled["title"] = json!("Every shot");
    assert_eq!(reworked(&before, &retitled), None);
    // Its one part showing something else.
    let mut table = before.clone();
    table["components"][0]["component"] = json!("view.table");
    let why = reworked(&before, &table).unwrap();
    assert_eq!(
        why,
        "its main part shows view.table in place of view.field_grid"
    );
    assert_eq!(
        rework_refused("shots", &why),
        "The panel \"shots\" wasn't changed: this reworks it (its main part shows view.table in \
         place of view.field_grid), and a rework is agreed with the user before it is made. \
         Call propose_panel with `panel` \"shots\" and what they asked for."
    );
    // A document that is no spec is the check's to speak for.
    assert_eq!(reworked(&before, &json!(null)), None);
    assert_eq!(reworked(&json!({"layout": 5}), &before), None);
}

#[test]
fn a_proposal_s_passed_words_are_kept_with_it_and_go_with_it() {
    let rig = story(Vec::new());
    let proposals = Proposals::new(&rig.project.root);
    let id = polywright_core::panel_proposal::ProposalId("pp_passed".to_owned());
    assert_eq!(proposals.passed(&id), None);
    proposals.keep_passed(&id, "What they want it for: g");
    assert_eq!(
        proposals.passed(&id).as_deref(),
        Some("What they want it for: g")
    );
}
