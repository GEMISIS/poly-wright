//! The first step, called directly: the invitation is posted once and
//! only for a new project, a proposal is checked before it is put to the
//! user, and the words of the question and the panels' task.

use polywright_backend::tools::{ProposedItem, ProposedPanel, ProposedTask};
use polywright_core::conversation::CreatorMode;
use polywright_core::creation::CreationRecord;
use polywright_core::panel;
use polywright_core::store::{ItemStore, TranscriptRecord};
use polywright_core::worker::Event;

use super::*;
use crate::tests::kinds::with_story;
use crate::tests::support::*;

fn home() -> ConversationId {
    ConversationId("conv_home".to_string())
}

/// A unit with the Project Agent's conversation `home` open, setting up a
/// project in `mode` with the story's kinds.
fn setting_up(mode: CreatorMode) -> Unit {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    let unit = rig.unit();
    let mut record = CreationRecord::started(mode, "Story", &ConversationId("c".into()), "p");
    record.agent = Some(home());
    unit.service.begin_record(record);
    let fresh = unit.service.fresh(&home(), ConversationKind::ProjectAgent);
    unit.service.state().conversations.insert(home(), fresh);
    unit
}

/// The questions posted among `events`.
fn questions(events: &[Event]) -> Vec<Question> {
    events.iter().filter_map(question_of).collect()
}

/// Write the panel `id` into `unit`'s project.
fn with_panel(unit: &Unit, id: &str) {
    let root = &unit.rig.project.root;
    let path = panel::panel_path(root, panel::PanelStorage::Committed, id);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, crate::tests::designer::spec(id, id)).unwrap();
}

#[test]
fn the_invitation_is_one_notice_posted_as_setting_up_finishes_and_never_for_one_that_existed() {
    // In the live run of 2026-11-10 the first step was a free-text
    // question, and the CLI took the user's next request as its answer. A
    // notice waits for nothing.
    let unit = setting_up(CreatorMode::NewProject);
    unit.service.finish_creation(home());
    // Setting up finishes once: finishing again, as a restart would, posts
    // nothing more.
    unit.service.finish_creation(home());
    let events = unit.events();
    assert!(questions(&events).is_empty(), "no question");
    assert_eq!(
        notices(&events),
        ["Story is set up.".to_string(), INVITE.to_string()],
        "said once, in one voice, with no panel"
    );
    // The transcript keeps it, in the Project Agent's own voice.
    let kept = unit.rig.store.transcript(&home());
    assert!(kept.iter().any(|record| matches!(record,
    TranscriptRecord::Message { message } if message.role == Role::Agent
        && message.content == MessageContent::Notice {
            text: INVITE.to_string(),
            tone: NoticeTone::Success,
        })));
    // With panels, it starts with their buttons.
    let panelled = setting_up(CreatorMode::NewProject);
    with_panel(&panelled, "board");
    panelled.service.offer_first_step(&home());
    // The promise is the proposal's alone: under Autonomous autonomy a
    // plain request is acted on at once, as the live run of 2026-11-11 did.
    assert_eq!(
        notices(&panelled.events()),
        [
            "Each panel's buttons start its agents. Tell me what to make first, or describe the \
          whole project and I'll propose its first items and tasks for your approval before \
          anything is created."
        ]
    );

    let existing = setting_up(CreatorMode::ExistingProject);
    existing.service.offer_first_step(&home());
    assert!(existing.events().is_empty());
    // Nor is one posted where there is no Project Agent conversation, or
    // in a conversation that isn't the Project Agent's, or with no record
    // of setting up at all.
    let elsewhere = setting_up(CreatorMode::NewProject);
    elsewhere
        .service
        .offer_first_step(&ConversationId("nowhere".into()));
    let creator = ConversationId("conv_creator".into());
    let interview = elsewhere
        .service
        .fresh(&creator, ConversationKind::Creator(CreatorMode::NewProject));
    elsewhere
        .service
        .state()
        .conversations
        .insert(creator.clone(), interview);
    elsewhere.service.offer_first_step(&creator);
    assert!(notices(&elsewhere.events()).is_empty());
    let unrecorded = Rig::new(Vec::new()).unit();
    unrecorded.service.offer_first_step(&home());
    assert!(unrecorded.events().is_empty());
}

