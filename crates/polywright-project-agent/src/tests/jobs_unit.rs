//! Setting up through the jobs, called directly: what each step does when
//! something it needs is missing or fails, and what the jobs input says.

use std::path::PathBuf;

use polywright_backend::AgentCatalog;
use polywright_context::testing::Seed;
use polywright_core::clock::Timestamp;
use polywright_core::conversation::{ConversationKind, CreatorMode};
use polywright_core::creation::{CreationRecord, JOBS_TASK};
use polywright_core::jobs::{Jobs, Seen};
use polywright_core::project_map::{DomainFinding, ProjectMap};
use polywright_core::store::StateStore;
use polywright_core::task::{TaskDisposition, TaskRecord, TaskResult, TaskStatus};
use polywright_core::worker::{CreationProgress, CreationStep, StepState};
use polywright_core::{ConversationId, Event, TaskId};
use serde_json::json;

use super::kinds::{artist, with_story};
use super::routing::mine;
use super::support::*;
use crate::setup_flow::NO_JOBS;

#[test]
fn setup_graphs_pass_the_pinned_leviath_validator() {
    use leviath_runtime::spec::graph::RunGraph;
    use leviath_runtime::spec::issues::SpecPath;

    let catalog = polywright_agents::catalog();
    let panel_designer = catalog
        .specialist(polywright_agents::PANEL_DESIGNER_ID)
        .expect("the panel designer is registered")
        .clone();
    let coder = catalog
        .specialist(polywright_agents::CODER_ID)
        .expect("the coder is registered")
        .clone();
    for definition in [
        catalog.job_deriver,
        catalog.agent_creator,
        panel_designer,
        coder,
    ] {
        let graph: RunGraph = serde_json::from_value(definition.graph)
            .expect("Leviath reads the declared setup graph");
        let checked = graph.validate(&SpecPath::root().field("graph"));
        assert!(checked.is_ok(), "{}: {checked:?}", definition.id);
    }
}

fn home() -> ConversationId {
    ConversationId("conv_home".to_string())
}

/// A record set up through its jobs in `mode`, with `done` over and the
/// Project Agent's conversation `home`.
fn record(mode: CreatorMode, done: &[CreationStep]) -> CreationRecord {
    let mut record = CreationRecord {
        mode,
        jobs_first: true,
        agent: Some(home()),
        ..CreationRecord::default()
    };
    for step in done {
        record.progressed(CreationProgress {
            step: *step,
            state: StepState::Done,
            detail: None,
            retries: Vec::new(),
        });
    }
    record
}

/// `rig`'s service, setting up as `record` says, with its conversation
/// open.
fn unit(rig: Rig, record: Option<CreationRecord>) -> Unit {
    unit_with(rig, record, jobs_catalog())
}

/// [`unit`], with `catalog`.
fn unit_with(mut rig: Rig, record: Option<CreationRecord>, catalog: AgentCatalog) -> Unit {
    rig.catalog = catalog;
    let unit = rig.unit();
    if let Some(record) = record {
        unit.service.begin_record(record);
    }
    let fresh = unit.service.fresh(&home(), ConversationKind::ProjectAgent);
    unit.service.state().conversations.insert(home(), fresh);
    unit
}

/// [`unit`], with the panel designer in its catalog.
fn with_panel_designer(record: CreationRecord) -> Unit {
    let mut catalog = jobs_catalog();
    catalog.specialists.push(super::designer::designer());
    unit_with(Rig::new(Vec::new()), Some(record), catalog)
}

/// The news of each step among `events`, in order.
fn steps(events: &[Event]) -> Vec<(CreationStep, StepState)> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::CreationProgress(progress) => Some((progress.step, progress.state.clone())),
            _ => None,
        })
        .collect()
}

/// A task of setting up that ended with `status`, answering `summary`.
fn ended(id: &str, status: TaskStatus, summary: &str) -> TaskRecord {
    TaskRecord {
        id: TaskId(id.to_string()),
        conversation: Some(home()),
        specialist: "job-deriver".to_string(),
        title: "t".to_string(),
        instructions: String::new(),
        constraints: Vec::new(),
        workdir: PathBuf::new(),
        branch: None,
        base: None,
        created_at: Timestamp::now(),
        status,
        run_id: None,
        result: Some(TaskResult {
            summary: summary.to_string(),
            ..TaskResult::default()
        }),
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
        runs_as: None,
        inputs: Default::default(),
        refused: Default::default(),
        never_launched: false,
    }
}

