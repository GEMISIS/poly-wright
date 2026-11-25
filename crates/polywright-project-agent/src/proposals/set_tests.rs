//! A set of proposals: told apart by panel id, discussed in one
//! conversation, and built one after another.

use polywright_backend::tools::{DraftPanelArgs, DropPanelArgs};
use polywright_core::conversation::ConversationKind;
use polywright_core::panel_proposal::{
    Draft, FieldSketch, NeedFirst, PanelProposal, ProposalBrief, ProposalId, ProposalState,
};
use polywright_core::store::TranscriptRecord;
use polywright_core::task::TaskStatus;
use polywright_core::worker::{ProposalCommand, Subject};
use polywright_core::{Command, ConversationId, TaskId};

use super::build::NO_DESIGNER;
use super::build_tests::{listed, shipped};
use super::draft::FIX_DRAFT;
use super::request::{ASKED, NO_BRIEF, NO_DRAFT, PASSED, SET, set_text};
use super::set::{LAST_PANEL, MAX_SET, NOT_A_SET, SET_BUILDING, SET_FULL};
use super::tests::{brief, shots_spec, story};
use super::*;
use crate::panels::PANEL_DESIGNER;
use crate::tests::designer::{designed, finish};
use crate::tests::support::{Harness, Rig, Unit};

/// The conversation the set is discussed in.
fn talk() -> ConversationId {
    ConversationId("conv_set".to_owned())
}

/// The id of the set's panel `panel`.
fn id(panel: &str) -> ProposalId {
    ProposalId(format!("pp_{panel}"))
}

/// A brief for the panel `panel`, needing `needs` first.
fn brief_of(panel: &str, needs: Vec<NeedFirst>) -> ProposalBrief {
    ProposalBrief {
        title: panel.to_owned(),
        panel_id: panel.to_owned(),
        main: None,
        needs_first: needs,
        ..brief()
    }
}

/// One panel of the set: `panel`, with a brief, and a draft when `drafted`.
fn member(panel: &str, drafted: bool) -> PanelProposal {
    PanelProposal {
        id: id(panel),
        words: "A storyboard tool".to_owned(),
        reworks: None,
        origin: None,
        conversation: talk(),
        brief: Some(brief_of(panel, Vec::new())),
        draft: drafted.then(|| Draft {
            revision: 1,
            hash: "h".to_owned(),
        }),
        state: ProposalState::Open,
        made: 0,
        set: true,
        left: Vec::new(),
        at: Timestamp::now(),
    }
}

/// Keep `members` in the project of `rig`, each with its draft's file
/// when it has a draft.
fn keep(rig: &Rig, members: &[PanelProposal]) {
    let proposals = Proposals::new(&rig.project.root);
    for member in members {
        proposals.put(member.clone());
        if member.draft.is_some() {
            let panel = &member.brief.as_ref().unwrap().panel_id;
            let file = proposals.draft_file(&member.id);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, shots_spec(panel)).unwrap();
        }
    }
}

/// A unit of the story's project keeping `members`.
fn unit(members: &[PanelProposal]) -> Unit {
    let rig = story(Vec::new());
    keep(&rig, members);
    rig.unit()
}

/// How each proposal kept stands, by its panel.
fn states(unit: &Unit) -> Vec<(String, ProposalState)> {
    let all = unit.service.panels.proposals.all();
    all.into_iter()
        .map(|member| (member.title(), member.state))
        .collect()
}

/// A kind the project lacks, to add first.
fn prop_kind() -> NeedFirst {
    NeedFirst::Kind {
        id: "prop".to_owned(),
        fields: vec![FieldSketch {
            name: "label".to_owned(),
            holds: "text".to_owned(),
            about: "What it is called.".to_owned(),
        }],
        why: "Props are not kept yet.".to_owned(),
    }
}

/// A command the project lacks, to add first.
fn play_command() -> NeedFirst {
    NeedFirst::Command {
        id: "play".to_owned(),
        title: "Play".to_owned(),
        argv: vec!["./play".to_owned()],
        why: "To play it.".to_owned(),
    }
}