#[test]
fn while_a_structure_is_proposed_nothing_is_created_or_started() {
    let unit = setting_up(CreatorMode::NewProject);
    let dispatch = polywright_backend::tools::DISPATCH_SPECIALIST;
    let read = polywright_backend::tools::READ_FILE;
    // In a round that proposes, every creating tool is refused, before the
    // proposal is made as after; reading is not.
    assert_eq!(
        unit.service.awaits_answer(&home(), dispatch, true),
        Some(AWAITS_ANSWER)
    );
    assert_eq!(unit.service.awaits_answer(&home(), read, true), None);
    // In a round that doesn't, nothing is refused until a proposal waits.
    assert_eq!(unit.service.awaits_answer(&home(), dispatch, false), None);
    let args = ProposeStructureArgs {
        summary: "s".into(),
        tasks: vec![task("Plan", None)],
        ..ProposeStructureArgs::default()
    };
    assert_eq!(unit.service.propose_structure(&home(), "s", args), Ok(None));
    for name in FENCED {
        assert_eq!(
            unit.service.awaits_answer(&home(), name, false),
            Some(AWAITS_ANSWER),
            "{name}"
        );
    }
    assert_eq!(unit.service.awaits_answer(&home(), read, false), None);
    // A conversation that isn't open waits for nothing.
    let nowhere = ConversationId("nowhere".into());
    assert_eq!(unit.service.awaits_answer(&nowhere, dispatch, false), None);
}

fn item(kind: &str, id: &str) -> ProposedItem {
    ProposedItem {
        kind: kind.to_string(),
        item: id.to_string(),
        name: None,
        fields: serde_json::Map::new(),
    }
}

fn panel(id: &str) -> ProposedPanel {
    ProposedPanel {
        id: id.to_string(),
        title: id.to_string(),
        what: "shows it".to_string(),
    }
}

fn task(title: &str, specialist: Option<&str>) -> ProposedTask {
    ProposedTask {
        title: title.to_string(),
        what: "does it".to_string(),
        specialist: specialist.map(str::to_string),
    }
}

#[test]
fn a_proposal_is_checked_before_it_is_put_to_the_user() {
    let unit = setting_up(CreatorMode::NewProject);
    let empty = ProposeStructureArgs::default();
    assert_eq!(
        unit.service.structure_problems(&empty),
        [EMPTY_STRUCTURE.to_string()]
    );
    let wrong = ProposeStructureArgs {
        summary: "s".into(),
        items: vec![
            item("ghost", "a"),
            item("character", "Bad Id"),
            item("character", "mira"),
            item("character", "new"),
            item("character", "new"),
        ],
        panels: (0..7).map(|at| panel(&format!("p{at}"))).collect(),
        tasks: vec![
            task("Draw", Some("nobody")),
            task("Plan", None),
            task("Blank", Some(" ")),
        ],
    };
    let problems = unit.service.structure_problems(&wrong);
    let said = problems.join("\n");
    for phrase in [
        "ghost/a: the project has no kind \"ghost\"",
        "character/Bad Id: an item's id is lowercase",
        "character/mira is an item already",
        "character/new is proposed twice",
        "at most 6 panels",
        "names no specialist the project has: \"nobody\"",
    ] {
        assert!(said.contains(phrase), "{phrase:?} in {said}");
    }
    let mut twice = ProposeStructureArgs {
        summary: "s".into(),
        panels: vec![panel("a"), panel("a"), panel("Bad")],
        ..ProposeStructureArgs::default()
    };
    let said = unit.service.structure_problems(&twice).join("\n");
    assert!(said.contains("the panel a is proposed twice"), "{said}");
    assert!(
        said.contains("the panel id \"Bad\" is not lowercase"),
        "{said}"
    );
    // A panel the project has already is never proposed again: "Create it"
    // would have the designer rewrite it.
    with_panel(&unit, "board");
    twice.panels = vec![panel("board")];
    let said = unit.service.structure_problems(&twice).join("\n");
    assert!(said.contains("the panel board exists already"), "{said}");
    twice.panels = vec![panel("fine")];
    twice.tasks = vec![task("Code", Some("coder"))];
    assert!(unit.service.structure_problems(&twice).is_empty());
    // A proposal that fails its check is refused.
    let refused = unit
        .service
        .propose_structure(&home(), "s", empty)
        .unwrap_err();
    assert!(refused.starts_with(FIX_PROPOSAL), "{refused}");
    // One that passes is put to the user.
    assert_eq!(
        unit.service.propose_structure(&home(), "s", twice),
        Ok(None)
    );
    let asked = questions(&unit.events());
    assert_eq!(asked.len(), 1);
    let labels: Vec<&str> = asked[0].options.iter().map(|o| o.label.as_str()).collect();
    assert_eq!(labels, ["Create it", "Change something"]);
}

