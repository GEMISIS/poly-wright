//! A panel proposal's window: New panel asks what the panel is for and
//! has the panel builder make it; the window shows a proposal that waits, its draft drawn to be
//! looked at, and its own conversation; and it only ever does what the
//! user asks of it.

use eframe::egui;
use eframe::egui::accesskit::Role;
use egui_kittest::kittest::NodeT;
use polywright_core::conversation::Role as Speaker;
use polywright_core::panel_proposal::{
    Draft, Limit, NeedFirst, PanelProposal, ProposalBrief, ProposalState, Section, draft_panel,
};
use polywright_core::worker::{PanelCommand, ProposalCommand, ProposalEvent};
use polywright_core::{Command, Event, TurnId};
use polywright_testkit::tracing_guard;

use super::Rig;
use crate::model::proposals::tests::{of_set, opened, proposal};
use crate::screens::project::drawer::CLOSE as CLOSE_DRAWER;
use crate::screens::project::proposal::{
    ASSUMED, BEING_BUILT, BUILD, BUILD_SET, CANCEL, CANT, CREATE, DISCARD, DRAFTING, HOLDS, LEFT,
    LEFT_ABOUT, NEEDS, NEW_PANEL, NEW_PANEL_ABOUT, NO_DRAFT, NOT_NOW, NOTHING_ADDED,
    NOTHING_ADDED_SET, PROPOSER, PROPOSING, REMOVE_PANEL,
};
use crate::tests::fixtures::text;

/// A draft that reads: a table of every todo, with a New button.
const DRAFT: &str = "panel_id: gameplay\ntitle: Gameplay\nlayout: main\ncomponents:\n  - slot: \
    main\n    component: view.table\n    bind: { items: [todo] }\n    controllers: [{ pack: \
    ctl.create, kind: todo, label: \"New todo\" }]\n";

/// A loaded rig with the drawer closed and nothing sent yet.
fn rig() -> Rig {
    let _ = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.click(CLOSE_DRAWER);
    rig.commands();
    rig
}

/// Draw a few frames: a draft waiting for its slices and a working
/// proposer both turn a spinner, so the window never settles.
fn frames(rig: &mut Rig) {
    for _ in 0..4 {
        rig.harness.step();
    }
}

/// The proposal `pp_a`, being discussed, with `brief` when given.
fn asked(brief: Option<ProposalBrief>) -> PanelProposal {
    PanelProposal {
        words: "A gameplay panel where I can work on the game".to_owned(),
        brief,
        ..proposal("pp_a", ProposalState::Open)
    }
}

/// What the proposer wrote for it.
fn brief() -> ProposalBrief {
    ProposalBrief {
        title: "Gameplay".to_owned(),
        panel_id: "gameplay".to_owned(),
        purpose: "Play, tune and extend the game in one place.".to_owned(),
        main: None,
        sections: vec![Section {
            name: "Ask the coder".to_owned(),
            shows: "The game coder's status.".to_owned(),
            controls: vec!["A request box".to_owned()],
        }],
        needs_first: vec![NeedFirst::LiveView {
            command: "command/run".to_owned(),
            why: "to play it here".to_owned(),
        }],
        cant_do_yet: vec![Limit {
            what: "Step through frames".to_owned(),
            why: "the live view only plays".to_owned(),
        }],
        assumptions: vec!["Fiona is the mage to tune first.".to_owned()],
    }
}

fn listed(rig: &mut Rig, proposals: Vec<PanelProposal>) {
    rig.emit(Event::Proposal(ProposalEvent::Listed(proposals)));
    frames(rig);
}

/// The proposal commands sent since the last look.
fn proposal_commands(rig: &Rig) -> Vec<ProposalCommand> {
    rig.commands()
        .into_iter()
        .filter_map(|command| match command {
            Command::Proposal(command) => Some(command),
            _ => None,
        })
        .collect()
}

#[test]
fn new_panel_asks_what_it_is_for_and_has_it_built_from_those_words() {
    let mut rig = rig();
    rig.click("New panel");
    frames(&mut rig);
    assert!(rig.has_label(NEW_PANEL_ABOUT), "the asking step");
    // Nothing to make until something is said.
    assert!(rig.control(CREATE).accesskit_node().is_disabled());
    assert!(rig.commands().is_empty());
    // Cancelled, nothing was asked of the worker.
    rig.click(CANCEL);
    frames(&mut rig);
    assert!(!rig.has_label(NEW_PANEL_ABOUT));
    assert!(rig.commands().is_empty());
    // Asked again and said, the panel builder is given the user's own
    // words: no proposal is started, and the Project Agent is sent nothing.
    rig.click("New panel");
    frames(&mut rig);
    rig.type_into(
        Role::MultilineTextInput,
        NEW_PANEL,
        "  A place to work on the game ",
    );
    rig.click(CREATE);
    frames(&mut rig);
    assert_eq!(
        rig.commands(),
        [Command::Panel(PanelCommand::Build {
            request: "A place to work on the game".to_owned(),
            panel: None,
        })]
    );
    assert!(!rig.has_label(NEW_PANEL_ABOUT), "the step is over");
    assert_eq!(rig.project_screen().ui_state.proposal.asking, None);
}