#[test]
fn a_set_s_briefs_are_told_apart_by_panel_id_and_a_new_id_adds_a_panel() {
    // The set starts as one proposal with nothing written.
    let lead = PanelProposal {
        brief: None,
        ..member("lead", false)
    };
    let unit = unit(&[lead]);
    let service = &unit.service;
    let titles = || -> Vec<String> {
        let all = service.panels.proposals.all();
        all.iter().map(PanelProposal::title).collect()
    };
    // The first brief fills it; one for another id adds a panel beside it.
    service
        .set_proposal(&talk(), brief_of("shots", Vec::new()))
        .unwrap();
    assert_eq!(titles(), ["shots"]);
    service
        .set_proposal(&talk(), brief_of("cast", Vec::new()))
        .unwrap();
    assert_eq!(titles(), ["shots", "cast"]);
    let all = service.panels.proposals.all();
    assert_eq!(all[0].id, id("lead"), "the first is the one there was");
    let added = &all[1];
    assert_ne!(added.id, all[0].id);
    assert!(added.set && added.draft.is_none());
    assert_eq!(
        (&added.conversation, added.words.as_str(), &added.state),
        (&talk(), "A storyboard tool", &ProposalState::Open)
    );
    // Written again, a panel is changed where it is.
    let again = ProposalBrief {
        purpose: "Cast the story.".to_owned(),
        ..brief_of("cast", Vec::new())
    };
    service.set_proposal(&talk(), again.clone()).unwrap();
    assert_eq!(titles(), ["shots", "cast"]);
    assert_eq!(service.panels.proposals.all()[1].brief, Some(again));
    // One that doesn't hold together adds nothing.
    let empty = ProposalBrief {
        purpose: String::new(),
        ..brief_of("places", Vec::new())
    };
    assert!(service.set_proposal(&talk(), empty).is_err());
    assert_eq!(titles(), ["shots", "cast"]);
    // A set holds six panels at most.
    for panel in ["a", "b", "c", "d"] {
        service
            .set_proposal(&talk(), brief_of(panel, Vec::new()))
            .unwrap();
    }
    assert_eq!(titles().len(), MAX_SET);
    assert_eq!(
        service.set_proposal(&talk(), brief_of("g", Vec::new())),
        Err(SET_FULL.to_string())
    );
    // A proposal of one panel is written over, whatever its id.
    let single = ConversationId("conv_one".to_owned());
    service.panels.proposals.put(PanelProposal {
        id: id("one"),
        conversation: single.clone(),
        set: false,
        ..member("one", false)
    });
    service
        .set_proposal(&single, brief_of("other", Vec::new()))
        .unwrap();
    assert_eq!(service.panels.proposals.members(&single).len(), 1);
    // A set that is gone has nothing to write to.
    let gone = ConversationId("conv_gone".to_owned());
    for result in [
        service.set_proposal(&gone, brief_of("x", Vec::new())),
        service.draft_panel(
            &gone,
            &DraftPanelArgs {
                spec: shots_spec("x"),
            },
        ),
        service.drop_panel(
            &gone,
            &DropPanelArgs {
                panel_id: "x".to_owned(),
            },
        ),
    ] {
        assert_eq!(result, Err(PROPOSAL_GONE.to_string()));
    }
}