#[test]
fn nothing_is_carried_on_without_a_jobs_first_record_under_way() {
    let unit = unit(Rig::new(Vec::new()), None);
    unit.service.advance_setup();
    let task = ended("x", TaskStatus::Succeeded, "");
    unit.service.setup_task_ended(&task);
    unit.service.setup_part_ended(JOBS_TASK, &task);
    let mut legacy = record(CreatorMode::NewProject, &[]);
    legacy.jobs_first = false;
    unit.service.begin_record(legacy);
    unit.service.advance_setup();
    unit.service.setup_part_ended(JOBS_TASK, &task);
    let mut over = record(CreatorMode::NewProject, &[]);
    over.finished = true;
    unit.service.begin_record(over);
    unit.service.advance_setup();
    // A task that plays no part is passed over.
    unit.service.setup_task_ended(&task);
    let mut homeless = record(CreatorMode::NewProject, &[]);
    homeless.agent = None;
    unit.service.begin_record(homeless);
    unit.service.advance_setup();
    assert!(steps(&unit.events()).is_empty());
}

#[test]
fn every_step_that_cannot_start_says_so_and_setting_up_still_ends() {
    let rig = Rig::new(Vec::new());
    rig.backend.fail.set("probe_down");
    let done = [CreationStep::SaveConfig, CreationStep::Scaffold];
    let unit = unit(rig, Some(record(CreatorMode::NewProject, &done)));
    unit.service.state().project_map = Some(ProjectMap {
        domains: vec![DomainFinding {
            domain: "game".to_string(),
            evidence: Vec::new(),
        }],
        ..ProjectMap::default()
    });
    unit.service.advance_setup();
    let link = &unit.link;
    let mut seen = Vec::new();
    polywright_testkit::wait_until("setting up to end", &mut || {
        seen.extend(link.drain());
        seen.iter()
            .any(|event| matches!(event, Event::CreationFinished { .. }))
    });
    let failed = |step| {
        steps(&seen)
            .into_iter()
            .any(|(known, state)| known == step && matches!(state, StepState::Failed(_)))
    };
    assert!(failed(CreationStep::Jobs));
    assert!(failed(CreationStep::Panels));
    assert!(steps(&seen).contains(&(CreationStep::GapReview, StepState::Skipped)));
}

#[test]
fn the_panels_wait_for_the_agents_and_the_last_one_s_end_starts_them() {
    use crate::setup_flow::AWAITING_AGENTS;
    use polywright_core::creation::AgentOutcome;
    // In the live run of 2026-11-11 the panel designer started before any
    // agent was saved, and every agent button it wrote was rejected.
    let done = [
        CreationStep::SaveConfig,
        CreationStep::Scaffold,
        CreationStep::Jobs,
    ];
    let ends = [
        AgentOutcome::Made,
        AgentOutcome::Failed("its design failed".to_string()),
    ];
    for end in ends {
        let mut designing = record(CreatorMode::NewProject, &done);
        let kept = setup_agent("Composer", AgentOutcome::Designing);
        designing.agents.insert("composer".to_string(), kept);
        let unit = with_panel_designer(designing);
        unit.service.advance_setup();
        // Carrying on again while it waits says nothing more.
        unit.service.advance_setup();
        assert_eq!(panels(&unit.events()), [StepState::Pending], "{end:?}");
        let kept = unit.service.creation_record().unwrap();
        let step = kept.step(CreationStep::Panels).unwrap();
        assert_eq!(step.detail.as_deref(), Some(AWAITING_AGENTS));
        // The last agent's end, made or not, starts the panel designer.
        unit.service.agent_came_out("composer", end.clone());
        let news = panels(&unit.events());
        assert_eq!(news, [StepState::Running], "{end:?}");
    }
    // With no agents in the proposal, the panels start at once.
    let unit = with_panel_designer(record(CreatorMode::NewProject, &done));
    unit.service.advance_setup();
    assert_eq!(panels(&unit.events()), [StepState::Running]);
}

