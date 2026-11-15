//! Building a proposal: started only by the user, from the approved
//! draft, with the proposal as the run's plan; done when its panel lands.

use polywright_backend::tools::DraftPanelArgs;
use polywright_core::conversation::MessageContent;
use polywright_core::panel::{self, PanelStorage};
use polywright_core::panel_proposal::{
    NeedFirst, PanelProposal, ProposalBrief, ProposalId, ProposalState,
};
use polywright_core::task::{TaskDisposition, TaskStatus};
use polywright_core::worker::{ProposalCommand, ProposalEvent, Subject};
use polywright_core::{Command, Event, TaskId};
use serde_json::json;

use super::build::{
    BUILDING, BUILDS, NEEDS_NEXT, NO_DESIGNER, NO_DRAFT, NOWHERE, STALE, built_by,
    enter_at_writers, plan, writer_brief,
};
use super::tests::{brief, shots_spec, story};
use super::*;
use crate::context_mcp::{PlannedMain, mains_of};
use crate::panels::PANEL_DESIGNER;
use crate::tests::designer::{designed, finish, record};
use crate::tests::support::{Harness, Rig};

/// The proposal the tests build.
fn id() -> ProposalId {
    ProposalId("pp_build".to_owned())
}

/// A rig of the story's project with the panel designer, a real copy per
/// task, and a proposal whose `brief` and draft `spec` are kept as given.
fn building(brief: Option<ProposalBrief>, spec: Option<&str>) -> Rig {
    let rig = shipped(story(Vec::new())).with_lander();
    let proposals = Proposals::new(&rig.project.root);
    proposals.put(PanelProposal {
        id: id(),
        words: "A panel where I can work on the shots".to_owned(),
        reworks: None,
        origin: None,
        conversation: polywright_core::ConversationId("conv_pp".to_owned()),
        brief,
        draft: None,
        state: ProposalState::Open,
        at: chrono::Utc::now(),
    });
    if let Some(spec) = spec {
        let file = proposals.draft_file(&id());
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, spec).unwrap();
    }
    rig
}

/// `rig`, with the panel designer as it ships: a build sends what only
/// its graph declares.
fn shipped(mut rig: Rig) -> Rig {
    let catalog = polywright_agents::catalog();
    let designer = catalog.specialist(PANEL_DESIGNER).cloned();
    rig.catalog.specialists.push(designer.expect("it ships"));
    rig
}

/// Press Build it in `h`.
fn build(h: &Harness) {
    h.send(Command::Proposal(ProposalCommand::Build(id())));
}

/// The proposals as last listed in `h`, once that list is one `ready`
/// takes: lists come from the worker's own threads, between a task's
/// other news, so the latest is looked at, never the next.
fn listed(h: &mut Harness, ready: &dyn Fn(&[PanelProposal]) -> bool) -> Vec<PanelProposal> {
    let latest = |events: &[Event]| {
        events.iter().rev().find_map(|event| match event {
            Event::Proposal(ProposalEvent::Listed(proposals)) => Some(proposals.clone()),
            _ => None,
        })
    };
    h.until("the proposals", &|events| {
        latest(events).is_some_and(|proposals| ready(&proposals))
    });
    latest(&h.all()).expect("just seen")
}

/// Whether `proposals` is the one proposal, standing as `state` says.
fn stands(proposals: &[PanelProposal], state: fn(&ProposalState) -> bool) -> bool {
    matches!(proposals, [one] if state(&one.state))
}