#[test]
fn the_window_shows_the_proposal_its_draft_and_its_own_conversation() {
    let mut rig = rig();
    let open = asked(None);
    listed(&mut rig, vec![open.clone()]);
    // What the two said so far, and a record that is neither's words.
    let assumed = polywright_core::conversation::Message {
        content: polywright_core::conversation::MessageContent::Assumption {
            decision: polywright_core::DecisionId("dec_1".to_owned()),
            text: "not shown".to_owned(),
        },
        ..text(Speaker::Agent, "x")
    };
    let so_far = vec![
        text(Speaker::User, "a gameplay panel"),
        text(Speaker::Agent, "What do you tune most?"),
        assumed,
    ];
    rig.emit(opened(&open, so_far, None));
    let turn = TurnId("turn_p".to_owned());
    rig.emit(Event::TurnStarted {
        conversation: open.conversation.clone(),
        turn: turn.clone(),
    });
    frames(&mut rig);
    // Before the proposer wrote anything: its title is the user's words,
    // and both places say what is coming.
    assert!(rig.has_label("A gameplay panel where I can work on the game"));
    assert!(rig.has_label(PROPOSING) && rig.has_label(DRAFTING));
    assert!(rig.has_label(NOTHING_ADDED));
    assert!(rig.has_label("What do you tune most?") && !rig.has_label("not shown"));
    // The proposal, as the proposer writes it.
    let written = PanelProposal {
        draft: Some(Draft {
            revision: 1,
            hash: "h".to_owned(),
        }),
        ..asked(Some(brief()))
    };
    listed(&mut rig, vec![written.clone()]);
    rig.emit(Event::Proposal(ProposalEvent::Drafted {
        proposal: written.id.clone(),
        revision: 1,
        spec: DRAFT.to_owned(),
    }));
    rig.emit(Event::ReplyDelta {
        conversation: open.conversation.clone(),
        turn: turn.clone(),
        text: "I put the game on top.".to_owned(),
    });
    frames(&mut rig);
    for said in [
        "Gameplay",
        "Play, tune and extend the game in one place.",
        "Ask the coder",
        "• A request box",
        "1. A live view of command/run: to play it here",
        "• Step through frames: the live view only plays",
        "• Fiona is the mage to tune first.",
        "I put the game on top.",
    ] {
        assert!(rig.has_label(said), "{said}");
    }
    for heading in [HOLDS, NEEDS, CANT, ASSUMED] {
        assert!(rig.has_label(&heading.to_uppercase()), "{heading}");
    }
    // Nothing was left undone, so nothing says so; once a need's task says
    // it left something, the window lists it.
    assert!(!rig.has_label(&LEFT.to_uppercase()));
    let stopped = PanelProposal {
        left: vec!["Read the tuning: The items are still empty.".to_owned()],
        ..written.clone()
    };
    listed(&mut rig, vec![stopped]);
    assert!(rig.has_label(&LEFT.to_uppercase()));
    assert!(rig.has_label(LEFT_ABOUT));
    assert!(rig.has_label("• Read the tuning: The items are still empty."));
    listed(&mut rig, vec![written.clone()]);
    assert!(rig.has_label(PROPOSER));
    assert!(!rig.has_label(DRAFTING), "the draft is drawn");
    // The draft is drawn under its own id, and asks only to be read.
    let draft = draft_panel(&written.id);
    let asked: Vec<PanelCommand> = rig
        .commands()
        .into_iter()
        .filter_map(|command| match command {
            Command::Panel(command) => Some(command),
            _ => None,
        })
        .collect();
    assert!(
        asked.iter().any(
            |command| matches!(command, PanelCommand::Resolve { panel, .. } if *panel == draft)
        ),
        "{asked:?}"
    );
    // What would act in it is drawn off, and pressing it sends nothing.
    assert!(rig.has_label(panel_egui::panel::LOOK_ONLY));
    assert!(rig.control("New todo").accesskit_node().is_disabled());
    rig.control("New todo").click();
    frames(&mut rig);
    let acted = rig.commands().into_iter().any(|command| {
        matches!(
            command,
            Command::Panel(PanelCommand::Submit { .. } | PanelCommand::SaveViewState { .. })
        )
    });
    assert!(!acted, "a draft is only looked at");
    // Its next draft takes the first one's place, where it was.
    let again = DRAFT.replace("New todo", "Add a todo");
    rig.emit(Event::Proposal(ProposalEvent::Drafted {
        proposal: written.id.clone(),
        revision: 2,
        spec: again,
    }));
    frames(&mut rig);
    assert!(rig.has_label("Add a todo") && !rig.has_label("New todo"));
    assert!(rig.project_screen().panels.pages.contains_key(&draft));
    // A proposal that says only what it must shows no empty heading.
    let bare = PanelProposal {
        brief: Some(ProposalBrief {
            title: "Gameplay".to_owned(),
            panel_id: "gameplay".to_owned(),
            purpose: "Play the game.".to_owned(),
            ..ProposalBrief::default()
        }),
        ..written
    };
    listed(&mut rig, vec![bare]);
    for heading in [HOLDS, NEEDS, CANT, ASSUMED] {
        assert!(!rig.has_label(&heading.to_uppercase()), "{heading}");
    }
}