/// The Panels step's news among `events`, in order.
fn panels(events: &[Event]) -> Vec<StepState> {
    steps(events)
        .into_iter()
        .filter(|(step, _)| *step == CreationStep::Panels)
        .map(|(_, state)| state)
        .collect()
}

/// An agent setting up keeps, by name and outcome.
fn setup_agent(
    name: &str,
    outcome: polywright_core::creation::AgentOutcome,
) -> polywright_core::creation::SetupAgent {
    polywright_core::creation::SetupAgent {
        name: name.to_string(),
        proposal: serde_json::Value::Null,
        outcome,
    }
}

#[test]
fn the_panels_wait_for_every_design_the_user_is_to_ok_and_the_last_ok_starts_them() {
    use polywright_core::creation::AgentOutcome;
    // A design waiting for the user's OK is no saved agent either: a
    // button naming it would be rejected.
    let done = [
        CreationStep::SaveConfig,
        CreationStep::Scaffold,
        CreationStep::Jobs,
    ];
    let mut awaiting = record(CreatorMode::NewProject, &done);
    let artist_id = artist().id;
    for (id, name) in [
        (artist_id.as_str(), "Storyboard artist"),
        ("coder", "Coder"),
    ] {
        let kept = setup_agent(name, AgentOutcome::AwaitingApproval);
        awaiting.agents.insert(id.to_string(), kept);
    }
    let unit = with_panel_designer(awaiting);
    unit.service.advance_setup();
    assert_eq!(panels(&unit.events()), [StepState::Pending], "no designer");
    // The first OK leaves one design waiting.
    unit.service.agent_came_out("coder", AgentOutcome::Made);
    assert!(panels(&unit.events()).is_empty(), "still waiting");
    // Accepting the last design saves it, and its creator's end starts the
    // panel designer.
    unit.rig.store.inner.save_specialist(&artist()).unwrap();
    let brief: polywright_backend::tools::ProposedAgent = serde_json::from_value(
        json!({"id": artist_id, "name": "Storyboard artist", "purpose": "p", "why": "w"}),
    )
    .unwrap();
    unit.service
        .starting_agent_ended(&brief, "Saved it.", false);
    assert_eq!(panels(&unit.events()), [StepState::Running]);
}

#[test]
fn panels_planned_straight_from_the_design_wait_for_the_agents_too() {
    use crate::generate::{Designer, Generation};
    use polywright_core::creation::AgentOutcome;
    let mut designing = record(CreatorMode::NewProject, &[CreationStep::Scaffold]);
    designing.jobs_first = false;
    let kept = setup_agent("Composer", AgentOutcome::Designing);
    designing.agents.insert("composer".to_string(), kept);
    let mut catalog = catalog();
    catalog.specialists.push(super::designer::designer());
    let unit = unit_with(Rig::new(Vec::new()), Some(designing), catalog);
    let waiting = Generation {
        designer: Designer::Waiting("panels".to_string()),
    };
    let generation = |unit: &Unit| {
        let mut state = unit.service.state();
        let known = state.conversations.get_mut(&home()).unwrap();
        known.generation.clone()
    };
    unit.service
        .state()
        .conversations
        .get_mut(&home())
        .unwrap()
        .generation = Some(waiting.clone());
    unit.service.start_designer(&home());
    assert_eq!(panels(&unit.events()), [StepState::Pending]);
    assert_eq!(generation(&unit), Some(waiting), "it keeps waiting");
    // The last agent's end starts it.
    unit.service.agent_came_out("composer", AgentOutcome::Made);
    assert_eq!(panels(&unit.events()), [StepState::Running]);
    // Held back, a designer that doesn't wait says nothing.
    let mut held = record(CreatorMode::NewProject, &[CreationStep::Scaffold]);
    held.jobs_first = false;
    let kept = setup_agent("Composer", AgentOutcome::Designing);
    held.agents.insert("composer".to_string(), kept);
    unit.service.begin_record(held);
    unit.service.start_designer(&home());
    assert!(panels(&unit.events()).is_empty());
}