#[test]
fn what_a_set_needs_first_is_listed_once_and_bound_by_every_panel() {
    let task = NeedFirst::Task {
        specialist: "coder".to_owned(),
        title: "Read the props".to_owned(),
        what: "Load them.".to_owned(),
        reads: Vec::new(),
    };
    let needs = vec![task.clone(), prop_kind(), play_command()];
    let first = PanelProposal {
        brief: Some(brief_of("shots", needs.clone())),
        ..member("shots", false)
    };
    let unit = unit(&[first, member("cast", false)]);
    let service = &unit.service;
    let cast = service.panels.proposals.get(&id("cast")).unwrap();
    assert_eq!(service.needs_beside(&cast), needs);
    // Another panel listing the same kind or command is told to bind it.
    let twice = brief_of("cast", vec![task.clone(), prop_kind(), play_command()]);
    assert_eq!(
        service.shared_problems(&cast, &twice),
        [
            "needs_first[1]: another panel of this set already adds the kind prop; list it \
             once, there, and bind it here.",
            "needs_first[2]: another panel of this set already adds the command play; list it \
             once, there, and bind it here.",
        ]
    );
    let refused = service.set_proposal(&talk(), twice).unwrap_err();
    assert!(refused.contains("already adds the kind prop"), "{refused}");
    // The panel that lists them may write them again, and other needs
    // are each panel's own.
    let shots = service.panels.proposals.get(&id("shots")).unwrap();
    let own = brief_of("shots", vec![prop_kind(), play_command()]);
    assert!(service.shared_problems(&shots, &own).is_empty());
    assert!(
        service
            .shared_problems(&cast, &brief_of("cast", vec![task]))
            .is_empty()
    );
    // A draft binds what another panel of its set adds first.
    let table = "panel_id: cast\ntitle: Cast\nlayout: main\ncomponents:\n  - slot: main\n    \
                 component: view.table\n    bind: { items: [prop] }\n";
    let drafted = service.draft_panel(
        &talk(),
        &DraftPanelArgs {
            spec: table.to_owned(),
        },
    );
    assert!(drafted.is_ok(), "{drafted:?}");
    // Outside a set there is nothing beside a proposal.
    let alone = PanelProposal {
        set: false,
        ..cast.clone()
    };
    assert!(service.needs_beside(&alone).is_empty());
    assert!(service.shared_problems(&alone, &own).is_empty());
}

#[test]
fn a_set_s_draft_goes_to_the_panel_it_names() {
    let unit = unit(&[member("shots", false), member("cast", false)]);
    let service = &unit.service;
    let draft = |spec: String| service.draft_panel(&talk(), &DraftPanelArgs { spec });
    draft(shots_spec("cast")).unwrap();
    let proposals = &service.panels.proposals;
    let revision = |panel: &str| {
        let member = proposals.get(&id(panel)).unwrap();
        member.draft.map(|draft| draft.revision)
    };
    assert_eq!((revision("shots"), revision("cast")), (None, Some(1)));
    assert_eq!(proposals.draft_text(&id("cast")), Some(shots_spec("cast")));
    assert_eq!(proposals.draft_text(&id("shots")), None);
    draft(shots_spec("cast")).unwrap();
    assert_eq!(revision("cast"), Some(2));
    // A panel the set has no brief for is proposed first.
    assert_eq!(
        draft(shots_spec("places")),
        Err(
            "No panel \"places\" is proposed in this set: call set_proposal for it first, \
             with this panel_id."
                .to_owned()
        )
    );
    // A spec that reads as no panel is the check's to refuse.
    let unread = draft("panel_id: [".to_owned()).unwrap_err();
    assert!(unread.starts_with(FIX_DRAFT), "{unread}");
}

#[test]
fn a_panel_is_dropped_from_a_set_that_keeps_at_least_one() {
    let building = PanelProposal {
        state: ProposalState::Building {
            task: TaskId("t".to_owned()),
        },
        ..member("cast", true)
    };
    let unit = unit(&[member("shots", true), building, member("places", false)]);
    let service = &unit.service;
    let drop = |talk: &ConversationId, panel: &str| {
        let panel_id = panel.to_owned();
        service.drop_panel(talk, &DropPanelArgs { panel_id })
    };
    assert_eq!(
        drop(&talk(), "ghost"),
        Err("No panel \"ghost\" is proposed in this set.".to_owned())
    );
    assert_eq!(
        drop(&talk(), "cast"),
        Err("The panel \"cast\" is being built: it can't be dropped now.".to_owned())
    );
    assert_eq!(
        drop(&talk(), " places "),
        Ok("Dropped the panel \"places\" from the set: 2 left.".to_owned())
    );
    let proposals = &service.panels.proposals;
    assert!(proposals.get(&id("places")).is_none());
    // The last panel stays.
    proposals.remove(&id("cast"));
    assert_eq!(drop(&talk(), "shots"), Err(LAST_PANEL.to_string()));
    // A proposal of one panel has none to drop.
    let single = ConversationId("conv_one".to_owned());
    proposals.put(PanelProposal {
        conversation: single.clone(),
        set: false,
        ..member("one", false)
    });
    assert_eq!(drop(&single, "one"), Err(NOT_A_SET.to_string()));
}