#[test]
fn build_it_starts_the_designer_from_the_approved_draft_and_the_panel_lands() {
    let spec = shots_spec("shots");
    let mut h = building(Some(brief()), Some(&spec)).start();
    let main = h.open();
    listed(&mut h, &|all| {
        stands(all, |state| *state == ProposalState::Open)
    });
    build(&h);
    // The build is a designer task, in the conversation the user has open.
    let task = h.task_started();
    let building = listed(&mut h, &|all| {
        stands(all, |state| matches!(state, ProposalState::Building { .. }))
    });
    assert_eq!(
        building[0].state,
        ProposalState::Building { task: task.clone() }
    );
    let request = h.rig.backend.started_task(&task);
    assert_eq!(request.specialist, PANEL_DESIGNER);
    assert_eq!(request.title, "Build the Shots panel");
    assert!(
        request
            .instructions
            .contains("Build the panel shots as the user approved it")
    );
    assert!(request.constraints.contains(&format!("{BUILDS}pp_build.")));
    let said = |name: &str| {
        let found = request.context.iter().find(|(input, _)| input == name);
        found.map(|(_, text)| text.clone()).unwrap_or_default()
    };
    // What the user asked for, in their own words, is its request.
    assert!(said("request").contains("A panel where I can work on the shots"));
    // It starts at its writers: the proposal is the plan.
    assert_eq!(request.graph["entry"], "write");
    // The approved draft is the panel's file in its copy, before it runs.
    let file = panel::panel_path(&request.workdir, PanelStorage::Committed, "shots");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), spec);
    // And what the proposal says the panel is for is recorded.
    let root = h.rig.project.root.clone();
    assert_eq!(
        mains_of(&root, &task.0).get("shots"),
        Some(&PlannedMain {
            component: "view.field_grid".to_owned(),
            what: "the shot's fields".to_owned(),
            entry: None,
        })
    );
    // A second press while it builds is refused.
    build(&h);
    assert_eq!(h.refused(&Subject::Settings), BUILDING);
    // Its writer did nothing more: the draft lands as the panel all the
    // same, and the proposal is done.
    finish(&h, &task, TaskStatus::Succeeded, &designed(&[], &[]));
    h.message("the build's card", &|content| {
        matches!(content, MessageContent::TaskFinished { summary, .. }
            if summary.starts_with("Added Shots."))
    });
    listed(&mut h, &|all| all.is_empty());
    assert_eq!(record(&h, &task).disposition, TaskDisposition::Landed);
    let landed = panel::panel_path(&root, PanelStorage::Committed, "shots");
    assert_eq!(std::fs::read_to_string(landed).unwrap(), spec);
    assert_eq!(record(&h, &task).conversation, Some(main));
    h.stop();
}

#[test]
fn a_build_reports_where_the_panel_was_asked_for_else_where_the_user_is() {
    let spec = shots_spec("shots");
    let rig = building(Some(brief()), Some(&spec));
    let mut h = rig.start();
    let main = h.open();
    // Asked for in a conversation that is no longer open here: the build
    // reports in the one the user has open.
    let proposals = Proposals::new(&h.rig.project.root);
    let elsewhere = polywright_core::ConversationId("conv_gone".to_owned());
    proposals.change(&id(), |proposal| proposal.origin = Some(elsewhere));
    let rig = h.stop();
    let mut h = rig.start();
    assert_eq!(h.open(), main);
    build(&h);
    let task = h.task_started();
    assert_eq!(record(&h, &task).conversation, Some(main.clone()));
    h.rig.backend.started_task(&task);
    finish(&h, &task, TaskStatus::Cancelled, "");
    listed(&mut h, &|all| {
        stands(all, |state| *state == ProposalState::Open)
    });
    // Asked for in the open one: it reports there.
    let rig = h.stop();
    let proposals = Proposals::new(&rig.project.root);
    proposals.change(&id(), |proposal| proposal.origin = Some(main.clone()));
    let mut h = rig.start();
    assert_eq!(h.open(), main);
    build(&h);
    let task = h.task_started();
    assert_eq!(record(&h, &task).conversation, Some(main));
    h.stop();
}

#[test]
fn a_build_that_fails_leaves_the_proposal_open_again() {
    let spec = shots_spec("shots");
    let mut h = building(Some(brief()), Some(&spec)).start();
    h.open();
    build(&h);
    let task = h.task_started();
    listed(&mut h, &|all| {
        stands(all, |state| matches!(state, ProposalState::Building { .. }))
    });
    h.rig.backend.started_task(&task);
    // Stopped by the user: nothing lands, and the proposal waits again.
    h.send(Command::StopTask(task.clone()));
    finish(&h, &task, TaskStatus::Cancelled, "");
    let reopened = listed(&mut h, &|all| {
        stands(all, |state| *state == ProposalState::Open)
    });
    assert_eq!(reopened[0].brief, Some(brief()));
    let root = h.rig.project.root.clone();
    assert!(!panel::panel_path(&root, PanelStorage::Committed, "shots").exists());
    h.stop();
}