#[test]
fn jobs_that_do_not_read_well_are_kept_with_what_is_wrong() {
    let rig = Rig::new(Vec::new());
    rig.store.fail.set("save_jobs");
    let mut deriving = record(CreatorMode::ExistingProject, &[]);
    deriving
        .tasks
        .insert(JOBS_TASK.to_string(), TaskId("j".to_string()));
    let unit = unit(rig, Some(deriving));
    let jobs = json!({"jobs": [
        {"id": "a", "title": "A", "frequency": "daily", "need": "panel", "kinds": ["note"]},
        {"id": "a", "title": "A", "frequency": "daily", "need": "agent"}
    ]});
    let task = ended("j", TaskStatus::Succeeded, &jobs.to_string());
    unit.service.setup_part_ended(JOBS_TASK, &task);
    let news = steps(&unit.events());
    assert_eq!(news[0], (CreationStep::Jobs, StepState::Done));
    let record = unit.service.creation_record().unwrap();
    let detail = record.step(CreationStep::Jobs).unwrap().detail.clone();
    assert_eq!(
        detail.as_deref(),
        Some("2 jobs, 1 need panels (Two jobs are called \"a\".)")
    );
    // Kept nowhere: saving failed, and said so.
    assert_eq!(unit.rig.store.inner.load_jobs().unwrap(), None);
}

#[test]
fn the_jobs_input_lists_the_real_items_with_their_parts() {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    rig.store.inner.save_jobs(&Jobs::default()).unwrap();
    let unit = unit(rig, None);
    let input = unit.service.jobs_input().unwrap();
    assert!(input.contains("- character/mira (parts: sheet)"), "{input}");
    unit.rig.store.fail.set("save_jobs");
    let covers = std::collections::BTreeMap::from([("p".to_string(), vec!["j".to_string()])]);
    unit.service.note_covers(&covers);
    assert_eq!(
        unit.rig.store.inner.load_jobs().unwrap(),
        Some(Jobs::default())
    );
}

#[test]
fn the_jobs_input_says_which_of_an_item_s_values_the_code_reads() {
    // Live run 6's playtest tuned a speed and a hop the code kept constants
    // of its own for: the designer is told which values the code reads.
    let rig = Rig::new(Vec::new());
    let character: polywright_core::kind::KindDef = toml::from_str(
        r#"
id = "character"
name = "Character"
[fields]
type = "object"
[fields.properties.title]
type = "string"
[fields.properties.move_speed]
type = "number"
[fields.properties.hop_strength]
type = "number"
"#,
    )
    .unwrap();
    rig.store.inner.save_kind(&character).unwrap();
    let frog = polywright_core::item::ItemRecord::new(
        polywright_core::kind::KindId::new("character").unwrap(),
        polywright_core::ItemId("frog".to_string()),
    );
    rig.store.inner.save_item(&frog).unwrap();
    rig.store.inner.save_jobs(&Jobs::default()).unwrap();
    let root = rig.project.root.clone();
    let unit = unit(rig, None);
    // The project's code reads neither yet.
    let input = unit.service.jobs_input().unwrap();
    let neither = "- character/frog (values no code reads, so tune none: hop_strength, move_speed)";
    assert!(input.ends_with(neither), "{input}");
    // Code that only names a field, as live run 7's did while parsing
    // PolyWright's records, doesn't read it.
    std::fs::write(
        root.join("player.gd"),
        "var speed = fields[\"move_speed\"]\n",
    )
    .unwrap();
    let input = unit.service.jobs_input().unwrap();
    assert!(input.ends_with(neither), "{input}");
    // Bound to a constant the code defines once, it is read.
    std::fs::write(
        root.join("player.gd"),
        "const MOVE_SPEED = 90 # polywright: character/frog.move_speed\n",
    )
    .unwrap();
    let mut bound = frog.clone();
    bound
        .constants
        .push(polywright_context::bound::ConstantBinding {
            field: "move_speed".into(),
            path: panel_spec::path::ProjectPath::new("player.gd").unwrap(),
            name: "MOVE_SPEED".into(),
        });
    unit.rig.store.inner.save_item(&bound).unwrap();
    let input = unit.service.jobs_input().unwrap();
    assert!(
        input.contains(
            "- character/frog (values the code reads: move_speed; values no code reads, so \
             tune none: hop_strength)"
        ),
        "{input}"
    );
    let unread = unit.service.subjects().unread;
    assert_eq!(
        unread["character"].iter().collect::<Vec<_>>(),
        ["hop_strength"]
    );
    // Kinds that can't be read tune nothing.
    unit.rig.store.fail.set("load_kinds");
    assert!(unit.service.tunable_fields().is_empty());
}