#[test]
fn what_a_set_keeps_with_its_first_panel_moves_to_the_next() {
    let unit = unit(&[member("shots", false), member("cast", false)]);
    let service = &unit.service;
    let proposals = &service.panels.proposals;
    proposals.keep_passed(&id("shots"), "What they want it for: a storyboard");
    let said = TranscriptRecord::opened(ConversationKind::PanelProposal);
    service.keep_proposal_record(&talk(), &said);
    assert_eq!(proposals.records(&id("shots")).len(), 1);
    // The second panel going leaves both where they are.
    proposals.remove(&id("cast"));
    assert_eq!(proposals.records(&id("shots")).len(), 1);
    proposals.put(member("cast", false));
    // The first going hands them on.
    proposals.remove(&id("shots"));
    assert_eq!(proposals.records(&id("cast")).len(), 1);
    assert_eq!(
        proposals.passed(&id("cast")).as_deref(),
        Some("What they want it for: a storyboard")
    );
    // And what is said next is kept there.
    service.keep_proposal_record(&talk(), &said);
    assert_eq!(proposals.records(&id("cast")).len(), 2);
}

#[test]
fn a_set_is_set_aside_opened_and_thrown_away_together_or_panel_by_panel() {
    let unit = unit(&[member("shots", false), member("cast", false)]);
    let service = &unit.service;
    let parked = ProposalState::Parked;
    let open = ProposalState::Open;
    let named = |a: &ProposalState, b: &ProposalState| {
        vec![
            ("shots".to_owned(), a.clone()),
            ("cast".to_owned(), b.clone()),
        ]
    };
    // Not now sets the whole set aside.
    service.proposal_command(ProposalCommand::Park(id("cast")));
    assert_eq!(states(&unit), named(&parked, &parked));
    // Opening one panel opens them all, with the talk kept by the first.
    let said = TranscriptRecord::opened(ConversationKind::PanelProposal);
    let line = serde_json::to_string(&said).unwrap();
    let chat = service.panels.proposals.transcript(&id("shots"));
    polywright_core::files::append_line(&chat, &line).unwrap();
    service.proposal_command(ProposalCommand::Open(id("cast")));
    assert_eq!(states(&unit), named(&open, &open));
    let records = {
        let state = service.state();
        state.conversations.get(&talk()).unwrap().records.len()
    };
    assert_eq!(records, 1);
    // Thrown away, a panel goes alone; the last takes the set with it.
    service.proposal_command(ProposalCommand::Discard(id("shots")));
    assert_eq!(states(&unit), [("cast".to_owned(), open.clone())]);
    service.proposal_command(ProposalCommand::Discard(id("cast")));
    assert!(states(&unit).is_empty());
}

#[test]
fn the_proposer_is_told_every_panel_of_a_set_as_it_stands() {
    let lead = PanelProposal {
        brief: None,
        ..member("lead", false)
    };
    let bare = set_text(&[(lead.clone(), None)], None);
    assert_eq!(
        bare,
        format!("{ASKED}\nA storyboard tool\n\n{SET}\n\n{NO_BRIEF}")
    );
    let drafted = (member("shots", true), Some("panel_id: shots".to_owned()));
    // A draft recorded with no text kept reads as none.
    let lost = (member("cast", true), None);
    let whole = set_text(
        &[drafted, lost, (lead, None)],
        Some("What they want it for: s"),
    );
    assert!(
        whole.starts_with(&format!(
            "{ASKED}\nA storyboard tool\n\n{PASSED}\nWhat they want it for: s\n\n{SET}\n\nPanel \
             shots:\n{{"
        )),
        "{whole}"
    );
    assert!(
        whole.contains(
            "Its draft as it stands (draft 1, which passed the check):\npanel_id: shots\n\nPanel \
             cast:\n{"
        ),
        "{whole}"
    );
    assert!(whole.ends_with(NO_DRAFT), "{whole}");
    assert!(!whole.contains(NO_BRIEF));
    assert_eq!(
        set_text(&[], None),
        format!("{ASKED}\n\n\n{SET}\n\n{NO_BRIEF}")
    );
}

/// A rig of the story's project with the designer as it ships, keeping
/// the set `members`.
fn building(members: &[PanelProposal]) -> Rig {
    let rig = shipped(story(Vec::new())).with_lander();
    keep(&rig, members);
    rig
}