#[test]
fn what_the_user_writes_in_the_window_goes_to_the_proposer_and_they_can_stop_it() {
    let mut rig = rig();
    let open = asked(Some(brief()));
    listed(&mut rig, vec![open.clone()]);
    rig.emit(opened(&open, Vec::new(), Some(DRAFT)));
    frames(&mut rig);
    // No draft read yet says so only when there is none: this one draws.
    assert!(!rig.has_label(NO_DRAFT));
    rig.compose("Put the tuning on the right");
    rig.harness.key_press(egui::Key::Enter);
    frames(&mut rig);
    let sent = rig.commands();
    assert!(
        sent.contains(&Command::SendMessage {
            conversation: open.conversation.clone(),
            text: "Put the tuning on the right".to_owned(),
            panel: None,
            attachments: Vec::new(),
        }),
        "{sent:?}"
    );
    // On its way, it shows in the window, and the chat has none of it.
    assert!(rig.has_label("Put the tuning on the right"));
    assert!(rig.project_screen().model.conversation.outgoing.is_empty());
    // While the proposer works, Stop stops its turn.
    rig.emit(Event::TurnStarted {
        conversation: open.conversation.clone(),
        turn: TurnId("turn_p".to_owned()),
    });
    frames(&mut rig);
    rig.click("Stop");
    assert!(
        rig.commands()
            .contains(&Command::StopTurn(open.conversation.clone()))
    );
}

#[test]
fn a_proposal_with_no_draft_says_so_and_one_that_stopped_says_why() {
    let mut rig = rig();
    let open = asked(None);
    listed(&mut rig, vec![open.clone()]);
    let notice = polywright_core::conversation::Message {
        role: polywright_core::conversation::Role::System,
        content: polywright_core::conversation::MessageContent::Notice {
            text: "The reply hit the length limit.".to_owned(),
            tone: polywright_core::conversation::NoticeTone::Warning,
        },
        ..text(Speaker::System, "x")
    };
    // A draft that does not read is no draft.
    rig.emit(opened(&open, vec![notice], Some("- not a panel")));
    frames(&mut rig);
    assert!(rig.has_label(NO_DRAFT));
    assert!(!rig.has_label(PROPOSING), "nobody is working on it");
    assert!(rig.has_label("The reply hit the length limit."));
}

#[test]
fn build_it_is_off_until_there_is_a_draft_to_build_and_says_why() {
    let mut rig = rig();
    let off = |rig: &Rig| rig.control(BUILD).accesskit_node().is_disabled();
    // No draft yet.
    let open = asked(Some(ProposalBrief {
        needs_first: Vec::new(),
        ..brief()
    }));
    listed(&mut rig, vec![open.clone()]);
    rig.emit(opened(&open, Vec::new(), None));
    frames(&mut rig);
    assert!(off(&rig));
    // Drafted: it can be built, what it needs first included (Build it
    // makes that first).
    let drafted = |brief: ProposalBrief| PanelProposal {
        brief: Some(brief),
        draft: Some(Draft {
            revision: 1,
            hash: "h".to_owned(),
        }),
        ..open.clone()
    };
    listed(&mut rig, vec![drafted(brief())]);
    rig.emit(opened(&open, Vec::new(), Some(DRAFT)));
    frames(&mut rig);
    assert!(!off(&rig));
    // Unless the proposer is still working.
    let ready = drafted(ProposalBrief {
        needs_first: Vec::new(),
        ..brief()
    });
    listed(&mut rig, vec![ready.clone()]);
    frames(&mut rig);
    assert!(!off(&rig));
    rig.emit(Event::TurnStarted {
        conversation: open.conversation.clone(),
        turn: TurnId("turn_p".to_owned()),
    });
    frames(&mut rig);
    assert!(off(&rig));
    // Being built, the window says so and offers nothing more.
    let building = PanelProposal {
        state: ProposalState::Building {
            task: polywright_core::TaskId("task_b".to_owned()),
        },
        ..ready
    };
    listed(&mut rig, vec![building]);
    frames(&mut rig);
    assert!(rig.has_label(BEING_BUILT));
    assert!(!rig.has_label(BUILD) && !rig.has_label(NOT_NOW));
    assert!(!rig.has_label(NOTHING_ADDED));
}