#[test]
fn updating_the_panels_says_why_when_it_can_t() {
    let rig = Rig::new(Vec::new());
    let unit = unit(rig, None);
    // Nobody to ask: no conversation is open.
    unit.rig.store.inner.save_jobs(&Jobs::default()).unwrap();
    unit.rig
        .store
        .inner
        .save_specialist(&mine("sfx", Vec::new(), false))
        .unwrap();
    unit.service.offer_panel_update();
    // Asked where it isn't the Project Agent's conversation.
    let creator = ConversationId("conv_creator".to_string());
    let interview = unit
        .service
        .fresh(&creator, ConversationKind::Creator(CreatorMode::NewProject));
    unit.service
        .state()
        .conversations
        .insert(creator.clone(), interview);
    unit.service.state().current = Some(creator);
    unit.service.offer_panel_update();
    assert!(unit.service.panel_offer.lock().unwrap().asked.is_none());
    // A refresh whose answer isn't jobs, or whose designer can't start.
    unit.service
        .jobs_refreshed(&ended("r", TaskStatus::Succeeded, "no"));
    unit.rig.store.fail.set("save_jobs");
    let jobs = json!({"jobs": [{"id": "a", "title": "A", "frequency": "daily", "need": "panel"}]});
    unit.service
        .jobs_refreshed(&ended("r", TaskStatus::Succeeded, &jobs.to_string()));
    // Its designer's end, with nothing uncovered, says nothing.
    let designer = TaskId("d".to_string());
    unit.service.panel_offer.lock().unwrap().designer = Some(designer.clone());
    let mut finished = ended("d", TaskStatus::Succeeded, "");
    finished.id = designer;
    unit.rig.store.fail.clear("save_jobs");
    unit.rig.store.inner.save_jobs(&Jobs::default()).unwrap();
    unit.rig.store.inner.remove_specialist("sfx").unwrap();
    unit.service.refresh_finished(&finished);
    let notices: Vec<String> = unit
        .events()
        .into_iter()
        .filter_map(|event| match event {
            Event::Notice { text, .. } => Some(text),
            _ => None,
        })
        .collect();
    assert!(
        notices
            .iter()
            .any(|text| text.contains("didn't hand back the project's jobs")),
        "{notices:?}"
    );
    assert!(
        notices
            .iter()
            .any(|text| text.starts_with("The panels couldn't be updated: ")),
        "{notices:?}"
    );
    let _ = Seen::default();
}

#[test]
fn a_panel_update_that_can_t_start_or_be_kept_says_so() {
    let rig = Rig::new(Vec::new());
    rig.backend.fail.set("probe_down");
    rig.store.fail.set("save_jobs");
    let unit = unit(rig, None);
    let question = crate::gaps::offer_question(&["the agent sfx".to_string()]);
    unit.service.panel_offer_answered(
        &home(),
        &question,
        &polywright_core::conversation::Answer::Option(0),
        "Update the panels",
    );
    let warned = unit.events().into_iter().any(|event| {
        matches!(event, Event::Notice { text, .. } if text.starts_with("The panels couldn't be updated"))
    });
    assert!(warned);
}