/// Press Build them on the set's panel `panel` in `h`.
fn build(h: &Harness, panel: &str) {
    h.send(Command::Proposal(ProposalCommand::Build(id(panel))));
}

/// How the set's panels stand in `h`, once `ready` takes them.
fn standing(
    h: &mut Harness,
    ready: &dyn Fn(&[ProposalState]) -> bool,
) -> Vec<(String, ProposalState)> {
    let states = |all: &[PanelProposal]| -> Vec<ProposalState> {
        all.iter().map(|member| member.state.clone()).collect()
    };
    let all = listed(h, &|all| ready(&states(all)));
    all.into_iter()
        .map(|member| (member.title(), member.state))
        .collect()
}

#[test]
fn build_them_builds_a_set_s_panels_one_after_another() {
    let mut h = building(&[member("shots", true), member("cast", true)]).start();
    h.open();
    // Pressed on any panel, the set is built from its first.
    build(&h, "cast");
    let first = h.task_started();
    let queued = standing(&mut h, &|states| {
        matches!(states, [ProposalState::Building { .. }, _])
    });
    assert_eq!(
        queued,
        [
            (
                "shots".to_owned(),
                ProposalState::Building {
                    task: first.clone()
                }
            ),
            ("cast".to_owned(), ProposalState::Queued),
        ]
    );
    let request = h.rig.backend.started_task(&first);
    assert_eq!(request.title, "Build the shots panel");
    // A second press while they build is refused.
    build(&h, "shots");
    assert_eq!(h.refused(&Subject::Settings), SET_BUILDING);
    // Built, the first is done and the next takes its turn.
    finish(&h, &first, TaskStatus::Succeeded, &designed(&[], &[]));
    let second = h.task_started();
    let next = standing(&mut h, &|states| {
        matches!(states, [ProposalState::Building { .. }])
    });
    assert_eq!(
        next,
        [(
            "cast".to_owned(),
            ProposalState::Building {
                task: second.clone()
            }
        )]
    );
    assert_eq!(
        h.rig.backend.started_task(&second).title,
        "Build the cast panel"
    );
    finish(&h, &second, TaskStatus::Succeeded, &designed(&[], &[]));
    listed(&mut h, &|all| all.is_empty());
    h.stop();
}

#[test]
fn a_set_s_build_that_stops_leaves_the_rest_open_again() {
    let mut h = building(&[member("shots", true), member("cast", true)]).start();
    h.open();
    build(&h, "shots");
    let first = h.task_started();
    standing(&mut h, &|states| {
        matches!(
            states,
            [ProposalState::Building { .. }, ProposalState::Queued]
        )
    });
    h.rig.backend.started_task(&first);
    h.send(Command::StopTask(first.clone()));
    finish(&h, &first, TaskStatus::Cancelled, "");
    let open = standing(&mut h, &|states| {
        matches!(states, [ProposalState::Open, ProposalState::Open])
    });
    assert_eq!(open.len(), 2);
    h.stop();
}

#[test]
fn a_set_with_a_panel_not_drafted_or_nothing_to_build_it_is_not_built() {
    // One panel has no draft yet: nothing waits its turn.
    let mut h = building(&[member("shots", true), member("cast", false)]).start();
    h.open();
    build(&h, "shots");
    assert_eq!(
        h.refused(&Subject::Settings),
        "\"cast\" has no draft that passed the check yet: ask the proposer for it, or have it \
         dropped from the set, then build."
    );
    let open = standing(&mut h, &|states| states.len() == 2);
    assert!(open.iter().all(|(_, state)| *state == ProposalState::Open));
    h.stop();
    // With no panel designer, the first can't start: every panel is open
    // again.
    let mut rig = building(&[member("shots", true), member("cast", true)]);
    rig.catalog
        .specialists
        .retain(|specialist| specialist.id != PANEL_DESIGNER);
    let mut h = rig.start();
    h.open();
    build(&h, "shots");
    assert_eq!(h.refused(&Subject::Settings), NO_DESIGNER);
    let open = standing(&mut h, &|states| {
        matches!(states, [ProposalState::Open, ProposalState::Open])
    });
    assert_eq!(open.len(), 2);
    h.stop();
}

