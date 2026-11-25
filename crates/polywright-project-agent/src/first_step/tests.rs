//! The first step, called directly: the invitation is posted once and
//! only for a new project, a proposal is checked before it is put to the
//! user, and the words of the question and the panels' task.

use polywright_backend::tools::{ProposedItem, ProposedPanel, ProposedTask};
use polywright_core::conversation::CreatorMode;
use polywright_core::creation::CreationRecord;
use polywright_core::panel;
use polywright_core::store::{ItemStore, StateStore, TranscriptRecord};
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
    // With a panel whose button starts an agent, it starts with the buttons.
    let panelled = setting_up(CreatorMode::NewProject);
    with_button(&panelled, "board", &builtin());
    panelled.service.offer_first_step(&home());
    // The promise is the proposal's alone: under Autonomous autonomy a
    // plain request is acted on at once, as the live run of 2026-11-11 did.
    assert_eq!(
        notices(&panelled.events()),
        [
            "Your panels' agent buttons start their agents. Tell me what to make first, or \
          describe the whole project and I'll propose its first items and tasks for your \
          approval before anything is created."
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

/// A built-in agent's id.
fn builtin() -> String {
    polywright_agents::catalog().specialists[0].id.clone()
}

/// Write the panel `id` into `unit`'s project, kept in `storage`, with a
/// button that starts `agent`.
fn with_button_in(unit: &Unit, storage: panel::PanelStorage, id: &str, agent: &str) {
    let path = panel::panel_path(&unit.rig.project.root, storage, id);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let text = format!(
        "panel_id: {id}\ntitle: {id}\nlayout: main\ncomponents:\n  - slot: main\n    \
         component: view.table\n    bind: {{ items: [task] }}\n    controllers:\n      - \
         {{ pack: ctl.invoke, agent: {agent}, prompt: Go, label: Go }}\n"
    );
    std::fs::write(path, text).unwrap();
}

/// [`with_button_in`], committed.
fn with_button(unit: &Unit, id: &str, agent: &str) {
    with_button_in(unit, panel::PanelStorage::Committed, id, agent);
}

/// Note that setting `unit`'s project up could not make the Composer.
fn composer_failed(unit: &Unit) {
    unit.service.change_record(&mut |record| {
        let agent = polywright_core::creation::SetupAgent {
            name: "Composer".to_string(),
            proposal: serde_json::Value::Null,
            outcome: polywright_core::creation::AgentOutcome::Failed("refused".to_string()),
        };
        record.agents.insert("composer".to_string(), agent);
    });
}

/// The invitation `unit` posts once setting up is over, and its tone.
fn invited(unit: &Unit) -> (String, NoticeTone) {
    unit.service.offer_first_step(&home());
    let said: Vec<(String, NoticeTone)> = unit
        .events()
        .iter()
        .filter_map(|event| match event {
            Event::MessageAdded { message, .. } => match &message.content {
                MessageContent::Notice { text, tone } => Some((text.clone(), *tone)),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(said.len(), 1, "{said:?}");
    said[0].clone()
}

/// The invitation `unit` posts, said as a success.
fn invited_ok(unit: &Unit) -> String {
    let (text, tone) = invited(unit);
    assert_eq!(tone, NoticeTone::Success, "{text}");
    text
}

#[test]
fn the_invitation_promises_only_buttons_that_are_there() {
    // The live run of 2026-11-11: no agent was made, five of six panels had
    // no agent button, and the invitation began "Each panel's buttons
    // start its agents."
    // No panels: the invitation alone.
    let bare = setting_up(CreatorMode::NewProject);
    assert_eq!(invited_ok(&bare), INVITE);
    // Panels with no agent button, or one that does not read as a panel:
    // nothing is said of buttons.
    let buttonless = setting_up(CreatorMode::NewProject);
    with_panel(&buttonless, "board");
    let broken = panel::panel_path(
        &buttonless.rig.project.root,
        panel::PanelStorage::Committed,
        "broken",
    );
    std::fs::write(broken, "panel_id: broken\ncomponents: 3\n").unwrap();
    assert_eq!(invited_ok(&buttonless), INVITE);
    // A button naming an agent there is none of starts nothing, and then
    // the others' are not spoken of either.
    let dead = setting_up(CreatorMode::NewProject);
    with_button(&dead, "music", "composer");
    assert_eq!(invited_ok(&dead), INVITE);
    let mixed = setting_up(CreatorMode::NewProject);
    with_button(&mixed, "board", &builtin());
    with_button(&mixed, "music", "composer");
    assert_eq!(invited_ok(&mixed), INVITE);
    // Every button starting an agent the project has, its own or a
    // built-in, kept with the panels or locally: the buttons are said.
    let own = setting_up(CreatorMode::NewProject);
    with_button(&own, "board", &builtin());
    with_button_in(&own, panel::PanelStorage::Local, "music", "composer");
    let composer = crate::tests::routing::mine("composer", Vec::new(), false);
    own.rig.store.inner.save_specialist(&composer).unwrap();
    assert_eq!(invited_ok(&own), format!("{PANEL_BUTTONS} {INVITE}"));
}

#[test]
fn after_failed_agents_the_invitation_says_only_what_the_set_up_notice_did_not() {
    // Which agents could not be made, and Try again, the set-up notice just
    // before it says. With jobs to compare against, a made agent brings the
    // offer to update the panels, and that is said, as a warning.
    let jobs = polywright_core::jobs::Jobs::default();
    let failed = setting_up(CreatorMode::NewProject);
    with_panel(&failed, "board");
    composer_failed(&failed);
    failed.rig.store.inner.save_jobs(&jobs).unwrap();
    assert_eq!(
        invited(&failed),
        (format!("{PANELS_OFFERED} {INVITE}"), NoticeTone::Warning)
    );
    let with_buttons = setting_up(CreatorMode::NewProject);
    with_button(&with_buttons, "board", &builtin());
    composer_failed(&with_buttons);
    with_buttons.rig.store.inner.save_jobs(&jobs).unwrap();
    assert_eq!(
        invited(&with_buttons),
        (
            format!("{PANEL_BUTTONS} {PANELS_OFFERED} {INVITE}"),
            NoticeTone::Warning
        )
    );
    // With no jobs, no offer comes: nothing more is said.
    let unoffered = setting_up(CreatorMode::NewProject);
    composer_failed(&unoffered);
    assert_eq!(invited_ok(&unoffered), INVITE);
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
        request: "shows it".to_string(),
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
        kinds: Vec::new(),
        agents: Vec::new(),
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
    // would arrange it anew.
    with_panel(&unit, "board");
    twice.panels = vec![panel("board")];
    let said = unit.service.structure_problems(&twice).join("\n");
    assert!(
        said.contains("the panel board exists already; propose only new panels, and change"),
        "{said}"
    );
    // One that says nothing of what it is for has nothing to arrange.
    twice.panels = vec![ProposedPanel {
        request: " ".into(),
        ..panel("blank")
    }];
    let said = unit.service.structure_problems(&twice).join("\n");
    assert!(said.contains("the panel blank has no `request`"), "{said}");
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
            kinds: Vec::new(),
            agents: Vec::new(),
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
                request: "edit each enemy".into(),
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
             it\n\nAccepting saves the items (empty, for you and the agents to fill), \
             has each panel arranged now (it shows here when it is made) and lists the \
             tasks for you to start one by one. {NOTHING_ELSE_RUNS}"
        )
    );
    assert_eq!(
        question.options[0].description,
        "Save the items, arrange the panels and list the tasks."
    );
    assert_eq!(question.category, DecisionCategory::Product);
    assert!(question.allow_free_text && !question.long_answer);
    // A proposal kept before a panel had a request reads the same.
    let kept: ProposedPanel =
        serde_json::from_value(serde_json::json!({"id": "a", "title": "A", "what": "shows a"}))
            .unwrap();
    assert_eq!(kept.request, "shows a");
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
        format!(
            "Accepting has each panel arranged now (it shows here when it is made). \
             {NOTHING_ELSE_RUNS}"
        )
    );
    assert_eq!(create_it(&args), "Arrange the panels.");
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

fn piece_arg(
    name: &str,
    holds: polywright_backend::tools::PieceType,
) -> polywright_backend::tools::PieceArg {
    polywright_backend::tools::PieceArg {
        name: name.into(),
        holds,
        ..Default::default()
    }
}

fn kind_arg(
    id: &str,
    name: &str,
    pieces: Vec<polywright_backend::tools::PieceArg>,
) -> polywright_backend::tools::SetKindArgs {
    polywright_backend::tools::SetKindArgs {
        kind: id.into(),
        name: Some(name.into()),
        pieces,
        ..Default::default()
    }
}

fn movie() -> ProposeStructureArgs {
    use polywright_backend::tools::{PieceArg, PieceType};
    ProposeStructureArgs {
        summary: "A short film.".into(),
        // The frame is listed before the beat it links to.
        kinds: vec![
            kind_arg(
                "frame",
                "Frame",
                vec![
                    piece_arg("name", PieceType::ShortText),
                    PieceArg {
                        kind: Some("beat".into()),
                        ..piece_arg("beat", PieceType::Link)
                    },
                    PieceArg {
                        accepts: vec!["image/*".into()],
                        ..piece_arg("image", PieceType::File)
                    },
                ],
            ),
            kind_arg(
                "beat",
                "Beat",
                vec![
                    piece_arg("name", PieceType::ShortText),
                    piece_arg("screenplay", PieceType::LongText),
                ],
            ),
            polywright_backend::tools::SetKindArgs {
                kind: "shot".into(),
                pieces: vec![piece_arg("notes", PieceType::LongText)],
                ..Default::default()
            },
        ],
        items: vec![ProposedItem {
            name: Some("The date".into()),
            ..item("beat", "the-date")
        }],
        ..ProposeStructureArgs::default()
    }
}

#[test]
fn proposed_kinds_are_checked_together_and_shown_with_their_pieces() {
    use polywright_backend::tools::{PieceArg, PieceType};
    let unit = setting_up(CreatorMode::NewProject);
    assert!(
        unit.service.structure_problems(&movie()).is_empty(),
        "{:?}",
        unit.service.structure_problems(&movie())
    );
    let question = structure_question(&StructureProposal { args: movie() }, "Film");
    assert!(
        question.prompt.contains(
            "\n\nKinds:\n- Frame: name, beat, image\n- Beat: name, screenplay\n- shot: notes"
        ),
        "{}",
        question.prompt
    );
    assert!(
        question.prompt.contains(
            "Accepting makes the kinds, each with a panel of its own and saves the items"
        ),
        "{}",
        question.prompt
    );

    let mut wrong = movie();
    wrong.kinds = vec![
        kind_arg(
            "scene",
            "Scene",
            vec![piece_arg("Bad Name", PieceType::ShortText)],
        ),
        kind_arg(
            "prop",
            "Prop",
            vec![PieceArg {
                kind: Some("nowhere".into()),
                ..piece_arg("place", PieceType::Link)
            }],
        ),
        kind_arg("empty", "Empty", Vec::new()),
        kind_arg("task", "Task", Vec::new()),
    ];
    wrong.items = vec![item("empty", "one")];
    let said = unit.service.structure_problems(&wrong).join("\n");
    assert!(
        said.contains("the kind \"scene\": a piece's name is"),
        "{said}"
    );
    assert!(said.contains("nowhere"), "{said}");
    assert!(!said.contains("empty/one"), "{said}");
    assert!(
        said.contains("the kind \"task\": task is one of PolyWright's own kinds"),
        "{said}"
    );
    let question = structure_question(&StructureProposal { args: wrong }, "Film");
    assert!(
        question.prompt.contains("\n- Empty\n"),
        "{}",
        question.prompt
    );
}

#[test]
fn accepting_kinds_makes_each_with_its_panel_whatever_order_they_link_in() {
    let unit = setting_up(CreatorMode::NewProject);
    let mut args = movie();
    args.kinds.push(kind_arg(
        "ghost",
        "Ghost",
        vec![polywright_backend::tools::PieceArg {
            kind: Some("nowhere".into()),
            ..piece_arg("haunts", polywright_backend::tools::PieceType::Link)
        }],
    ));
    let proposal = StructureProposal { args };
    let question = structure_question(&proposal, "Film");
    unit.service
        .structure_accepted(&home(), "s", &question, proposal, "Create it");
    let kinds: Vec<String> = unit
        .rig
        .store
        .inner
        .load_kinds()
        .unwrap()
        .into_iter()
        .map(|kind| kind.id.to_string())
        .collect();
    for made in ["beat", "frame"] {
        assert!(kinds.contains(&made.to_string()), "{made} in {kinds:?}");
    }
    assert!(!kinds.contains(&"ghost".to_string()));
    let key = ItemKey::parse("beat/the-date").unwrap();
    let date = unit
        .rig
        .store
        .inner
        .load_item(&key)
        .unwrap()
        .expect("the date");
    assert_eq!(date.fields["name"], "The date");
    let result = crate::context::history(&unit.rig.store.transcript(&home()))
        .into_iter()
        .find_map(|item| match item {
            polywright_backend::TurnItem::ToolResult { id, output, .. } if id == "s" => {
                Some(output)
            }
            _ => None,
        })
        .expect("the call's result");
    for phrase in [
        "Made the kind Beat. Its pieces: name (short text), screenplay (long text). It has a panel of its own, \"beat\".",
        "Made the kind Frame.",
        "Changed the kind Shot.",
        "The kind ghost was not made: ",
        "write it with set_panel in this turn",
        "Items saved: beat/the-date.",
    ] {
        assert!(result.contains(phrase), "{phrase:?} in {result}");
    }
}

/// A proposed agent that makes `kind`'s piece `slot`.
fn agent(
    (id, name): (&str, &str),
    kind: &str,
    slot: Option<&str>,
) -> polywright_backend::tools::ProposedAgent {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "name": name,
        "purpose": " Draws it from its notes. ",
        "why": "it draws",
        "produces": [{"kind": kind, "slot": slot}],
    }))
    .unwrap()
}

