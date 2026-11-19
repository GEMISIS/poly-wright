//! Planning a project beside the Project Agent's conversation: the parts
//! of the plan the user can leave out, the switch between the project's
//! two conversations, and the panels worth adding, after the conversation
//! and on Project start.

use eframe::egui;
use egui::accesskit::Role as AccessRole;
use egui_kittest::kittest::{NodeT, Queryable};
use polywright_core::conversation::{Answer, ConversationKind, CreatorMode, Role};
use polywright_core::plan::{LeftOut, PlanAgent, PlanParts, Side};
use polywright_core::worker::ProposalCommand;
use polywright_core::workspace::WorkspaceManifest;
use polywright_core::{Command, Event, QuestionId, Subject};
use polywright_testkit::tracing_guard;

use super::Rig;
use super::screens::{
    answer, answered, asked, click_lowest, found_game, fresh, game, planning, proposal,
    send_change, workspace, write_change,
};
use crate::screens::creator::proposal::{
    LIVE_VIEW, PARTS, PARTS_NOTE, STARTING_FILES, agent_label,
};
use crate::screens::project::drawer::{CLOSE, SIDES};
use crate::tests::fixtures::{TODO_VIEW, conv, ready_report, text, view};
use crate::views::conversation::start::SUGGESTIONS;

/// An agent a plan would have designed.
fn agent(id: &str, name: &str) -> PlanAgent {
    PlanAgent {
        id: id.to_string(),
        name: name.to_string(),
        purpose: format!("{name} work."),
    }
}

/// Every part the plan asked as `question` could make.
fn parts(question: &str) -> PlanParts {
    PlanParts {
        question: QuestionId(question.to_string()),
        agents: vec![agent("artist", "Artist"), agent("composer", "Composer")],
        starting_files: true,
        live_view: true,
    }
}

/// A window whose interview ended on the plan, with `parts` said for it.
fn planned(parts: PlanParts) -> Rig {
    let mut rig = planning();
    rig.emit(asked(proposal(true)));
    rig.emit(Event::Plan(parts));
    rig.harness.run();
    rig.commands();
    rig
}

/// The plan accepted without `leave_out`, as the service is sent it.
fn accept(leave_out: LeftOut) -> Command {
    Command::AcceptPlan {
        conversation: conv(),
        question: QuestionId("proposal".to_string()),
        leave_out,
    }
}

/// The tick named `label`.
fn tick<'a>(rig: &'a Rig, label: &'a str) -> egui_kittest::Node<'a> {
    rig.harness
        .get_by_role_and_label(AccessRole::CheckBox, label)
}

/// Whether a tick named `label` shows.
fn has_tick(rig: &Rig, label: &str) -> bool {
    rig.harness
        .query_by_role_and_label(AccessRole::CheckBox, label)
        .is_some()
}

/// Click the tick named `label`.
fn untick(rig: &mut Rig, label: &str) {
    tick(rig, label).click_accesskit();
    rig.harness.run();
}

/// The side of the conversation switch named `label`, if it shows.
fn side<'a>(rig: &'a Rig, label: &'a str) -> Option<egui_kittest::Node<'a>> {
    rig.harness
        .query_by_role_and_label(AccessRole::RadioButton, label)
}

/// Whether the side named `label` is the one on show.
fn shown(rig: &Rig, label: &str) -> bool {
    let side = side(rig, label).expect("the switch");
    side.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
}

/// Choose the side named `label`.
fn choose(rig: &mut Rig, label: &str) {
    side(rig, label).expect("the switch").click_accesskit();
    rig.harness.step();
    rig.harness.step();
}

/// Have something said in `rig`'s conversation.
fn spoken(mut rig: Rig) -> Rig {
    rig.emit(Event::MessageAdded {
        conversation: conv(),
        message: text(Role::User, "What is this?"),
    });
    rig.harness.run();
    rig.commands();
    rig
}

/// Adding the suggestion whose request is `words`.
fn add(words: &str) -> Command {
    Command::Proposal(ProposalCommand::Start {
        words: words.to_string(),
        reworks: None,
    })
}