#[test]
fn a_set_s_need_that_fails_stops_the_set_and_one_that_is_made_goes_on() {
    let coder = NeedFirst::Task {
        specialist: "coder".to_owned(),
        title: "Read the shots".to_owned(),
        what: "Load them.".to_owned(),
        reads: Vec::new(),
    };
    let needing = PanelProposal {
        brief: Some(brief_of("shots", vec![coder])),
        ..member("shots", true)
    };
    let mut h = building(&[needing, member("cast", true)]).start();
    h.open();
    build(&h, "shots");
    // The first panel's need is the coder's task; it fails.
    let need = h.task_started();
    assert_eq!(h.rig.backend.started_task(&need).specialist, "coder");
    standing(&mut h, &|states| {
        matches!(
            states,
            [ProposalState::Building { .. }, ProposalState::Queued]
        )
    });
    finish(
        &h,
        &need,
        TaskStatus::Failed {
            message: "no".to_owned(),
        },
        "",
    );
    standing(&mut h, &|states| {
        matches!(states, [ProposalState::Open, ProposalState::Open])
    });
    // Built again, the need is made, and the panel's own build follows.
    build(&h, "cast");
    let need = h.task_started();
    standing(&mut h, &|states| {
        matches!(
            states,
            [ProposalState::Building { .. }, ProposalState::Queued]
        )
    });
    finish(&h, &need, TaskStatus::Succeeded, "Done.");
    let panel = h.task_started();
    assert_eq!(
        h.rig.backend.started_task(&panel).specialist,
        PANEL_DESIGNER
    );
    let made = listed(
        &mut h,
        &|all| matches!(&all[0].state, ProposalState::Building { task } if *task == panel),
    );
    assert_eq!(made[0].made, 1);
    assert_eq!(made[1].state, ProposalState::Queued);
    h.stop();
}

#[test]
fn a_build_s_end_for_a_proposal_that_is_gone_touches_nothing() {
    let unit = unit(&[member("shots", true)]);
    let service = &unit.service;
    let work = tempfile::tempdir().unwrap();
    let mut ended = crate::panels::tests::designer_task(work.path(), "shots");
    ended.constraints = vec![format!("{}pp_gone.", super::build::BUILDS)];
    let failed = TaskStatus::Failed {
        message: "no".to_owned(),
    };
    for status in [TaskStatus::Succeeded, failed] {
        service.build_ended(&ended, &status, &Default::default());
        assert_eq!(states(&unit), [("shots".to_owned(), ProposalState::Open)]);
    }
}

#[test]
fn the_proposer_s_drop_panel_is_answered_like_its_other_tools() {
    use crate::tests::support::{call, calls, reply};
    let rig = story(vec![
        calls(vec![call(
            "drop",
            polywright_backend::tools::DROP_PANEL,
            serde_json::json!({"panel_id": "shots"}),
        )]),
        reply("There is one panel."),
    ]);
    let mut h = rig.start();
    h.open();
    h.send(Command::Proposal(ProposalCommand::Start {
        words: "A panel for the shots".to_owned(),
        reworks: None,
    }));
    let requests = h.requests(2);
    let told = requests[1].history.iter().find_map(|item| match item {
        polywright_backend::TurnItem::ToolResult {
            output, is_error, ..
        } => Some((output.clone(), *is_error)),
        _ => None,
    });
    assert_eq!(told, Some((NOT_A_SET.to_string(), true)));
    h.stop();
}

#[test]
fn the_proposer_s_turn_is_given_the_whole_set() {
    // Nothing opens a set any more (a structure's panels are arranged by
    // the panel builder); one kept is still told whole.
    let unit = unit(&[member("shots", true), member("cast", false)]);
    let service = &unit.service;
    let mut request = crate::context::request(
        service,
        service.agent(ConversationKind::PanelProposal),
        &[],
        polywright_backend::CancelToken::new(),
    );
    service.proposing(&talk(), &mut request);
    let told = crate::tests::support::block(&request, super::request::PROPOSAL).to_string();
    assert!(
        told.starts_with(&format!("{ASKED}\nA storyboard tool\n\n{SET}")),
        "{told}"
    );
    assert!(
        told.contains("Panel shots:") && told.contains("Panel cast:"),
        "{told}"
    );
    assert!(told.contains("panel_id: shots"), "{told}");
}