#[test]
fn proposed_agents_are_checked_for_their_ids_and_the_pieces_they_make() {
    // A piece nobody makes stays empty, so a structure brings its agents;
    // one that could not be saved, or that makes a piece no kind will have,
    // goes back to the Project Agent before the user is asked.
    let unit = setting_up(CreatorMode::NewProject);
    let artist = crate::tests::kinds::artist();
    unit.rig.store.inner.save_specialist(&artist).unwrap();
    let frame = Some("frame");
    let wrong = ProposeStructureArgs {
        summary: "s".into(),
        agents: vec![
            agent(("Bad Id", "Painter"), "shot", frame),
            agent(("coder", "Stand-in"), "shot", frame),
            agent(("painter", "Painter"), "shot", frame),
            agent(("painter", "Painter"), "shot", frame),
            agent((&artist.id, "Artist"), "shot", frame),
            agent(("ghost-maker", "Ghost maker"), "ghost", None),
            agent(("clipper", "Clipper"), "shot", Some("clip")),
        ],
        ..ProposeStructureArgs::default()
    };
    let problems = unit.service.structure_problems(&wrong);
    assert_eq!(
        problems,
        [
            "the agent \"Painter\": its id \"Bad Id\" is not kebab-case of at most 40 characters.",
            "the agent \"Stand-in\": its id \"coder\" is a built-in specialist's.",
            "the agent painter is proposed twice",
            "the agent storyboard-artist exists already; propose only agents the project lacks",
            "the agent ghost-maker: It names ghost, which this project's kinds don't have.",
            "the agent clipper: It names shot.clip, which this project's kinds don't have.",
        ]
    );
    // An agent may make a piece of a kind proposed beside it, and agents
    // alone are something to propose.
    let mut film = movie();
    film.agents = vec![agent(
        ("frame-artist", "Frame artist"),
        "frame",
        Some("image"),
    )];
    assert_eq!(unit.service.structure_problems(&film), Vec::<String>::new());
    let alone = ProposeStructureArgs {
        summary: "s".into(),
        agents: vec![agent(("painter", "Painter"), "shot", frame)],
        ..ProposeStructureArgs::default()
    };
    assert_eq!(
        unit.service.structure_problems(&alone),
        Vec::<String>::new()
    );
    assert!(EMPTY_STRUCTURE.contains("agent"));
}

