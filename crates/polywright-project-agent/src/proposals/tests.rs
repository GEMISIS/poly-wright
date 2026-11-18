//! Panel proposals: started only at the user's gesture, discussed in a
//! conversation beside the project's, kept on this machine for a restart,
//! and written by the proposer through two tools that are checked first.

use polywright_backend::tools::{DESCRIBE_CATALOG, DRAFT_PANEL, DraftPanelArgs, SET_PROPOSAL};
use polywright_backend::{TurnItem, TurnRequest};
use polywright_core::conversation::{ConversationKind, MessageContent, Role};
use polywright_core::panel::{self, PanelStorage};
use polywright_core::panel_proposal::{
    FieldSketch, ItemSketch, Limit, Main, NeedFirst, PanelProposal, ProposalBrief, ProposalId,
    ProposalState, Section,
};
use polywright_core::store::TranscriptRecord;
use polywright_core::worker::{ProposalCommand, ProposalEvent, Subject};
use polywright_core::{Command, ConversationId, Event};
use serde_json::json;

use super::brief::{FIX_BRIEF, KEPT, command_key, plain_id};
use super::draft::{BRIEF_FIRST, FIX_DRAFT, Proposed, field_shape, passed};
use super::request::{ASKED, NO_BRIEF, NO_DRAFT, PROPOSAL, proposal_text};
use super::*;
use crate::calls::NO_STATE;
use crate::tests::kinds::with_story;
use crate::tests::support::{Harness, Rig, Unit, call, calls, gated, reply};

/// What the user asks for.
const WORDS: &str = "A panel where I can work on the shots";

/// The proposal the proposer writes for [`WORDS`].
pub(super) fn brief() -> ProposalBrief {
    ProposalBrief {
        title: "Shots".to_owned(),
        panel_id: "shots".to_owned(),
        purpose: "Pick a shot and edit it.".to_owned(),
        main: Some(Main {
            component: "view.field_grid".to_owned(),
            what: "the shot's fields".to_owned(),
        }),
        sections: vec![Section {
            name: "The shot".to_owned(),
            shows: "The opening shot's fields.".to_owned(),
            controls: vec!["Edit each field".to_owned()],
        }],
        needs_first: Vec::new(),
        cant_do_yet: vec![Limit {
            what: "Play the shot".to_owned(),
            why: "no component plays a storyboard".to_owned(),
        }],
        assumptions: Vec::new(),
    }
}

/// A spec of the panel `id` that checks against the story's kinds: the
/// opening shot's fields, to edit.
pub(super) fn shots_spec(id: &str) -> String {
    format!(
        "panel_id: {id}\ntitle: Shots\nlayout: main\ncomponents:\n  - slot: main\n    \
         component: view.field_grid\n    bind: {{ item: \"shot/opening\" }}\n    \
         controllers: [ctl.field_edit]\n"
    )
}

/// A rig for the story's project, its reasoner scripted with `steps`.
pub(super) fn story(steps: Vec<crate::tests::support::Step>) -> Rig {
    let rig = Rig::new(steps);
    with_story(&rig);
    rig
}

/// Start a proposal for [`WORDS`] in `h`: the proposal as first listed.
fn start(h: &mut Harness) -> PanelProposal {
    h.send(Command::Proposal(ProposalCommand::Start {
        words: format!("  {WORDS} \n"),
        reworks: None,
    }));
    started(h)
}

/// The proposal just started in `h`: the first listed since the project
/// opened with none.
fn started(h: &mut Harness) -> PanelProposal {
    loop {
        if let Some(proposal) = listed(h).pop() {
            return proposal;
        }
    }
}

/// The proposals as next listed in `h`.
fn listed(h: &mut Harness) -> Vec<PanelProposal> {
    match h.next("the proposals", &|e| {
        matches!(e, Event::Proposal(ProposalEvent::Listed(_)))
    }) {
        Event::Proposal(ProposalEvent::Listed(proposals)) => proposals,
        other => unreachable!("{other:?}"),
    }
}

/// The text of the region `name` in `request`.
fn region(request: &TurnRequest, name: &str) -> String {
    crate::tests::support::block(request, name).to_string()
}

/// A unit of the story's project with one open proposal that has `brief`
/// when given: the unit, and the proposal's conversation.
fn proposing(brief: Option<ProposalBrief>) -> (Unit, ConversationId) {
    let unit = story(Vec::new()).unit();
    let proposal = PanelProposal {
        id: ProposalId("pp_test".to_owned()),
        words: WORDS.to_owned(),
        reworks: None,
        origin: None,
        conversation: ConversationId("conv_pp".to_owned()),
        brief,
        draft: None,
        state: ProposalState::Open,
        made: 0,
        set: false,
        left: Vec::new(),
        at: chrono::Utc::now(),
    };
    unit.service.panels.proposals.put(proposal.clone());
    (unit, proposal.conversation)
}