#[test]
fn closing_keeps_the_proposal_waiting_and_not_now_or_discard_say_so_to_the_worker() {
    let mut rig = rig();
    let open = asked(Some(brief()));
    let waiting = format!("Proposal: {}", open.title());
    listed(&mut rig, vec![open.clone()]);
    // Listed and not open, it waits in the panel list, and opens from it.
    assert!(rig.has_label(&waiting));
    assert!(!rig.has_label(NOTHING_ADDED), "it never opens itself");
    rig.click(&waiting);
    assert_eq!(
        proposal_commands(&rig),
        [ProposalCommand::Open(open.id.clone())]
    );
    rig.emit(opened(&open, Vec::new(), Some(DRAFT)));
    frames(&mut rig);
    assert!(rig.has_label(NOTHING_ADDED));
    assert!(!rig.has_label(&waiting), "its window is open");
    // Closed, it waits again as it was, and nothing was sent.
    rig.harness.key_press(egui::Key::Escape);
    frames(&mut rig);
    assert!(!rig.has_label(NOTHING_ADDED));
    assert!(rig.has_label(&waiting));
    assert!(proposal_commands(&rig).is_empty());
    let pages = &rig.project_screen().panels.pages;
    assert!(
        !pages.contains_key(&draft_panel(&open.id)),
        "its draft's page went"
    );
    // Its close control does the same.
    rig.emit(opened(&open, Vec::new(), Some(DRAFT)));
    frames(&mut rig);
    rig.click(crate::screens::project::proposal::CLOSE);
    frames(&mut rig);
    assert!(!rig.has_label(NOTHING_ADDED));
    assert!(proposal_commands(&rig).is_empty());
    // Not now sets it aside; Discard throws it away; Build it builds it.
    let drafted = PanelProposal {
        brief: Some(ProposalBrief {
            needs_first: Vec::new(),
            ..brief()
        }),
        draft: Some(Draft {
            revision: 1,
            hash: "h".to_owned(),
        }),
        ..open.clone()
    };
    listed(&mut rig, vec![drafted]);
    for (button, command) in [
        (NOT_NOW, ProposalCommand::Park(open.id.clone())),
        (DISCARD, ProposalCommand::Discard(open.id.clone())),
        (BUILD, ProposalCommand::Build(open.id.clone())),
    ] {
        rig.emit(opened(&open, Vec::new(), Some(DRAFT)));
        frames(&mut rig);
        rig.click(button);
        frames(&mut rig);
        assert_eq!(proposal_commands(&rig), [command]);
        assert!(!rig.has_label(NOTHING_ADDED));
    }
    // One no longer listed has no window to show, whichever came first.
    rig.emit(opened(&open, Vec::new(), None));
    listed(&mut rig, Vec::new());
    assert!(!rig.has_label(NOTHING_ADDED));
    rig.emit(opened(&open, Vec::new(), None));
    frames(&mut rig);
    assert!(!rig.has_label(NOTHING_ADDED));
    assert!(rig.project_screen().model.proposals.open.is_none());
    // With the nav down to its icons, a waiting proposal has one too.
    listed(&mut rig, vec![open.clone()]);
    rig.project_screen_mut().ui_state.nav_compact = true;
    frames(&mut rig);
    rig.commands();
    // Its icon is named by what it says under the pointer.
    assert!(rig.project_screen().ui_state.nav_compact);
    rig.click(&waiting);
    frames(&mut rig);
    assert_eq!(proposal_commands(&rig), [ProposalCommand::Open(open.id)]);
}

