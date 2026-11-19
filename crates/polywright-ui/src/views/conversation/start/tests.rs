use polywright_core::Event;
use polywright_core::conversation::FileContext;
use polywright_core::setup::SetupReport;
use polywright_core::worker::{CreationProgress, CreationStep, StepState};
use polywright_core::workspace::WorkspaceManifest;

use super::*;
use crate::tests::fixtures::{TODO_VIEW, conv, ready_report, view};

/// What a look through a folder with something in it says.
fn game() -> Found {
    Found {
        headline: "This looks like a game project.".to_string(),
        facts: vec!["42 files in 1 folder".to_string()],
        suggestions: vec![
            Suggestion {
                id: "game/level-editor".to_string(),
                title: "Level editor".to_string(),
                why: "The levels, laid out.".to_string(),
                request: "Add a panel for this project: Level editor.".to_string(),
            },
            Suggestion {
                id: "game/sprites".to_string(),
                title: "Sprite board".to_string(),
                why: "Every sprite.".to_string(),
                request: "Add a panel for this project: Sprite board.".to_string(),
            },
        ],
        reading: Reading::NotAsked,
    }
}

/// A model that was told `found`.
fn told(found: Found) -> Model {
    let mut model = Model::default();
    model.apply(Event::Found(found), 0.0);
    model
}

/// A model of a folder with no `.polywright/`, its conversation open.
fn stateless() -> Model {
    let mut model = Model::default();
    model.apply(
        Event::Setup(SetupReport {
            project_state: false,
            ..ready_report()
        }),
        0.0,
    );
    model
        .conversation
        .opened(conv(), Vec::new(), ConversationKind::ProjectAgent);
    model
}

fn message() -> Command {
    Command::SendMessage {
        conversation: conv(),
        text: "What is this?".to_string(),
        panel: None,
        attachments: Vec::new(),
    }
}

fn add() -> Command {
    Command::Proposal(ProposalCommand::Start {
        words: "Add a panel".to_string(),
        reworks: None,
    })
}

#[test]
fn a_project_stands_blank_found_or_under_way() {
    assert_eq!(
        standing(&Model::default()),
        Standing::Under,
        "not known yet"
    );
    assert_eq!(standing(&told(Found::default())), Standing::Blank);
    assert_eq!(standing(&told(game())), Standing::Found);

    // A panel, or setting up begun or over, puts the start behind it.
    let mut model = told(game());
    model.apply(
        Event::Workspace(WorkspaceManifest {
            views: vec![view("todos", "Todos", TODO_VIEW, true)],
        }),
        0.0,
    );
    assert_eq!(standing(&model), Standing::Under, "it has a panel");
    let mut model = told(Found::default());
    model.creation.progressed(CreationProgress::new(
        CreationStep::SaveConfig,
        StepState::Running,
        None,
    ));
    assert_eq!(standing(&model), Standing::Under, "setting up began");
    let mut model = told(Found::default());
    model.creation.finished = true;
    assert_eq!(standing(&model), Standing::Under, "setting up is over");
}

#[test]
fn settled_suggestions_are_left_out() {
    let found = game();
    let mut start = StartUi::default();
    assert_eq!(open(&found, &start).len(), 2);
    start.settled.insert("game/level-editor".to_string());
    let rest = open(&found, &start);
    assert_eq!(rest.len(), 1);
    assert_eq!(rest[0].title, "Sprite board");
}

#[test]
fn the_first_thing_sent_in_a_folder_without_state_has_it_made_first() {
    let model = stateless();
    let mut outbox = vec![Command::LoadTasks, message()];
    keep_state(&model, &mut outbox);
    assert_eq!(
        outbox,
        [Command::LoadTasks, Command::InitProjectState, message()]
    );
    // Once is enough.
    keep_state(&model, &mut outbox);
    assert_eq!(outbox.len(), 3);

    let mut outbox = vec![add()];
    keep_state(&model, &mut outbox);
    assert_eq!(outbox, [Command::InitProjectState, add()]);

    let about = Command::AskAboutFile {
        conversation: conv(),
        text: "Why?".to_string(),
        file: FileContext::whole("src/main.rs"),
        attachments: Vec::new(),
    };
    let mut outbox = vec![about.clone()];
    keep_state(&model, &mut outbox);
    assert_eq!(outbox, [Command::InitProjectState, about]);
}

#[test]
fn looking_at_a_folder_writes_nothing() {
    let model = stateless();
    let mut outbox = vec![Command::LoadTasks, Command::LookDeeper];
    keep_state(&model, &mut outbox);
    assert_eq!(outbox, [Command::LoadTasks, Command::LookDeeper]);

    // The interview keeps its own state: only what it proposes makes any.
    let mut planning = stateless();
    planning.conversation.kind = ConversationKind::Creator(CreatorMode::ExistingProject);
    let mut outbox = vec![message()];
    keep_state(&planning, &mut outbox);
    assert_eq!(outbox, [message()]);
    let mut outbox = vec![add()];
    keep_state(&planning, &mut outbox);
    assert_eq!(outbox, [Command::InitProjectState, add()]);
}

#[test]
fn a_folder_with_state_or_getting_it_is_left_alone() {
    // Not known yet, and already there.
    for model in [Model::default(), {
        let mut model = Model::default();
        model.apply(Event::Setup(ready_report()), 0.0);
        model
    }] {
        let mut outbox = vec![message()];
        keep_state(&model, &mut outbox);
        assert_eq!(outbox, [message()]);
    }
    let mut model = stateless();
    model.setup.initializing_state = true;
    let mut outbox = vec![message()];
    keep_state(&model, &mut outbox);
    assert_eq!(outbox, [message()], "it is being made");
}

#[test]
fn asking_to_look_deeper_shows_reading_at_once() {
    let mut found = Some(game());
    sent(&mut found, &Command::LoadTasks);
    assert_eq!(
        found.as_ref().map(|found| found.reading),
        Some(Reading::NotAsked)
    );
    sent(&mut found, &Command::LookDeeper);
    assert_eq!(found.map(|found| found.reading), Some(Reading::Reading));
    let mut nothing = None;
    sent(&mut nothing, &Command::LookDeeper);
    assert_eq!(nothing, None);
}

#[test]
fn before_anything_was_found_there_is_no_card() {
    use egui_kittest::kittest::Queryable;
    let draw = |ui: &mut Ui, parts: &mut crate::tests::fixtures::Parts| {
        let mut out = Out {
            outbox: &mut parts.outbox,
        };
        found(ui, &parts.model, &mut parts.ui_state, &mut out);
    };
    let mut harness = crate::tests::themed(draw, Default::default());
    harness.run();
    assert!(
        harness
            .query_by_label("This looks like a game project.")
            .is_none()
    );
    harness.state_mut().model.found = Some(game());
    harness.run();
    assert!(
        harness
            .query_by_label("This looks like a game project.")
            .is_some()
    );
    assert!(harness.state().outbox.is_empty());
}