/// Live run 8's pond: a tile sheet of seven named tiles, and a level that
/// links to it, whose 16x4 map no agent makes.
fn pond() -> Rig {
    let rig = Rig::new(Vec::new());
    for text in [
        r#"
id = "tile-set"
name = "Tile Set"
[[parts]]
name = "tiles"
accepts = ["image/*"]
contract = "tile_sheet@1"
spec = { tile_size = 16 }
[layout]
folder = "art/tiles"
"#,
        r#"
id = "level"
name = "Level"
[fields.properties.fly_count]
type = "integer"
format = "unit:flies"
[[parts]]
name = "map"
accepts = ["application/json"]
description = "Tile map layout for this level."
contract = "tile_map@1"
spec = { width = 16, height = 4, tileset = "tileset", entities = [{ name = "fly" }] }
[[refs]]
name = "tileset"
kind = "tile-set"
[layout]
folder = "levels"
"#,
    ] {
        let kind: polywright_core::kind::KindDef = toml::from_str(text).unwrap();
        rig.store.inner.save_kind(&kind).unwrap();
    }
    let names = [
        "grass-top",
        "dirt-fill",
        "stone-block",
        "water-surface",
        "water-fill",
        "lily-pad",
        "sandy-shore",
    ];
    let mut tiles = super::kinds::item("tile-set/pond");
    let spec: Vec<serde_json::Value> = names
        .iter()
        .map(|name| json!({"name": name, "shape": "fill"}))
        .collect();
    tiles.fields.insert("tiles".to_string(), json!(spec));
    let mut png = Vec::new();
    image::RgbaImage::new(112, 16)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    tiles.parts.push(super::kinds::part(
        "tiles",
        "art/tiles/pond-tiles.png",
        "image/png",
        &png,
    ));
    rig.store.inner.save_item(&tiles).unwrap();
    let mut level = super::kinds::item("level/one");
    level.fields.insert(
        "description".to_string(),
        json!("Frog starts col 1; platforms cols 3-4, 11-12; goal col 15."),
    );
    level.fields.insert("fly_count".to_string(), json!(3));
    level
        .refs
        .push(super::kinds::link("tileset", "tile-set/pond"));
    rig.store.inner.save_item(&level).unwrap();
    rig
}

#[test]
fn a_layout_naming_tiles_its_set_hasnt_or_wider_than_planned_is_a_gap() {
    let rig = pond();
    let root = rig.project.root.clone();
    let unit = unit(rig, None);
    assert!(unit.service.layout_gaps().is_empty(), "no map yet");
    let mut level = unit
        .service
        .store
        .load_item(&polywright_core::item::ItemKey::parse("level/one").unwrap())
        .unwrap()
        .unwrap();
    let mut grid = vec![vec![serde_json::Value::Null; 16]; 4];
    grid[3][2] = json!("grass (solid)");
    let map = json!({"width": 16, "height": 4, "tileset": "pond", "grid": grid, "entities": [
        {"kind": "fly", "x": 40, "y": 0}]});
    let bytes = serde_json::to_vec(&map).unwrap();
    std::fs::create_dir_all(root.join("levels")).unwrap();
    std::fs::write(root.join("levels/one-map.json"), &bytes).unwrap();
    level.parts.push(super::kinds::part(
        "map",
        "levels/one-map.json",
        "application/json",
        &bytes,
    ));
    unit.service.store.save_item(&level).unwrap();
    let gaps = unit.service.layout_gaps();
    assert_eq!(gaps.len(), 1, "{gaps:?}");
    let lines: Vec<&str> = gaps[0].lines().collect();
    assert!(
        lines[0].starts_with(
            "level/one's map at /grid/3/2: expected null or one of the tile set's tiles \
             (grass-top, dirt-fill,"
        ),
        "{gaps:?}"
    );
    assert!(lines[1].starts_with("level/one's map at /entities/0: expected a cell inside"));
    // The gap review says them.
    let subjects = unit.service.subjects();
    assert_eq!(subjects.layouts, gaps);
    let lines = crate::gaps::gaps(&subjects, &[], &std::collections::BTreeMap::new());
    assert!(
        lines.iter().any(|line| line.contains("/grid/3/2")),
        "{lines:?}"
    );
    // A map that isn't JSON says so; no kinds, no gaps.
    std::fs::write(root.join("levels/one-map.json"), "not json").unwrap();
    assert!(unit.service.layout_gaps()[0].contains("found it isn't JSON"));
    unit.rig.store.fail.set("load_kinds");
    assert!(unit.service.layout_gaps().is_empty());
}