/// The panel `id` of a set, titled `title`, with a draft when `drafted`.
fn panel_of_set(id: &str, title: &str, drafted: bool) -> PanelProposal {
    PanelProposal {
        brief: Some(ProposalBrief {
            title: title.to_owned(),
            panel_id: title.to_lowercase(),
            needs_first: Vec::new(),
            ..brief()
        }),
        draft: drafted.then(|| Draft {
            revision: 1,
            hash: "h".to_owned(),
        }),
        ..of_set(id, ProposalState::Open)
    }
}

#[test]
fn a_set_s_panels_are_tabs_of_one_window_built_together() {
    let mut rig = rig();
    let (sprites, levels) = (
        panel_of_set("pp_a", "Sprites", true),
        panel_of_set("pp_b", "Levels", false),
    );
    listed(&mut rig, vec![sprites.clone(), levels.clone()]);
    // The set waits as one row, and opens as one window.
    assert!(rig.has_label("Proposal: Sprites"));
    assert!(!rig.has_label("Proposal: Levels"));
    rig.emit(opened(&sprites, Vec::new(), Some(DRAFT)));
    frames(&mut rig);
    rig.commands();
    // One panel has no draft yet: they can't be built.
    let build = |rig: &Rig| rig.control(BUILD_SET).accesskit_node().is_disabled();
    assert!(build(&rig));
    assert!(!rig.has_label(BUILD), "one button for the set");
    // Each panel is a tab: choosing one asks for it, and the window stays.
    rig.click("Levels");
    frames(&mut rig);
    assert_eq!(
        proposal_commands(&rig),
        [ProposalCommand::Open(levels.id.clone())]
    );
    assert!(rig.has_label(NOTHING_ADDED_SET));
    rig.emit(opened(&levels, Vec::new(), None));
    frames(&mut rig);
    assert!(rig.has_label(NO_DRAFT) || rig.has_label(DRAFTING));
    // Every panel drafted, Build them builds the set.
    let drafted = panel_of_set("pp_b", "Levels", true);
    listed(&mut rig, vec![sprites.clone(), drafted.clone()]);
    rig.emit(opened(&drafted, Vec::new(), Some(DRAFT)));
    frames(&mut rig);
    rig.commands();
    assert!(!build(&rig));
    rig.click(BUILD_SET);
    frames(&mut rig);
    assert_eq!(
        proposal_commands(&rig),
        [ProposalCommand::Build(drafted.id.clone())]
    );
    assert!(
        !rig.has_label(NOTHING_ADDED_SET),
        "the build is the set's from here"
    );
}

#[test]
fn a_panel_removed_from_a_set_or_built_leaves_the_window_on_the_next() {
    let mut rig = rig();
    let (sprites, levels) = (
        panel_of_set("pp_a", "Sprites", true),
        panel_of_set("pp_b", "Levels", true),
    );
    listed(&mut rig, vec![sprites.clone(), levels.clone()]);
    rig.emit(opened(&sprites, Vec::new(), Some(DRAFT)));
    frames(&mut rig);
    rig.commands();
    // Removing the panel shown takes it out of the set alone.
    assert!(!rig.has_label(DISCARD));
    rig.click(REMOVE_PANEL);
    frames(&mut rig);
    assert_eq!(
        proposal_commands(&rig),
        [ProposalCommand::Discard(sprites.id.clone())]
    );
    assert!(rig.has_label(NOTHING_ADDED_SET), "the window stays");
    // Gone, the window is the next panel's, whose draft it asks for once.
    listed(&mut rig, vec![levels.clone()]);
    assert_eq!(
        proposal_commands(&rig),
        [ProposalCommand::Open(levels.id.clone())]
    );
    frames(&mut rig);
    assert!(proposal_commands(&rig).is_empty(), "asked once");
    rig.emit(opened(&levels, Vec::new(), Some(DRAFT)));
    frames(&mut rig);
    // The one left is a proposal like any other.
    assert!(rig.has_label(BUILD) && rig.has_label(DISCARD));
    assert!(!rig.has_label(BUILD_SET) && !rig.has_label(REMOVE_PANEL));
    // While a set is built, a panel waiting its turn says so too.
    let queued = PanelProposal {
        state: ProposalState::Queued,
        ..levels.clone()
    };
    let building = PanelProposal {
        state: ProposalState::Building {
            task: polywright_core::TaskId("task_b".to_owned()),
        },
        ..sprites
    };
    listed(&mut rig, vec![building, queued]);
    frames(&mut rig);
    assert!(rig.has_label(BEING_BUILT));
    assert!(!rig.has_label(BUILD_SET) && !rig.has_label(NOT_NOW));
}