#[test]
fn the_plan_lists_its_parts_and_accepting_says_which_were_unticked() {
    let _trace = tracing_guard();
    let mut rig = planned(parts("proposal"));
    assert!(rig.has_label(&PARTS.to_uppercase()));
    assert!(rig.has_label(PARTS_NOTE));
    let artist = agent_label(&agent("artist", "Artist"));
    let composer = agent_label(&agent("composer", "Composer"));
    for label in [STARTING_FILES, LIVE_VIEW, &artist, &composer] {
        assert!(has_tick(&rig, label), "{label}");
    }

    untick(&mut rig, &artist);
    untick(&mut rig, LIVE_VIEW);
    assert!(rig.commands().is_empty(), "unticking sends nothing");
    assert_eq!(
        rig.project_screen().ui_state.plan_left_out,
        LeftOut {
            agents: vec!["artist".to_string()],
            starting_files: false,
            live_view: true,
        }
    );
    // Ticked again, it is made after all.
    untick(&mut rig, LIVE_VIEW);
    assert!(!rig.project_screen().ui_state.plan_left_out.live_view);

    rig.reveal_and_click("Create Northstar");
    assert_eq!(
        rig.commands(),
        [accept(LeftOut {
            agents: vec!["artist".to_string()],
            ..LeftOut::default()
        })]
    );
    rig.harness.run();
    assert!(rig.project_screen().ui_state.plan_left_out.is_nothing());
    let model = &rig.project_screen().model;
    assert_eq!(
        model.conversation.answering[&QuestionId("proposal".to_string())],
        Answer::Option(0),
        "accepting answers it with yes"
    );
    assert!(
        tick(&rig, STARTING_FILES).accesskit_node().is_disabled(),
        "nothing to untick while the answer is on its way"
    );
}

#[test]
fn without_starting_files_there_is_no_live_view_to_tick() {
    let _trace = tracing_guard();
    let mut rig = planned(parts("proposal"));
    untick(&mut rig, STARTING_FILES);
    assert!(!has_tick(&rig, LIVE_VIEW));
    assert!(has_tick(&rig, STARTING_FILES), "to tick again");
    rig.reveal_and_click("Create Northstar");
    assert_eq!(
        rig.commands(),
        [accept(LeftOut {
            starting_files: true,
            ..LeftOut::default()
        })]
    );

    // A plan with no starting files and no live view has neither tick.
    let rig = planned(PlanParts {
        starting_files: false,
        live_view: false,
        ..parts("proposal")
    });
    assert!(rig.has_label(&PARTS.to_uppercase()));
    assert!(!has_tick(&rig, STARTING_FILES));
    assert!(!has_tick(&rig, LIVE_VIEW));
}

#[test]
fn a_refused_acceptance_says_why_until_the_plan_is_accepted_again() {
    let _trace = tracing_guard();
    let mut rig = planned(parts("proposal"));
    rig.reveal_and_click("Create Northstar");
    rig.emit(Event::Refused {
        subject: Subject::Question(QuestionId("proposal".to_string())),
        message: "That answer could not be sent.".to_string(),
    });
    rig.harness.run();
    assert!(rig.has_label("That answer could not be sent."));
    rig.commands();
    rig.reveal_and_click("Create Northstar");
    assert_eq!(rig.commands(), [accept(LeftOut::default())]);
    rig.harness.run();
    assert!(!rig.has_label("That answer could not be sent."));
}

#[test]
fn a_plan_that_makes_no_parts_shows_none_and_is_still_accepted_as_a_plan() {
    let _trace = tracing_guard();
    let mut rig = planned(PlanParts {
        agents: Vec::new(),
        starting_files: false,
        live_view: false,
        ..parts("proposal")
    });
    assert!(!rig.has_label(&PARTS.to_uppercase()));
    rig.reveal_and_click("Create Northstar");
    assert_eq!(rig.commands(), [accept(LeftOut::default())]);
}

#[test]
fn parts_said_for_another_question_are_not_this_plan_s() {
    let _trace = tracing_guard();
    let mut rig = planned(parts("an-earlier-plan"));
    assert!(!rig.has_label(&PARTS.to_uppercase()));
    assert!(!has_tick(&rig, STARTING_FILES));
    rig.reveal_and_click("Create Northstar");
    assert_eq!(rig.commands(), [answer(Answer::Option(0))]);
}

#[test]
fn changing_a_plan_with_parts_still_goes_back_to_the_interview() {
    let _trace = tracing_guard();
    let mut rig = planned(parts("proposal"));
    rig.reveal_and_click("Change something");
    rig.harness.run();
    write_change(&mut rig, "No composer");
    send_change(&mut rig);
    rig.harness.run();
    assert_eq!(
        rig.commands(),
        [answer(Answer::Text("No composer".to_string()))]
    );
    assert!(
        !rig.has_label(&PARTS.to_uppercase()),
        "back to the interview"
    );
}