#[test]
fn the_question_and_the_panels_task_say_what_is_proposed_and_what_accepting_does() {
    let proposal = StructureProposal {
        args: ProposeStructureArgs {
            summary: " A platformer with slimes. ".into(),
            items: vec![
                ProposedItem {
                    name: Some("Slime".into()),
                    ..item("enemy", "slime")
                },
                item("enemy", "ghost"),
            ],
            panels: vec![ProposedPanel {
                id: "enemies".into(),
                title: "Enemies".into(),
                what: "edit each enemy".into(),
            }],
            tasks: vec![
                task("Draw the slime", Some("artist")),
                task("Plan a level", None),
            ],
        },
    };
    let question = structure_question(&proposal, "Slimes");
    assert_eq!(
        question.prompt,
        format!(
            "Create this structure for Slimes?\n\nA platformer with slimes.\n\nItems:\n- \
             enemy/slime: Slime\n- enemy/ghost\n\nPanels:\n- Enemies (enemies): edit each \
             enemy\n\nFirst tasks:\n- Draw the slime (artist): does it\n- Plan a level: does \
             it\n\nAccepting saves the items (empty, for you and the agents to fill), has \
             the panel designer build the panels and lists the tasks for you to start one by \
             one. {NOTHING_RUNS}"
        )
    );
    assert_eq!(
        question.options[0].description,
        "Save the items, build the panels and list the tasks."
    );
    assert_eq!(question.category, DecisionCategory::Product);
    assert!(question.allow_free_text && !question.long_answer);
    let made = ["enemy/slime".to_string(), "enemy/ghost".to_string()];
    let task = panels_task(&proposal.args, &made);
    assert!(
        task.contains("- Enemies (enemies): edit each enemy"),
        "{task}"
    );
    assert!(
        task.ends_with("fill them: enemy/slime, enemy/ghost."),
        "{task}"
    );
    assert!(!panels_task(&proposal.args, &[]).contains("Bind each"));
}

#[test]
fn a_structure_with_no_panel_never_mentions_the_panel_designer() {
    // In the live run a proposal of one item and one task said it "has the
    // panel designer build the panels".
    let mut args = ProposeStructureArgs {
        summary: "s".into(),
        items: vec![item("tileset", "forest-temple")],
        tasks: vec![task("Draw it", None)],
        ..ProposeStructureArgs::default()
    };
    let question = structure_question(&StructureProposal { args: args.clone() }, "Magic");
    assert!(!question.prompt.contains("panel"), "{}", question.prompt);
    assert!(
        question.prompt.ends_with(
            "Accepting saves the items (empty, for you and the agents to fill) and lists the \
             tasks for you to start one by one. Nothing runs until you ask."
        ),
        "{}",
        question.prompt
    );
    assert_eq!(
        question.options[0].description,
        "Save the items and list the tasks."
    );
    args.items.clear();
    assert_eq!(
        accept_effect(&args),
        format!("Accepting lists the tasks for you to start one by one. {NOTHING_RUNS}")
    );
    assert_eq!(create_it(&args), "List the tasks.");
    args.tasks.clear();
    args.panels = vec![panel("board")];
    assert_eq!(
        accept_effect(&args),
        format!("Accepting has the panel designer build the panels. {NOTHING_RUNS}")
    );
    assert_eq!(create_it(&args), "Build the panels.");
}