#[test]
fn a_running_deriver_is_waited_for_and_an_answer_that_is_no_jobs_fails_the_step() {
    let mut deriving = record(
        CreatorMode::NewProject,
        &[CreationStep::SaveConfig, CreationStep::Scaffold],
    );
    deriving
        .tasks
        .insert(JOBS_TASK.to_string(), TaskId("j".to_string()));
    let unit = unit(Rig::new(Vec::new()), Some(deriving));
    unit.service.advance_setup();
    assert!(steps(&unit.events()).is_empty(), "it waits");
    unit.service
        .setup_part_ended(JOBS_TASK, &ended("j", TaskStatus::Succeeded, "no"));
    let news = steps(&unit.events());
    assert!(
        news.iter().any(|(step, state)| {
            *step == CreationStep::Jobs && matches!(state, StepState::Failed(why) if why == NO_JOBS)
        }),
        "{news:?}"
    );
}

#[test]
fn setting_up_ends_saying_what_it_made() {
    // Before anything is made, each says none.
    let empty = unit(Rig::new(Vec::new()), None);
    assert_eq!(
        empty.service.setup_made(),
        ["Agents: none", "Panels: none", "Open requests: none"]
    );
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    rig.store.inner.save_specialist(&artist()).unwrap();
    let board = polywright_core::panel::PanelFile {
        id: "board".to_string(),
        title: "Board".to_string(),
        description: String::new(),
        doc: json!({"pipeui": {}}),
    };
    let committed = polywright_core::panel::PanelStorage::Committed;
    polywright_core::panel::write_panel(&rig.project.root, committed, &board).unwrap();
    let unit = unit(rig, None);
    unit.service.state().failed_agents.insert(
        "drafter".to_string(),
        ("Drafter".to_string(), "its design failed".to_string()),
    );
    unit.service.state().capabilities.insert(
        polywright_core::CapabilityRequestId("cap_1".to_string()),
        crate::capabilities::Request {
            for_what: "Composer".to_string(),
            needs: vec![polywright_core::capability::ContentNeed {
                mime: "audio/wav".to_string(),
                direction: polywright_core::capability::Direction::Write,
                why: String::new(),
                purpose: Some("music".to_string()),
            }],
            status: polywright_core::capability::CapabilityStatus::Unknown,
            conversation: home(),
            held: None,
            script: None,
            approved: None,
            signing_in: false,
            found: None,
        },
    );
    let made = unit.service.setup_made();
    assert_eq!(made.len(), 4, "{made:?}");
    assert_eq!(made[0], "Agents: Storyboard artist");
    assert_eq!(made[1], "Agents not set up: Drafter (its design failed)");
    assert_eq!(made[2], "Panels: Board");
    assert!(
        made[3].starts_with("Open requests: Composer needs a model that can write audio/wav"),
        "{made:?}"
    );
}

/// A job that needs a panel and runs `command`.
fn runs(id: &str, command: &str) -> polywright_core::jobs::Job {
    polywright_core::jobs::Job {
        id: id.to_string(),
        title: format!("Title of {id}"),
        commands: vec![command.to_string()],
        ..polywright_core::jobs::Job::default()
    }
}

#[test]
fn working_the_jobs_out_again_keeps_their_ids_and_reports_only_a_new_job() {
    // Issue #358: the jobs came back named differently and what covered
    // them pointed at nothing, so seven jobs were reported as having no
    // panel.
    let unit = unit(Rig::new(Vec::new()), None);
    let old = Jobs {
        jobs: vec![runs("run", "make run"), runs("check", "make check")],
        covers: [
            ("runner".to_string(), vec!["run".to_string()]),
            ("checker".to_string(), vec!["check".to_string()]),
            ("gone".to_string(), vec!["dropped".to_string()]),
        ]
        .into(),
        ..Jobs::default()
    };
    unit.rig.store.inner.save_jobs(&old).unwrap();
    let derived = json!({"jobs": [
        runs("play", "make run"),
        runs("run-the-checks", "make check"),
        runs("fresh", "make fresh"),
    ]});
    unit.service
        .jobs_refreshed(&ended("r", TaskStatus::Succeeded, &derived.to_string()));
    let kept = unit.rig.store.inner.load_jobs().unwrap().unwrap();
    let ids: Vec<&str> = kept.jobs.iter().map(|job| job.id.as_str()).collect();
    assert_eq!(ids, ["run", "check", "fresh"]);
    assert_eq!(
        kept.covers.keys().map(String::as_str).collect::<Vec<_>>(),
        ["checker", "runner"]
    );
    let uncovered: Vec<String> = unit
        .service
        .panel_gaps()
        .into_iter()
        .filter(|line| line.contains("needs a panel and has none"))
        .collect();
    assert_eq!(uncovered, ["The job fresh needs a panel and has none."]);
}