#[test]
fn while_a_project_is_planned_the_chat_switches_between_its_two_conversations() {
    let _trace = tracing_guard();
    let mut rig = workspace();
    assert!(side(&rig, SIDES[1]).is_none(), "nothing is planned");
    rig.emit(Event::Planning(true));
    rig.harness.run();
    assert!(shown(&rig, SIDES[0]), "the Project Agent's is open");
    assert!(!shown(&rig, SIDES[1]));
    assert!(
        rig.commands().is_empty(),
        "showing the switch sends nothing"
    );

    rig.emit(Event::Refused {
        subject: Subject::Conversation(conv()),
        message: "That could not be sent.".to_string(),
    });
    rig.harness.run();
    assert!(rig.project_screen().model.conversation.refusal.is_some());
    rig.commands();
    choose(&mut rig, SIDES[1]);
    assert_eq!(rig.commands(), [Command::ShowConversation(Side::Planning)]);
    let conversation = &rig.project_screen().model.conversation;
    assert!(conversation.opening, "the other is on its way");
    assert!(conversation.refusal.is_none(), "asking again clears it");

    rig.emit(Event::ConversationOpened {
        conversation: conv(),
        messages: Vec::new(),
        kind: ConversationKind::Creator(CreatorMode::NewProject),
    });
    rig.harness.run();
    assert!(shown(&rig, SIDES[1]), "the interview is open");
    rig.commands();
    choose(&mut rig, SIDES[0]);
    assert_eq!(rig.commands(), [Command::ShowConversation(Side::Project)]);

    // Once the interview ends there is one conversation again.
    rig.emit(Event::Planning(false));
    rig.harness.run();
    assert!(side(&rig, SIDES[1]).is_none());
}

#[test]
fn what_is_worth_adding_follows_a_conversation_that_has_begun() {
    let _trace = tracing_guard();
    let mut rig = spoken(found_game());
    assert!(
        !rig.has_label("This looks like a game project."),
        "what was found gave way to the conversation"
    );
    assert!(rig.has_label(&SUGGESTIONS.to_uppercase()));
    assert!(rig.has_label("The levels, laid out."));
    assert_eq!(rig.label_count("Add Level editor"), 1);

    rig.reveal_and_click("Add Level editor");
    assert_eq!(
        rig.commands(),
        [
            Command::InitProjectState,
            add("Add a panel for this project: Level editor."),
        ]
    );
    rig.harness.run();
    assert!(!rig.has_label("Add Level editor"), "its row goes");
    rig.reveal_and_click("Not now: Sprite board");
    rig.harness.run();
    assert!(rig.commands().is_empty(), "setting it aside sends nothing");
    assert!(
        !rig.has_label(&SUGGESTIONS.to_uppercase()),
        "none left to show"
    );
}

#[test]
fn nothing_is_suggested_in_the_interview_or_once_the_project_has_panels() {
    let _trace = tracing_guard();
    // Nothing was said of the folder.
    let rig = spoken(workspace());
    assert!(!rig.has_label(&SUGGESTIONS.to_uppercase()));

    // The interview's conversation is the Project Creator's.
    let mut rig = found_game();
    rig.emit(Event::ConversationOpened {
        conversation: conv(),
        messages: vec![text(Role::Agent, "What are you making?")],
        kind: ConversationKind::Creator(CreatorMode::ExistingProject),
    });
    rig.harness.run();
    assert!(rig.has_label("What are you making?"));
    assert!(!rig.has_label(&SUGGESTIONS.to_uppercase()));

    // A project with a panel is past suggestions.
    let mut rig = spoken(found_game());
    rig.emit(Event::Workspace(WorkspaceManifest {
        views: vec![view("todos", "Todos", TODO_VIEW, true)],
    }));
    rig.harness.run();
    assert!(!rig.has_label(&SUGGESTIONS.to_uppercase()));
}

#[test]
fn with_the_chat_closed_project_start_shows_what_is_worth_adding() {
    let _trace = tracing_guard();
    let mut rig = answered(Rig::new(), ready_report(), Some(game()));
    assert_eq!(
        rig.label_count("Add Level editor"),
        1,
        "only in the chat while it is open"
    );
    rig.click(CLOSE);
    rig.harness.run();
    assert!(rig.has_label("No panels yet"));
    assert!(rig.has_label(&SUGGESTIONS.to_uppercase()));
    assert!(
        !rig.has_label("This looks like a game project."),
        "the chat is closed"
    );
    rig.commands();
    click_lowest(&mut rig, "Add Sprite board");
    assert_eq!(
        rig.commands(),
        [add("Add a panel for this project: Sprite board.")]
    );
    rig.harness.run();
    assert!(!rig.has_label("Add Sprite board"), "its row goes");
    click_lowest(&mut rig, "Not now: Level editor");
    rig.harness.run();
    assert!(!rig.has_label(&SUGGESTIONS.to_uppercase()));
    assert!(rig.has_label("No panels yet"));

    // A folder with nothing worth adding shows no card.
    let mut rig = answered(Rig::new(), fresh(), None);
    rig.click(CLOSE);
    rig.harness.run();
    assert!(rig.has_label("No panels yet"));
    assert!(!rig.has_label(&SUGGESTIONS.to_uppercase()));
}