#[test]
fn accepting_items_saves_each_with_its_name_where_its_kind_has_a_title() {
    let unit = setting_up(CreatorMode::NewProject);
    let mut wrong = item("shot", "late");
    wrong.fields.insert("title".into(), serde_json::json!(5));
    let proposal = StructureProposal {
        args: ProposeStructureArgs {
            summary: "Shots.".into(),
            items: vec![
                ProposedItem {
                    name: Some(" The dawn ".into()),
                    ..item("shot", "dawn")
                },
                ProposedItem {
                    name: Some("Ren".into()),
                    ..item("character", "ren")
                },
                wrong,
            ],
            ..ProposeStructureArgs::default()
        },
    };
    let question = structure_question(&proposal, "Story");
    unit.service
        .structure_accepted(&home(), "s", &question, proposal, "Create it");
    let load = |key: &str| {
        let key = ItemKey::parse(key).unwrap();
        unit.rig.store.inner.load_item(&key).unwrap()
    };
    let dawn = load("shot/dawn").expect("the dawn");
    assert_eq!(dawn.fields["title"], "The dawn");
    let ren = load("character/ren").expect("ren");
    assert!(ren.fields.is_empty(), "no field to name it in");
    assert!(load("shot/late").is_none(), "its title is no text");
    let result = crate::context::history(&unit.rig.store.transcript(&home()))
        .into_iter()
        .find_map(|item| match item {
            polywright_backend::TurnItem::ToolResult { id, output, .. } if id == "s" => {
                Some(output)
            }
            _ => None,
        })
        .expect("the call's result");
    assert!(
        result.starts_with("Items saved: shot/dawn, character/ren.\nItems not saved: shot/late: "),
        "{result}"
    );
}

#[test]
fn the_kinds_folders_are_the_projects_own_without_slashes() {
    let unit = setting_up(CreatorMode::NewProject);
    let folders = unit.service.kind_folders();
    assert!(!folders.is_empty(), "{folders:?}");
    assert!(
        folders
            .iter()
            .all(|folder| !folder.starts_with('/') && !folder.ends_with('/')),
        "{folders:?}"
    );
    let none = Rig::new(Vec::new()).unit();
    assert!(none.service.kind_folders().is_empty());
}

#[test]
fn accepting_a_structure_of_tasks_alone_lists_them_and_makes_nothing() {
    let unit = setting_up(CreatorMode::NewProject);
    let proposal = StructureProposal {
        args: ProposeStructureArgs {
            summary: "Later.".into(),
            tasks: vec![task("Plan a level", None)],
            ..ProposeStructureArgs::default()
        },
    };
    let question = structure_question(&proposal, "Story");
    unit.service
        .structure_accepted(&home(), "s", &question, proposal, "Create it");
    let said = notices(&unit.events());
    // The card comes first; the turn that follows has no scripted reply,
    // which the unit says in a notice of its own.
    assert_eq!(
        said[0],
        format!("{FIRST_TASKS}\n1. Plan a level: does it\n{START_ONE}")
    );
    let result = crate::context::history(&unit.rig.store.transcript(&home()))
        .into_iter()
        .find_map(|item| match item {
            polywright_backend::TurnItem::ToolResult { id, output, .. } if id == "s" => {
                Some(output)
            }
            _ => None,
        })
        .expect("the call's result");
    assert!(result.starts_with("The first tasks are listed"), "{result}");
    assert!(
        result.ends_with("Nothing else was created or started."),
        "{result}"
    );
    assert!(
        !result.contains("Items saved") && !result.contains("panel designer"),
        "{result}"
    );
}

#[test]
fn the_question_names_the_project_by_its_folder_before_it_has_a_manifest() {
    let unit = Rig::new(Vec::new()).without_state().unit();
    let fresh = unit.service.fresh(&home(), ConversationKind::ProjectAgent);
    unit.service.state().conversations.insert(home(), fresh);
    let args = ProposeStructureArgs {
        summary: "s".into(),
        panels: vec![panel("board")],
        ..ProposeStructureArgs::default()
    };
    assert_eq!(unit.service.propose_structure(&home(), "s", args), Ok(None));
    let asked = questions(&unit.events());
    assert!(
        asked[0]
            .prompt
            .starts_with("Create this structure for demo?"),
        "{}",
        asked[0].prompt
    );
}