#[test]
fn a_rework_builds_over_the_panel_where_it_is_kept() {
    let rig = building(None, None);
    // The panel it reworks is kept on this machine.
    let locked = panel::from_text(&shots_spec("locked")).unwrap();
    panel::write_panel(&rig.project.root, PanelStorage::Local, &locked).unwrap();
    let reworked = shots_spec("locked").replace("title: Shots", "title: Every shot");
    let proposals = Proposals::new(&rig.project.root);
    proposals.change(&id(), |proposal| {
        proposal.reworks = Some("locked".to_owned());
        proposal.brief = Some(ProposalBrief {
            panel_id: "locked".to_owned(),
            main: None,
            ..brief()
        });
    });
    std::fs::create_dir_all(proposals.draft_file(&id()).parent().unwrap()).unwrap();
    std::fs::write(proposals.draft_file(&id()), &reworked).unwrap();
    let mut h = rig.start();
    h.open();
    build(&h);
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    assert!(request.instructions.contains("Rework the panel locked"));
    // Written where the panel is, and no main is recorded for none said.
    let file = panel::panel_path(&request.workdir, PanelStorage::Local, "locked");
    assert_eq!(std::fs::read_to_string(file).unwrap(), reworked);
    assert!(mains_of(&h.rig.project.root, &task.0).is_empty());
    finish(&h, &task, TaskStatus::Succeeded, &designed(&[], &[]));
    h.message("the build's card", &|content| {
        matches!(content, MessageContent::TaskFinished { .. })
    });
    let root = h.rig.project.root.clone();
    let landed = panel::panel_path(&root, PanelStorage::Local, "locked");
    assert_eq!(std::fs::read_to_string(landed).unwrap(), reworked);
    h.stop();
}

#[test]
fn a_proposal_is_built_only_when_there_is_a_draft_that_still_checks_and_somewhere_to_report() {
    // Gone.
    let mut h = shipped(story(Vec::new())).with_lander().start();
    h.open();
    build(&h);
    assert_eq!(h.refused(&Subject::Settings), NO_SUCH_PROPOSAL);
    h.stop();
    // No brief, then no draft.
    for (brief, spec) in [(None, Some(shots_spec("shots"))), (Some(brief()), None)] {
        let mut h = building(brief, spec.as_deref()).start();
        h.open();
        build(&h);
        assert_eq!(h.refused(&Subject::Settings), NO_DRAFT);
        h.stop();
    }
    // Things to make first, which a build can't yet.
    let needy = ProposalBrief {
        needs_first: vec![NeedFirst::Command {
            id: "play".to_owned(),
            title: "Play".to_owned(),
            argv: vec!["./game".to_owned()],
            why: "to run it".to_owned(),
        }],
        ..brief()
    };
    let mut h = building(Some(needy), Some(&shots_spec("shots"))).start();
    h.open();
    build(&h);
    assert_eq!(h.refused(&Subject::Settings), NEEDS_NEXT);
    h.stop();
    // A draft the project moved on from: the shot it binds is gone.
    let stale = shots_spec("shots").replace("shot/opening", "shot/closing");
    let mut h = building(Some(brief()), Some(&stale)).start();
    h.open();
    build(&h);
    let refused = h.refused(&Subject::Settings);
    assert!(refused.starts_with(STALE), "{refused}");
    assert!(refused.contains("shot/closing"), "{refused}");
    h.stop();
    // No panel designer in this build.
    let rig = story(Vec::new()).with_lander();
    let proposals = Proposals::new(&rig.project.root);
    proposals.put(PanelProposal {
        id: id(),
        words: "x".to_owned(),
        reworks: None,
        origin: None,
        conversation: polywright_core::ConversationId("conv_pp".to_owned()),
        brief: Some(brief()),
        draft: None,
        state: ProposalState::Open,
        at: chrono::Utc::now(),
    });
    std::fs::create_dir_all(proposals.draft_file(&id()).parent().unwrap()).unwrap();
    std::fs::write(proposals.draft_file(&id()), shots_spec("shots")).unwrap();
    let mut h = rig.start();
    h.open();
    build(&h);
    assert_eq!(h.refused(&Subject::Settings), NO_DESIGNER);
    h.stop();
    // Nowhere to report: no conversation is open.
    let unit = building(Some(brief()), Some(&shots_spec("shots"))).unit();
    unit.service.build_proposal(&id());
    let refused = unit.events().into_iter().find_map(|event| match event {
        Event::Refused { message, .. } => Some(message),
        _ => None,
    });
    assert_eq!(refused.as_deref(), Some(NOWHERE));
    let kept = unit.service.panels.proposals.get(&id()).unwrap();
    assert_eq!(kept.state, ProposalState::Open);
}