#[test]
fn a_job_back_under_the_id_its_panel_covers_is_not_reported_as_uncovered() {
    // The fault of #358 had already renamed the job; the deriver now names
    // it as it first did, and the panel's cover still holds.
    let unit = unit(Rig::new(Vec::new()), None);
    let old = Jobs {
        jobs: vec![runs("play-and-files", "make run")],
        covers: [("runner".to_string(), vec!["run-game".to_string()])].into(),
        ..Jobs::default()
    };
    unit.rig.store.inner.save_jobs(&old).unwrap();
    let derived = json!({"jobs": [runs("run-game", "make run")]});
    unit.service
        .jobs_refreshed(&ended("r", TaskStatus::Succeeded, &derived.to_string()));
    let kept = unit.rig.store.inner.load_jobs().unwrap().unwrap();
    assert_eq!(kept.jobs[0].id, "run-game");
    assert_eq!(kept.covers, old.covers);
    let uncovered = unit
        .service
        .panel_gaps()
        .into_iter()
        .filter(|line| line.contains("needs a panel and has none"))
        .count();
    assert_eq!(uncovered, 0);
}

#[test]
fn only_working_the_jobs_out_again_is_told_the_jobs_there_are() {
    let unit = unit(Rig::new(Vec::new()), None);
    let old = Jobs {
        jobs: vec![runs("run", "make run")],
        covers: [("runner".to_string(), vec!["run".to_string()])].into(),
        ..Jobs::default()
    };
    unit.rig.store.inner.save_jobs(&old).unwrap();
    let question = crate::gaps::offer_question(&["the agent sfx".to_string()]);
    let yes = polywright_core::conversation::Answer::Option(0);
    unit.service
        .panel_offer_answered(&home(), &question, &yes, "Update the panels");
    let asked = unit.rig.backend.wait_started(1);
    let told = super::jobs_first::context(&asked[0], "current_jobs");
    assert!(told.contains("- run ("), "{told}");
    assert!(told.contains("Commands: make run."), "{told}");
    assert!(told.ends_with("Panel runner covers: run."), "{told}");
    // Without jobs there are none to tell.
    let bare = super::support::Rig::new(Vec::new());
    let bare = unit_with(bare, None, jobs_catalog());
    bare.service
        .panel_offer_answered(&home(), &question, &yes, "Update the panels");
    let asked = bare.rig.backend.wait_started(1);
    assert!(
        asked[0]
            .context
            .iter()
            .all(|(name, _)| name != "current_jobs")
    );
}

#[test]
fn a_proposal_s_timed_parts_are_held_to_the_models_ceilings() {
    // A track of a minute, with no model measured: the kind's spec is
    // checked against the ceilings the models were seen to make.
    let unit = unit(Rig::new(Vec::new()), None);
    let args: polywright_backend::tools::ProposeProjectArgs = serde_json::from_value(json!({
        "name": "Slimes", "description": "A game.", "kind": "game", "rationale": "r",
        "kinds": [{"id": "track", "name": "Track",
                   "parts": [{"name": "music", "accepts": "audio/*", "contract": "audio@1",
                              "spec": {"seconds": 60, "loop": true}}],
                   "folder": "music"}]
    }))
    .unwrap();
    let problems = unit.service.proposal_problems(&args);
    assert!(problems.is_empty(), "{problems:?}");
}