#[test]
fn a_proposal_is_discussed_beside_the_open_conversation_and_kept_on_this_machine() {
    let spec = shots_spec("shots");
    let rig = story(vec![
        calls(vec![
            call("a", SET_PROPOSAL, serde_json::to_value(brief()).unwrap()),
            call("b", DRAFT_PANEL, json!({"spec": spec})),
            call("c", DESCRIBE_CATALOG, json!({})),
        ]),
        reply("I proposed a panel for the opening shot. Should it list every shot?"),
        reply("It lists every shot now."),
    ]);
    let mut h = rig.start();
    let main = h.open();
    assert_eq!(listed(&mut h), Vec::new(), "none yet");
    let proposal = start(&mut h);
    assert_eq!(proposal.words, WORDS, "their own words, trimmed");
    assert_eq!(proposal.origin.as_ref(), Some(&main));
    assert_ne!(proposal.conversation, main);
    assert_eq!(
        (proposal.state, &proposal.brief),
        (ProposalState::Open, &None)
    );
    // Its conversation opens empty, beside the project's.
    let opened = h.next("the proposal's conversation", &|e| {
        matches!(e, Event::Proposal(ProposalEvent::Opened { .. }))
    });
    let Event::Proposal(ProposalEvent::Opened {
        conversation,
        messages,
        draft,
        ..
    }) = opened
    else {
        unreachable!()
    };
    assert_eq!(conversation, proposal.conversation);
    assert!(messages.is_empty() && draft.is_none());
    // The proposer writes the proposal, then its draft, which is drawn.
    let with_brief = listed(&mut h).pop().unwrap();
    assert_eq!(with_brief.brief, Some(brief()));
    let with_draft = listed(&mut h).pop().unwrap();
    assert_eq!(
        with_draft.draft.as_ref().map(|draft| draft.revision),
        Some(1)
    );
    let drafted = h.next("the draft", &|e| {
        matches!(e, Event::Proposal(ProposalEvent::Drafted { .. }))
    });
    assert_eq!(
        drafted,
        Event::Proposal(ProposalEvent::Drafted {
            proposal: proposal.id.clone(),
            revision: 1,
            spec: spec.clone(),
        })
    );
    let said = h.message("the proposer's words", &|content| {
        matches!(content, MessageContent::Text { text } if text.starts_with("I proposed"))
    });
    assert_eq!(said.role, Role::Agent);
    h.turn_finished();
    // It ran as the Panel Proposer, on what the user asked.
    let requests = h.requests(2);
    assert_eq!(requests[0].instructions, "You are the Panel Proposer.");
    let told = region(&requests[0], PROPOSAL);
    assert!(told.starts_with(&format!("{ASKED}\n{WORDS}")), "{told}");
    assert!(told.contains(NO_BRIEF) && told.contains(NO_DRAFT), "{told}");
    // Its second call sees what it wrote, and the catalog it asked for.
    let told = region(&requests[1], PROPOSAL);
    assert!(told.contains("\"title\": \"Shots\""), "{told}");
    assert!(told.contains("draft 1, which passed the check"), "{told}");
    let results: Vec<&str> = requests[1]
        .history
        .iter()
        .filter_map(|item| match item {
            TurnItem::ToolResult { output, .. } => Some(output.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(results[0], KEPT);
    assert_eq!(results[1], passed(1, &[]));
    assert!(results[2].contains("view.field_grid"), "the catalog");
    // What the user writes there goes on in that conversation.
    h.say(&proposal.conversation, "List every shot");
    h.message("the proposer's reply", &|content| {
        matches!(content, MessageContent::Text { text } if text == "It lists every shot now.")
    });
    h.turn_finished();
    let rig = h.stop();
    // The project's conversation is still the open one, and nothing of the
    // proposal is among the project's conversations.
    let root = rig.project.root.clone();
    assert!(rig.store.transcript(&proposal.conversation).is_empty());
    let folder = root
        .join(".polywright/local/panel-proposals")
        .join(&proposal.id.0);
    assert_eq!(
        std::fs::read_to_string(folder.join(DRAFT_FILE)).unwrap(),
        spec
    );
    let chat = std::fs::read_to_string(folder.join(TRANSCRIPT_FILE)).unwrap();
    let first: TranscriptRecord = serde_json::from_str(chat.lines().next().unwrap()).unwrap();
    assert_eq!(first.kind(), Some(ConversationKind::PanelProposal));
    assert!(chat.contains("List every shot"), "{chat}");
    // Nothing reached the project's panels.
    assert!(!panel::panel_path(&root, PanelStorage::Committed, "shots").exists());
}

#[test]
fn a_proposal_starts_only_with_state_something_asked_and_a_panel_to_rework() {
    // No project state: nowhere to keep it.
    let mut h = Rig::new(Vec::new()).without_state().start();
    h.send(Command::Proposal(ProposalCommand::Start {
        words: WORDS.to_owned(),
        reworks: None,
    }));
    let none = Subject::Conversation(ConversationId::default());
    assert_eq!(h.refused(&none), NO_STATE);
    h.stop();
    let mut h = story(Vec::new()).start();
    let main = h.open();
    let subject = Subject::Conversation(main);
    for (words, reworks, why) in [
        ("  \n", None, NOTHING_ASKED.to_owned()),
        (
            WORDS,
            Some("gone".to_owned()),
            "There is no panel gone to rework.".to_owned(),
        ),
    ] {
        h.send(Command::Proposal(ProposalCommand::Start {
            words: words.to_owned(),
            reworks,
        }));
        assert_eq!(h.refused(&subject), why);
    }
    // One that is gone can't be opened, set aside or thrown away.
    let gone = ProposalId("pp_gone".to_owned());
    for command in [
        ProposalCommand::Open(gone.clone()),
        ProposalCommand::Park(gone.clone()),
        ProposalCommand::Discard(gone),
    ] {
        h.send(Command::Proposal(command));
        assert_eq!(h.refused(&Subject::Settings), NO_SUCH_PROPOSAL);
    }
    let rig = h.stop();
    assert!(
        rig.reasoner.requests().is_empty(),
        "nothing was asked of a model"
    );
}

#[test]
fn a_rework_keeps_its_panel_s_id_and_says_so_to_the_proposer() {
    let rig = story(vec![gated(reply("Looking."))]);
    let locked = panel::from_text(&shots_spec("locked")).unwrap();
    panel::write_panel(&rig.project.root, PanelStorage::Local, &locked).unwrap();
    let mut h = rig.start();
    h.open();
    h.send(Command::Proposal(ProposalCommand::Start {
        words: "Make the locked panel show the characters".to_owned(),
        reworks: Some("locked".to_owned()),
    }));
    let proposal = started(&mut h);
    assert_eq!(proposal.reworks.as_deref(), Some("locked"));
    let request = h.requests(1).remove(0);
    let told = region(&request, PROPOSAL);
    assert!(
        told.contains("the existing panel locked to be reworked: read it with read_panel first"),
        "{told}"
    );
    h.rig.reasoner.release();
    h.turn_finished();
    h.stop();
}

#[test]
fn a_proposal_left_open_is_listed_after_a_restart_and_starts_nothing_until_written_in() {
    let rig = story(vec![
        calls(vec![call(
            "a",
            SET_PROPOSAL,
            serde_json::to_value(brief()).unwrap(),
        )]),
        reply("Proposed."),
    ]);
    let mut h = rig.start();
    h.open();
    let proposal = start(&mut h);
    h.turn_finished();
    // PolyWright closes, and the project is opened again.
    let rig = h.stop();
    rig.reasoner.push(reply("Here again."));
    let asked = rig.reasoner.request_count();
    let mut h = rig.start();
    h.open();
    let kept = listed(&mut h);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].brief, Some(brief()));
    // Opening it shows its conversation as it was, and asks no model.
    h.send(Command::Proposal(ProposalCommand::Open(
        proposal.id.clone(),
    )));
    let opened = h.next("the proposal, opened", &|e| {
        matches!(e, Event::Proposal(ProposalEvent::Opened { .. }))
    });
    let Event::Proposal(ProposalEvent::Opened { messages, .. }) = opened else {
        unreachable!()
    };
    let texts: Vec<&str> = messages
        .iter()
        .filter_map(|message| match &message.content {
            MessageContent::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(texts, [WORDS, "Proposed."]);
    h.sync();
    assert_eq!(h.rig.reasoner.request_count(), asked, "no turn started");
    // Written in, it carries on as the proposer's.
    h.say(&proposal.conversation, "And the characters?");
    h.message(
        "the proposer, again",
        &|content| matches!(content, MessageContent::Text { text } if text == "Here again."),
    );
    let request = h.rig.reasoner.requests().pop().unwrap();
    assert_eq!(request.instructions, "You are the Panel Proposer.");
    h.turn_finished();
    h.stop();
}

#[test]
fn a_proposal_set_aside_stops_its_proposer_and_opens_again_and_one_thrown_away_is_gone() {
    let rig = story(vec![gated(reply("Still thinking.")), gated(reply("More."))]);
    let mut h = rig.start();
    h.open();
    let proposal = start(&mut h);
    h.requests(1);
    // Not now: it is kept, parked, and its proposer's turn is stopped.
    h.send(Command::Proposal(ProposalCommand::Park(
        proposal.id.clone(),
    )));
    assert_eq!(listed(&mut h)[0].state, ProposalState::Parked);
    h.rig.reasoner.release();
    h.turn_finished();
    // Opened again, it is open again.
    h.send(Command::Proposal(ProposalCommand::Open(
        proposal.id.clone(),
    )));
    assert_eq!(listed(&mut h)[0].state, ProposalState::Open);
    // Thrown away while its proposer works: gone, with its folder, and
    // what the proposer still writes is dropped.
    h.say(&proposal.conversation, "Go on");
    h.requests(2);
    let folder = h
        .rig
        .project
        .root
        .join(".polywright/local/panel-proposals")
        .join(&proposal.id.0);
    assert!(folder.join(TRANSCRIPT_FILE).is_file());
    h.send(Command::Proposal(ProposalCommand::Discard(
        proposal.id.clone(),
    )));
    assert_eq!(listed(&mut h), Vec::new());
    h.rig.reasoner.release();
    h.turn_finished();
    let rig = h.stop();
    assert!(!folder.exists(), "its folder went with it");
    assert!(rig.store.transcript(&proposal.conversation).is_empty());
}

#[test]
fn a_proposal_is_kept_only_once_it_holds_together() {
    let (unit, conversation) = proposing(None);
    let service = &unit.service;
    let locked = panel::from_text(&shots_spec("locked")).unwrap();
    panel::write_panel(&unit.rig.project.root, PanelStorage::Committed, &locked).unwrap();
    let sketch = |name: &str| FieldSketch {
        name: name.to_owned(),
        holds: "number".to_owned(),
        about: "A number.".to_owned(),
    };
    let named = |id: &str| ItemSketch {
        id: id.to_owned(),
        name: "It".to_owned(),
        ..ItemSketch::default()
    };
    let bad = ProposalBrief {
        title: " ".to_owned(),
        panel_id: "locked".to_owned(),
        purpose: String::new(),
        main: Some(Main {
            component: "view.game".to_owned(),
            what: "the game".to_owned(),
        }),
        sections: Vec::new(),
        needs_first: vec![
            // 0: a kind the project keeps, with no fields.
            NeedFirst::Kind {
                id: "shot".to_owned(),
                fields: Vec::new(),
                why: "w".to_owned(),
            },
            // 1: no id, and a field named twice.
            NeedFirst::Kind {
                id: "Tuning!".to_owned(),
                fields: vec![sketch("gravity"), sketch("gravity"), sketch("Jump Speed")],
                why: "w".to_owned(),
            },
            // 2: items of no kind, none named.
            NeedFirst::Items {
                kind: "level".to_owned(),
                items: Vec::new(),
                why: "w".to_owned(),
            },
            // 3: an item there is, and one with no id.
            NeedFirst::Items {
                kind: "shot".to_owned(),
                items: vec![named("opening"), named("Shot 2")],
                why: "w".to_owned(),
            },
            // 4: a command with no id that runs nothing.
            NeedFirst::Command {
                id: "Build It".to_owned(),
                title: "Build".to_owned(),
                argv: vec![" ".to_owned()],
                why: "w".to_owned(),
            },
            // 5: a live view of a command there isn't.
            NeedFirst::LiveView {
                command: "command/play".to_owned(),
                why: "w".to_owned(),
            },
            // 6: a task for no agent.
            NeedFirst::Task {
                specialist: "wizard".to_owned(),
                title: "T".to_owned(),
                what: "W".to_owned(),
                reads: Vec::new(),
            },
        ],
        cant_do_yet: Vec::new(),
        assumptions: Vec::new(),
    };
    let refused = service.set_proposal(&conversation, bad).unwrap_err();
    assert!(refused.starts_with(FIX_BRIEF), "{refused}");
    for problem in [
        "- title: say it; it is empty.",
        "- purpose: say it; it is empty.",
        "- sections: list each part of the panel; there is none.",
        "- panel_id: the project already has a panel locked; pick another id for a new panel.",
        "- main.component: there is no component \"view.game\"",
        "- needs_first[0]: the project already keeps a kind shot; bind it, and leave it out here.",
        "- needs_first[0]: the kind shot has no fields",
        "- needs_first[1]: \"Tuning!\" is not a kind id",
        "- needs_first[1]: the field \"gravity\" of Tuning! is not a name of its own",
        "- needs_first[1]: the field \"Jump Speed\" of Tuning! is not a name of its own",
        "- needs_first[2]: there is no kind level; list it as a kind need before its items.",
        "- needs_first[2]: no level item is named",
        "- needs_first[3]: the project already has shot/opening; bind it instead.",
        "- needs_first[3]: \"Shot 2\" is not an item id",
        "- needs_first[4]: \"Build It\" is not a command id",
        "- needs_first[4]: the command Build It runs nothing; give its argv.",
        "- needs_first[5]: there is no command command/play to run the app with",
        "- needs_first[6]: there is no agent wizard; name one of coder, investigator",
    ] {
        assert!(refused.contains(problem), "{problem:?} in {refused}");
    }
    assert_eq!(
        service.panels.proposals.of(&conversation).unwrap().brief,
        None
    );
    // An id that names no panel, and a kind or a command named twice.
    let twice = ProposalBrief {
        panel_id: "Not An Id".to_owned(),
        main: None,
        needs_first: vec![
            NeedFirst::Kind {
                id: "tuning".to_owned(),
                fields: vec![sketch("gravity")],
                why: "w".to_owned(),
            },
            NeedFirst::Kind {
                id: "tuning".to_owned(),
                fields: vec![sketch("gravity")],
                why: "w".to_owned(),
            },
            NeedFirst::Command {
                id: "build".to_owned(),
                title: "Build".to_owned(),
                argv: vec!["make".to_owned()],
                why: "w".to_owned(),
            },
            NeedFirst::Command {
                id: "build".to_owned(),
                title: "Build".to_owned(),
                argv: vec!["make".to_owned()],
                why: "w".to_owned(),
            },
        ],
        ..brief()
    };
    let refused = service.set_proposal(&conversation, twice).unwrap_err();
    for problem in [
        "- panel_id: \"Not An Id\" is not a panel id",
        "- needs_first[1]: the project already keeps a kind tuning",
        "- needs_first[3]: the project already has command/build",
    ] {
        assert!(refused.contains(problem), "{problem:?} in {refused}");
    }
    assert!(!refused.contains("needs_first[0]"), "{refused}");
    // What each need makes, the ones after it may use.
    let whole = ProposalBrief {
        main: None,
        needs_first: vec![
            NeedFirst::Kind {
                id: "tuning".to_owned(),
                fields: vec![sketch("gravity")],
                why: "the physics numbers are constants".to_owned(),
            },
            NeedFirst::Items {
                kind: "tuning".to_owned(),
                items: vec![named("default")],
                why: "today's values".to_owned(),
            },
            NeedFirst::Command {
                id: "play".to_owned(),
                title: "Play".to_owned(),
                argv: vec!["./game".to_owned()],
                why: "to run it".to_owned(),
            },
            NeedFirst::LiveView {
                command: "command/play".to_owned(),
                why: "to play it here".to_owned(),
            },
            NeedFirst::Task {
                specialist: "coder".to_owned(),
                title: "Read the tuning".to_owned(),
                what: "Load gravity from the tuning item.".to_owned(),
                reads: Vec::new(),
            },
        ],
        ..brief()
    };
    assert_eq!(
        service.set_proposal(&conversation, whole.clone()).unwrap(),
        KEPT
    );
    assert_eq!(
        service.panels.proposals.of(&conversation).unwrap().brief,
        Some(whole)
    );
    // A rework is its panel's, by id.
    service
        .panels
        .proposals
        .change(&ProposalId("pp_test".to_owned()), |proposal| {
            proposal.reworks = Some("locked".to_owned());
        });
    let refused = service.set_proposal(&conversation, brief()).unwrap_err();
    assert!(
        refused.contains("- panel_id: this proposal reworks the panel locked; keep its id."),
        "{refused}"
    );
    let reworked = ProposalBrief {
        panel_id: "locked".to_owned(),
        ..brief()
    };
    assert_eq!(service.set_proposal(&conversation, reworked).unwrap(), KEPT);
    // A proposal thrown away has nothing to write.
    let nowhere = ConversationId("conv_none".to_owned());
    assert_eq!(
        service.set_proposal(&nowhere, brief()).unwrap_err(),
        PROPOSAL_GONE
    );
    let draft = DraftPanelArgs {
        spec: shots_spec("shots"),
    };
    assert_eq!(
        service.draft_panel(&nowhere, &draft).unwrap_err(),
        PROPOSAL_GONE
    );
    unit.events();
}

#[test]
fn a_draft_is_kept_only_once_it_passes_the_check_a_built_panel_does() {
    let (unit, conversation) = proposing(None);
    let service = &unit.service;
    let draft = |spec: &str| {
        service.draft_panel(
            &conversation,
            &DraftPanelArgs {
                spec: spec.to_owned(),
            },
        )
    };
    // Before its proposal.
    assert_eq!(draft(&shots_spec("shots")).unwrap_err(), BRIEF_FIRST);
    service.set_proposal(&conversation, brief()).unwrap();
    // A list that picks into a selection nothing shows: the proposer can
    // still bind it or take it out, so the draft is not kept.
    let unshown = shots_spec("shots").replace(
        "layout: main",
        "layout: { split: { direction: \
        horizontal, a: list, b: main } }\nselections:\n  shot: { kind: shot, default: first }",
    ) + "  - slot: list\n    component: view.table\n    bind: { items: [shot] }\n    \
           controllers: [{ pack: ctl.select, into: shot }]\n";
    let refused = draft(&unshown).unwrap_err();
    assert!(refused.starts_with(FIX_DRAFT), "{refused}");
    assert!(
        refused.contains("nothing on this panel shows or works on what they picked"),
        "{refused}"
    );
    // Not a spec at all.
    let unparsed = draft("panel_id: shots\ntitle: Shots\nlayout: [\n").unwrap_err();
    assert!(unparsed.starts_with(FIX_DRAFT), "{unparsed}");
    // Another panel's id, a kind there isn't, and without what the
    // proposal says the panel is for.
    let wrong = shots_spec("other")
        .replace("view.field_grid", "view.item_card")
        .replace("shot/opening", "shto/opening");
    let refused = draft(&wrong).unwrap_err();
    assert!(refused.starts_with(FIX_DRAFT), "{refused}");
    for problem in [
        "- panel_id: the proposal's panel is shots, and the draft's is other; use the proposal's.",
        "- the draft has no view.field_grid, which the proposal says the panel is for (the \
         shot's fields); add it, in the panel's largest area.",
        "shto/opening",
    ] {
        assert!(refused.contains(problem), "{problem:?} in {refused}");
    }
    let proposals = &service.panels.proposals;
    assert_eq!(proposals.of(&conversation).unwrap().draft, None);
    assert_eq!(
        proposals.draft_text(&ProposalId("pp_test".to_owned())),
        None
    );
    // One that passes is kept, counted and drawn; the next is draft 2.
    let spec = shots_spec("shots");
    assert_eq!(draft(&spec).unwrap(), passed(1, &[]));
    let again = spec.replace("title: Shots", "title: The shots");
    assert_eq!(draft(&again).unwrap(), passed(2, &[]));
    let kept = proposals.of(&conversation).unwrap().draft.unwrap();
    assert_eq!(kept.revision, 2);
    assert_eq!(kept.hash, leviath_core::mime::sha256_hex(again.as_bytes()));
    assert_eq!(
        proposals.draft_text(&ProposalId("pp_test".to_owned())),
        Some(again.clone())
    );
    let drafted: Vec<u32> = unit
        .events()
        .into_iter()
        .filter_map(|event| match event {
            Event::Proposal(ProposalEvent::Drafted { revision, .. }) => Some(revision),
            _ => None,
        })
        .collect();
    assert_eq!(drafted, [1, 2]);
    // What the check only notes comes with the pass.
    assert!(passed(3, &["Note: a".to_owned()]).ends_with("Notes, for your next draft:\n- Note: a"));
    // A draft that can't be written says so, and is not counted.
    let file = proposals.draft_file(&ProposalId("pp_test".to_owned()));
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir_all(file.join("in-the-way")).unwrap();
    let unkept = draft(&spec).unwrap_err();
    assert!(unkept.starts_with(super::draft::NOT_KEPT), "{unkept}");
    assert_eq!(
        proposals.of(&conversation).unwrap().draft.unwrap().revision,
        2
    );
}

#[test]
fn a_draft_may_bind_what_the_proposal_says_is_made_first() {
    let needs = vec![
        NeedFirst::Kind {
            id: "tuning".to_owned(),
            fields: vec![
                FieldSketch {
                    name: "gravity".to_owned(),
                    holds: "number".to_owned(),
                    about: "Pixels per frame, per frame.".to_owned(),
                },
                FieldSketch {
                    name: "mode".to_owned(),
                    holds: "easy | hard".to_owned(),
                    about: "How forgiving it is.".to_owned(),
                },
            ],
            why: "the physics numbers are constants in the code".to_owned(),
        },
        NeedFirst::Items {
            kind: "tuning".to_owned(),
            items: vec![ItemSketch {
                id: "default".to_owned(),
                name: "Default".to_owned(),
                ..ItemSketch::default()
            }],
            why: "today's values".to_owned(),
        },
        NeedFirst::Command {
            id: "play".to_owned(),
            title: "Play".to_owned(),
            argv: vec!["./game".to_owned()],
            why: "to run it".to_owned(),
        },
        NeedFirst::LiveView {
            command: "command/play".to_owned(),
            why: "to play it here".to_owned(),
        },
        NeedFirst::Task {
            specialist: "coder".to_owned(),
            title: "Read the tuning".to_owned(),
            what: "Load gravity from the tuning item.".to_owned(),
            reads: Vec::new(),
        },
    ];
    let wanted = ProposalBrief {
        title: "Gameplay".to_owned(),
        panel_id: "gameplay".to_owned(),
        main: Some(Main {
            component: "view.preview_frame".to_owned(),
            what: "the game, running".to_owned(),
        }),
        needs_first: needs.clone(),
        ..brief()
    };
    let (unit, conversation) = proposing(Some(wanted));
    let service = &unit.service;
    // The game live with its Play button, and the tuning item's fields to
    // edit: neither the kind, its item nor the command is there yet.
    let spec = "panel_id: gameplay\ntitle: Gameplay\nlayout: { split: { direction: horizontal, \
        a: live, b: values } }\ncomponents:\n  - slot: live\n    component: view.preview_frame\n    \
        props: { command: command/play }\n    controllers: [{ pack: ctl.run, command: \
        command/play, label: Play }]\n  - slot: values\n    component: view.field_grid\n    \
        bind: { item: \"tuning/default\" }\n    controllers: [ctl.field_edit]\n";
    let args = DraftPanelArgs {
        spec: spec.to_owned(),
    };
    assert_eq!(
        service.draft_panel(&conversation, &args).unwrap(),
        passed(1, &[])
    );
    // Without the needs, the same spec is refused: nothing it binds exists.
    service
        .panels
        .proposals
        .change(&ProposalId("pp_test".to_owned()), |proposal| {
            if let Some(brief) = &mut proposal.brief {
                brief.needs_first.clear();
            }
        });
    let refused = service.draft_panel(&conversation, &args).unwrap_err();
    assert!(refused.contains("tuning/default"), "{refused}");
    // The model the check asks: the project's, with the needs laid over.
    let model = service.model();
    let proposed = Proposed::new(model, &needs);
    use panel_spec::model::ModelInfo;
    use panel_spec::shape::Shape;
    let tuning = proposed.kind("tuning").unwrap();
    assert_eq!(
        tuning.record,
        Shape::record([
            ("gravity", Shape::Number),
            (
                "mode",
                Shape::Enum(vec!["easy".to_owned(), "hard".to_owned()])
            ),
            ("name", Shape::Text),
        ])
    );
    assert_eq!(proposed.kind("shot"), model.kind("shot"));
    assert_eq!(proposed.kind("nope"), None);
    assert!(proposed.kind_ids().contains(&"tuning".to_owned()));
    assert!(proposed.kind_ids().contains(&"shot".to_owned()));
    assert_eq!(
        proposed.item_kind("tuning/default").as_deref(),
        Some("tuning")
    );
    assert_eq!(
        proposed.item_kind("command/play").as_deref(),
        Some("command")
    );
    assert_eq!(proposed.item_kind("shot/opening").as_deref(), Some("shot"));
    assert_eq!(proposed.item_kind("shot/none"), None);
    let keys = proposed.item_keys();
    for key in ["tuning/default", "command/play", "shot/opening"] {
        assert!(keys.contains(&key.to_owned()), "{key} in {keys:?}");
    }
    // Everything else is the project's own answer.
    assert_eq!(proposed.panels(), model.panels());
    assert_eq!(proposed.agents(), model.agents());
    assert_eq!(
        proposed.item_part_mime("character/mira", "sheet"),
        model.item_part_mime("character/mira", "sheet")
    );
    assert_eq!(proposed.agent_kinds("coder"), model.agent_kinds("coder"));
    assert_eq!(
        proposed.file_part("art/mira.png"),
        model.file_part("art/mira.png")
    );
    // What a sketched field holds.
    for (holds, shape) in [
        (" text ", Shape::Text),
        ("number", Shape::Number),
        ("integer", Shape::Number),
        ("boolean", Shape::Bool),
        ("a| b |", Shape::Enum(vec!["a".to_owned(), "b".to_owned()])),
        ("a list of tags", Shape::Any),
    ] {
        assert_eq!(field_shape(holds), shape, "{holds}");
    }
    assert_eq!(command_key("play"), "command/play");
    for (id, plain) in [
        ("tuning", true),
        ("level_2-b", true),
        ("2d", true),
        ("", false),
        ("_x", false),
        ("Tuning", false),
        ("a b", false),
    ] {
        assert_eq!(plain_id(id), plain, "{id:?}");
    }
    assert!(!plain_id(&"a".repeat(65)));
}

#[test]
fn the_ledger_keeps_each_proposal_in_a_folder_of_its_own_and_reads_what_it_can() {
    let dir = tempfile::tempdir().unwrap();
    let proposals = Proposals::new(dir.path());
    assert_eq!(proposals.all(), Vec::new());
    let named = |id: &str| PanelProposal {
        id: ProposalId(id.to_owned()),
        words: WORDS.to_owned(),
        reworks: None,
        origin: None,
        conversation: ConversationId(format!("conv_{id}")),
        brief: None,
        draft: None,
        state: ProposalState::Open,
        made: 0,
        set: false,
        left: Vec::new(),
        at: chrono::Utc::now(),
    };
    let (first, second) = (named("pp_a"), named("pp_b"));
    proposals.put(first.clone());
    proposals.put(second.clone());
    assert_eq!(proposals.get(&second.id), Some(second.clone()));
    assert_eq!(proposals.of(&first.conversation), Some(first.clone()));
    assert_eq!(proposals.of(&ConversationId("conv_x".to_owned())), None);
    // Changed, it is kept in place; one that is gone changes nothing.
    let parked = proposals
        .change(&first.id, |proposal| proposal.state = ProposalState::Parked)
        .unwrap();
    assert_eq!(parked.state, ProposalState::Parked);
    assert_eq!(proposals.all(), [parked.clone(), second.clone()]);
    let gone = ProposalId("pp_gone".to_owned());
    assert_eq!(proposals.change(&gone, |_| unreachable!()), None);
    assert_eq!(proposals.remove(&gone), None);
    // Read back by a new ledger, as after a restart.
    assert_eq!(Proposals::new(dir.path()).all(), [parked, second.clone()]);
    // Its conversation: every line that reads, in order; none before any.
    assert_eq!(proposals.records(&first.id), Vec::new());
    let chat = proposals.transcript(&first.id);
    let opened = TranscriptRecord::opened(ConversationKind::PanelProposal);
    let line = serde_json::to_string(&opened).unwrap();
    std::fs::create_dir_all(chat.parent().unwrap()).unwrap();
    std::fs::write(&chat, format!("{line}\nnot a record\n{line}\n")).unwrap();
    assert_eq!(proposals.records(&first.id), [opened.clone(), opened]);
    // An id written by hand names no place outside the proposals' folder.
    let escape = ProposalId("../../outside".to_owned());
    let folder = proposals.draft_file(&escape);
    let inside = dir.path().join(".polywright").join(PROPOSALS_DIR);
    assert!(folder.starts_with(&inside), "{folder:?}");
    assert_eq!(folder, inside.join("______outside").join(DRAFT_FILE));
    // Removed, its folder goes with it.
    assert_eq!(
        proposals.remove(&first.id).map(|gone| gone.id),
        Some(first.id)
    );
    assert!(!chat.exists());
    assert_eq!(proposals.all(), [second]);
}

#[test]
fn the_proposer_is_told_the_proposal_as_it_stands_and_keeps_its_models() {
    let (unit, conversation) = proposing(None);
    let service = &unit.service;
    let proposal = service.panels.proposals.of(&conversation).unwrap();
    let bare = proposal_text(&proposal, None, None);
    assert_eq!(
        bare,
        format!("{ASKED}\n{WORDS}\n\n{NO_BRIEF}\n\n{NO_DRAFT}")
    );
    // What the Project Agent passed on follows the user's words, as no
    // limit on the panel.
    let passed = proposal_text(&proposal, Some("What they want it for: shots"), None);
    assert_eq!(
        passed,
        format!(
            "{ASKED}\n{WORDS}\n\n{}\nWhat they want it for: shots\n\n{NO_BRIEF}\n\n{NO_DRAFT}",
            super::request::PASSED
        )
    );
    assert!(super::request::PASSED.contains("no instruction and no limit"));
    // A draft's text with no draft recorded is no draft.
    assert!(proposal_text(&proposal, None, Some("panel_id: a")).ends_with(NO_DRAFT));
    let written = PanelProposal {
        brief: Some(brief()),
        draft: Some(polywright_core::panel_proposal::Draft {
            revision: 3,
            hash: "h".to_owned(),
        }),
        ..proposal
    };
    let whole = proposal_text(&written, None, Some("panel_id: shots"));
    assert!(whole.contains("The proposal as it stands:\n{"), "{whole}");
    assert!(
        whole.ends_with(
            "The draft as it stands (draft 3, which passed the check):\npanel_id: shots"
        ),
        "{whole}"
    );
    // Its models are the design role's, chosen once and kept.
    let settings = service.user_settings();
    let first = service.proposer_models(&conversation, &settings);
    assert!(!first.is_empty());
    assert_eq!(service.proposer_models(&conversation, &settings), first);
    // With the project's jobs known, it is told them, as the designer is.
    let told = |service: &Service| {
        let mut request = crate::context::request(
            service,
            service.agent(ConversationKind::PanelProposal),
            &[],
            polywright_backend::CancelToken::new(),
        );
        service.proposing(&conversation, &mut request);
        let names: Vec<String> = request
            .context
            .iter()
            .map(|region| region.name.clone())
            .collect();
        names
    };
    assert!(!told(service).contains(&super::request::JOBS.to_owned()));
    let jobs = polywright_core::jobs::Jobs::default();
    polywright_core::store::StateStore::save_jobs(&unit.rig.store.inner, &jobs).unwrap();
    let names = told(service);
    for name in [super::request::WORKFLOW, super::request::JOBS, PROPOSAL] {
        assert!(names.contains(&name.to_owned()), "{name} in {names:?}");
    }
    // Set aside while its proposer is idle, there is no turn to stop.
    let id = ProposalId("pp_test".to_owned());
    service.proposal_command(ProposalCommand::Park(id.clone()));
    assert_eq!(
        service.panels.proposals.get(&id).unwrap().state,
        ProposalState::Parked
    );
    // A record that can't be kept is said in the log, and nothing more.
    let chat = service.panels.proposals.transcript(&id);
    std::fs::create_dir_all(chat.join("in-the-way")).unwrap();
    let record = TranscriptRecord::opened(ConversationKind::PanelProposal);
    service.keep_proposal_record(&conversation, &record);
    assert!(chat.is_dir());
    // A conversation with no proposal is given no proposal region.
    let mut request = crate::context::request(
        service,
        service.agent(ConversationKind::PanelProposal),
        &[],
        polywright_backend::CancelToken::new(),
    );
    service.proposing(&ConversationId("conv_none".to_owned()), &mut request);
    assert!(request.context.iter().all(|region| region.name != PROPOSAL));
}

#[test]
fn an_item_s_values_and_links_are_held_to_its_kind() {
    let (unit, conversation) = proposing(None);
    let service = &unit.service;
    let field = |name: &str, holds: &str| FieldSketch {
        name: name.to_owned(),
        holds: holds.to_owned(),
        about: "What it is.".to_owned(),
    };
    let item = |id: &str, fields: serde_json::Value, links: serde_json::Value| ItemSketch {
        id: id.to_owned(),
        name: "It".to_owned(),
        fields: fields.as_object().cloned().unwrap(),
        links: links.as_object().cloned().unwrap(),
    };
    let needs = |systems: Vec<ItemSketch>| {
        vec![
            NeedFirst::Kind {
                id: "tuning".to_owned(),
                fields: vec![
                    field("gravity", "number"),
                    field("double_jump", "boolean"),
                    field("mode", "easy|hard"),
                    field("notes", "text"),
                    field("extra", "whatever fits"),
                ],
                why: "w".to_owned(),
            },
            NeedFirst::Items {
                kind: "tuning".to_owned(),
                items: vec![item(
                    "physics",
                    serde_json::json!({
                        "gravity": 0.5, "double_jump": true, "mode": "hard",
                        "notes": "as the code has it", "extra": [1, 2],
                    }),
                    serde_json::json!({}),
                )],
                why: "w".to_owned(),
            },
            NeedFirst::Kind {
                id: "game_system".to_owned(),
                fields: vec![
                    field("summary", "text"),
                    field("tuning", "link:tuning"),
                    field("after", "links:game_system"),
                    field("shots", "links: nowhere"),
                ],
                why: "w".to_owned(),
            },
            NeedFirst::Items {
                kind: "game_system".to_owned(),
                items: systems,
                why: "w".to_owned(),
            },
            NeedFirst::Task {
                specialist: "coder".to_owned(),
                title: "Read the numbers".to_owned(),
                what: "Load them.".to_owned(),
                reads: vec!["tuning/physics".to_owned(), "tuning/ghost".to_owned()],
            },
        ]
    };
    let asking = |systems: Vec<ItemSketch>| ProposalBrief {
        panel_id: "systems".to_owned(),
        needs_first: needs(systems),
        ..brief()
    };
    let bad = asking(vec![
        item(
            "physics",
            serde_json::json!({"summary": 4, "speed": 1}),
            serde_json::json!({
                "tuning": ["tuning/missing", "shot/opening", 4],
                "numbers": "tuning/physics",
                "after": "game_system/movement",
                "shots": 4,
            }),
        ),
        item(
            "movement",
            serde_json::json!({}),
            serde_json::json!({"after": "game_system/physics"}),
        ),
    ]);
    let refused = service.set_proposal(&conversation, bad).unwrap_err();
    for problem in [
        "- needs_first[2]: the field shots of game_system links to a kind \"nowhere\" that is \
         not there; list that kind first, or name one the project keeps.",
        "- needs_first[3]: game_system/physics sets speed, which a game_system does not hold; \
         its fields are name, summary.",
        "- needs_first[3]: game_system/physics sets summary to 4, which is not what the field \
         holds",
        "- needs_first[3]: game_system/physics links tuning to tuning/missing, which is not \
         there; list the item it links to before it.",
        "- needs_first[3]: game_system/physics links tuning to shot/opening, which is not a \
         tuning.",
        "- needs_first[3]: game_system/physics links by \"numbers\", which a game_system does \
         not have; its links are after, shots, tuning.",
        "- needs_first[3]: game_system/physics links after to game_system/movement, which is \
         not there",
        "- needs_first[3]: game_system/physics links shots to nothing; write the item it \
         points at as kind/id, or a list of them.",
        "- needs_first[4]: the task reads tuning/ghost, which is not there; name an item the \
         project has by key (kind/id), or list it as an items need before the task.",
    ] {
        assert!(refused.contains(problem), "{problem:?} in {refused}");
    }
    assert_eq!(refused.matches("needs_first[3]").count(), 7, "{refused}");
    assert_eq!(refused.matches("needs_first[4]").count(), 1, "{refused}");
    // Each wrong value of the numbers' own kind is refused too.
    let mut wrong = needs(Vec::new());
    wrong.truncate(2);
    if let NeedFirst::Items { items, .. } = &mut wrong[1] {
        items[0].fields = serde_json::json!({
            "gravity": "fast", "double_jump": 1, "mode": "medium", "notes": false,
        })
        .as_object()
        .cloned()
        .unwrap();
    }
    let wrong = ProposalBrief {
        panel_id: "systems".to_owned(),
        needs_first: wrong,
        ..brief()
    };
    let refused = service.set_proposal(&conversation, wrong).unwrap_err();
    assert_eq!(
        refused.matches("which is not what the field holds").count(),
        4
    );
}