#[test]
fn a_build_is_known_by_its_task_s_constraint_and_its_plan_is_the_proposal() {
    assert_eq!(built_by(&[]), None);
    let lines = vec![
        "New panels this task may create: shots.".to_owned(),
        format!("{BUILDS}pp_build."),
    ];
    assert_eq!(built_by(&lines), Some(id()));
    // The writer is told the spec is there, to read, check and look at.
    let told = writer_brief(&brief());
    for said in [
        "its spec is already written in your copy exactly as they approved it",
        "Read it with items__read_panel_spec, check it with items__check_panel_spec, then look \
         at it with items__look_panel",
        "never drop a component it holds",
        "What it is for: Pick a shot and edit it.",
        "What it holds:\n- The shot: The opening shot's fields.",
    ] {
        assert!(told.contains(said), "{said:?} in {told}");
    }
    let bare = ProposalBrief {
        sections: Vec::new(),
        ..brief()
    };
    assert!(!writer_brief(&bare).contains("What it holds"));
    let planned: serde_json::Value = serde_json::from_str(&plan(&brief())).unwrap();
    assert_eq!(planned[0]["id"], "shots");
    assert_eq!(planned[0]["title"], "Shots");
    assert_eq!(planned[0]["brief"], told);
    assert_eq!(planned[0]["jobs"], json!([]));
    // The shipped designer enters at its writers with the plan seeded.
    let shipped = polywright_agents::catalog();
    let designer = shipped.specialist(PANEL_DESIGNER).unwrap();
    let mut graph = designer.graph.clone();
    assert_eq!(graph["entry"], "plan");
    enter_at_writers(&mut graph, "the plan".to_owned());
    assert_eq!(graph["entry"], "write");
    let regions = graph["layout"]["regions"].as_array().unwrap();
    let region = regions.iter().find(|region| region["name"] == "plan");
    assert_eq!(region.unwrap()["seed"]["literal"], "the plan");
    assert!(
        graph["stages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|stage| stage["name"] == "write"),
        "the stage it enters at is there"
    );
    // A graph with no plan region still enters at its writers.
    let mut bare = json!({"stages": []});
    enter_at_writers(&mut bare, "the plan".to_owned());
    assert_eq!(bare, json!({"stages": [], "entry": "write"}));
}

#[test]
fn only_a_build_s_end_touches_its_proposal_and_a_gone_one_seeds_nothing() {
    let unit = building(Some(brief()), Some(&shots_spec("shots"))).unit();
    let service = &unit.service;
    let work = tempfile::tempdir().unwrap();
    let task = TaskId("task_x".to_owned());
    let mut graph = json!({"entry": "plan"});
    // Another designer task, and a build whose proposal is gone.
    let gone = vec![format!("{BUILDS}pp_gone.")];
    for constraints in [Vec::new(), gone] {
        service.seed_build(&task, &constraints, work.path(), &mut graph);
        assert_eq!(graph, json!({"entry": "plan"}));
    }
    assert!(!work.path().join(".polywright").exists());
    // A copy the draft can't be written into: the run still enters at its
    // writers, who write the panel from their brief.
    let blocked = work.path().join("blocked");
    std::fs::write(&blocked, "a file where a folder should be").unwrap();
    service.seed_build(&task, &[format!("{BUILDS}pp_build.")], &blocked, &mut graph);
    assert_eq!(graph["entry"], "write");
    // What the panel is for can't be recorded: said in the log, and the
    // run goes on.
    let unrecorded = TaskId("task_y".to_owned());
    let staged = polywright_context::stage::StagedRun::new(&unit.rig.project.root, &unrecorded.0);
    std::fs::create_dir_all(staged.dir()).unwrap();
    std::fs::write(staged.dir().join("main"), "a file where a folder should be").unwrap();
    let mut again = json!({"entry": "plan"});
    service.seed_build(
        &unrecorded,
        &[format!("{BUILDS}pp_build.")],
        work.path(),
        &mut again,
    );
    assert_eq!(again["entry"], "write");
    assert!(mains_of(&unit.rig.project.root, &unrecorded.0).is_empty());
    // A build whose proposal lost its brief or its draft seeds nothing.
    let proposals = &service.panels.proposals;
    for (lost, brief) in [("pp_nobrief", None), ("pp_nodraft", Some(brief()))] {
        proposals.put(PanelProposal {
            id: ProposalId(lost.to_owned()),
            brief,
            ..proposals.get(&id()).unwrap()
        });
        if lost == "pp_nobrief" {
            let file = proposals.draft_file(&ProposalId(lost.to_owned()));
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, shots_spec("shots")).unwrap();
        }
        let mut graph = json!({"entry": "plan"});
        service.seed_build(
            &task,
            &[format!("{BUILDS}{lost}.")],
            work.path(),
            &mut graph,
        );
        assert_eq!(graph, json!({"entry": "plan"}), "{lost}");
    }
    // Another task's end changes no proposal.
    let other = crate::panels::tests::designer_task(work.path(), "shots");
    service.build_ended(&other, &TaskStatus::Succeeded);
    assert!(service.panels.proposals.get(&id()).is_some());
    // A draft changed after it was checked is checked again at the build.
    let conversation = service.panels.proposals.get(&id()).unwrap().conversation;
    let drafted = service.draft_panel(
        &conversation,
        &DraftPanelArgs {
            spec: shots_spec("shots"),
        },
    );
    assert!(drafted.is_ok(), "{drafted:?}");
    unit.events();
}