#[test]
fn the_question_lists_the_agents_and_says_accepting_has_them_designed() {
    let mut args = movie();
    args.agents = vec![agent(
        ("frame-artist", "Frame artist"),
        "frame",
        Some("image"),
    )];
    let question = structure_question(&StructureProposal { args: args.clone() }, "Film");
    assert!(
        question.prompt.contains(
            "\n- shot: notes\n\nAgents:\n- Frame artist: Draws it from its notes.\n\nItems:\n- \
             beat/the-date: The date\n\n"
        ),
        "{}",
        question.prompt
    );
    // Accepting is the one question: it says each agent is designed at
    // once and saved, so it never says nothing runs.
    assert!(
        question.prompt.ends_with(
            "Accepting makes the kinds, each with a panel of its own, has each agent designed \
             now and saved (an agent makes nothing until you ask it to) and saves the items \
             (empty, for you and the agents to fill). Nothing else runs until you ask."
        ),
        "{}",
        question.prompt
    );
    assert_eq!(
        question.options[0].description,
        "Make the kinds, design the agents and save the items."
    );
    args.kinds.clear();
    args.items.clear();
    assert_eq!(create_it(&args), "Design the agents.");
}

#[test]
fn accepting_a_structure_has_its_agents_designed_as_ones_the_user_accepted() {
    let unit = setting_up(CreatorMode::NewProject);
    let proposal = StructureProposal {
        args: ProposeStructureArgs {
            summary: "Shots, drawn.".into(),
            agents: vec![agent(("painter", "Painter"), "shot", Some("frame"))],
            ..ProposeStructureArgs::default()
        },
    };
    let question = structure_question(&proposal, "Story");
    unit.service
        .structure_accepted(&home(), "s", &question, proposal, "Create it");
    // The agent creator designs it, on a task of its own.
    let started = unit.rig.backend.wait_started(1);
    assert_eq!(started[0].title, "Design the Painter agent");
    assert_eq!(started[0].specialist, unit.service.catalog.agent_creator.id);
    // Accepting the structure accepted it: its design is saved with no
    // second question, whatever the user's autonomy would ask.
    assert!(unit.service.state().accepted_agents.contains("painter"));
    unit.events();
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
        result.starts_with("The agents painter are being designed now, each on a task of its own."),
        "{result}"
    );
    // One still being designed can't run yet, and the model is told so.
    assert!(
        result.contains("dispatch none of them in this turn"),
        "{result}"
    );
    assert!(
        result.ends_with("Nothing else was created or started."),
        "{result}"
    );
}
