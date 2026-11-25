//! Spec-first dispatch, offline: live run 2026-11-10's Draw sheet on a
//! tile set with no tiles plans them, saves them on the item and draws the
//! sheet; an answer that breaks the spec is sent back once, then reported;
//! a problem the item can't plan is refused in words that say what to do.

use panel_spec::contract::Contract;
use panel_spec::slice::Actor;
use polywright_backend::TurnItem;
use polywright_backend::tools::DISPATCH_SPECIALIST;
use polywright_context::testing::Seed;
use polywright_core::capability::ModelInfo;
use polywright_core::clock::Timestamp;
use polywright_core::conversation::{MessageContent, NoticeTone};
use polywright_core::decision::AutonomyLevel;
use polywright_core::kind::{KindDef, KindRef};
use polywright_core::panel::PanelStorage;
use polywright_core::settings::UserSettings;
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::store::{ItemStore, StateStore};
use polywright_core::task::{TaskRecord, TaskStatus};
use polywright_core::worker::{Event, InvokeAsk, PanelCommand, PanelEvent, with_details};
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use polywright_testkit::wait_until;
use serde_json::json;

use super::answer::{Checked, parse, said};
use super::ended::report_text;
use super::graph::{MAX_ITERATIONS, STAGE, build, schema_of};
use super::*;
use crate::mend::RepairDiff;
use crate::panel_host::Dispatched;
use crate::panel_host::tests::wait_for;
use crate::pieces::tests::sprite_artist;
use crate::tasks::Caller;
use crate::tests::animation::animator;
use crate::tests::following::{finish, record};
use crate::tests::kinds::*;
use crate::tests::support::*;

/// Live run 2026-11-10's tile set: a sheet of 16 pixel pixel-art tiles,
/// eight to a row, whose tiles each item names.
const TILESET: &str = r#"
id = "tileset"
name = "Tile Set"
description = "Square tiles a level is built from"
fields = { type = "object", properties = { theme = { type = "string" } } }
[[parts]]
name = "sheet"
accepts = ["image/png"]
contract = "tile_sheet@1"
spec = { tile_size = 16, columns = 8, pixel_art = true }
[layout]
folder = "art/tilesets"
file = "{id}-{slot}.{ext}"
"#;

/// A dancer whose sprite's frames are 4x4, idling unless an item names
/// its own states.
const DANCER: &str = r#"
id = "dancer"
name = "Dancer"
[[parts]]
name = "sprite"
accepts = ["image/*"]
contract = "sprite_animation@1"
spec = { frame_size = "4x4", pixel_art = true, states = [{ name = "idle", frames = 2 }] }
[layout]
folder = "art/dancers"
file = "{id}/{slot}.{ext}"
"#;

fn tileset() -> KindDef {
    toml::from_str(TILESET).unwrap()
}

/// The user's Forest Temple: a theme, and no tiles.
fn temple() -> ItemRecord {
    let mut set = item("tileset/forest-temple");
    set.fields
        .insert("theme".to_owned(), json!("mossy temple ruins"));
    set.fields.insert("name".to_owned(), json!("Forest Temple"));
    set
}

/// The tile artist: live run 6's Sprite Artist's design, making tile sets'
/// sheets.
fn tile_artist() -> ProjectSpecialist {
    ProjectSpecialist {
        id: "tile-artist".to_owned(),
        produces: vec![KindRef {
            kind: kind("tileset"),
            slot: Some("sheet".to_owned()),
        }],
        ..sprite_artist()
    }
}

/// Meta's image model, as Leviath's catalog lists it.
fn muse_image() -> ModelInfo {
    ModelInfo {
        model: "muse-image-1.0".to_string(),
        provider: "meta".to_string(),
        ..brush()
    }
}

/// Three tiles, as a plan answers them.
fn three_tiles() -> serde_json::Value {
    json!([
        {"name": "moss-floor", "shape": "fill", "look": "mossy flagstones"},
        {"name": "vine", "shape": "subject", "look": "a hanging vine"},
        {"name": "pillar", "shape": "subject"},
    ])
}

/// What the run of `request` was sent as `name`.
fn sent(request: &polywright_backend::TaskRequest, name: &str) -> Option<String> {
    let found = request.context.iter().find(|(input, _)| input == name);
    found.map(|(_, text)| text.clone())
}

/// The names of `graph`'s stages.
fn stages(graph: &serde_json::Value) -> Vec<String> {
    let all = graph["stages"].as_array().unwrap();
    all.iter()
        .map(|stage| stage["name"].as_str().unwrap().to_owned())
        .collect()
}

/// The Project Agent dispatching the tile artist on the Forest Temple's
/// sheet, started; with a turn scripted for a report when `reported`.
fn drawing(reported: bool) -> (Harness, TaskId) {
    let args = json!({
        "specialist": "tile-artist",
        "title": "Draw the sheet",
        "task": "Draw the Forest Temple's tiles",
        "target": "tileset/forest-temple",
        "slot": "sheet",
    });
    let mut steps = vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
        reply("Started."),
    ];
    if reported {
        steps.push(reply("I'll ask what tiles they want."));
    }
    let rig = Rig::new(steps)
        .settings(UserSettings {
            autonomy: AutonomyLevel::Autonomous,
            ..UserSettings::default()
        })
        .with_lander();
    rig.store.inner.save_kind(&tileset()).unwrap();
    rig.store.inner.save_item(&temple()).unwrap();
    rig.store.inner.save_specialist(&tile_artist()).unwrap();
    rig.backend.inner.on_models(Ok(vec![muse(), muse_image()]));
    std::fs::create_dir_all(rig.project.root.join(".polywright")).unwrap();
    std::fs::write(rig.project.root.join(".polywright/project.toml"), "").unwrap();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Draw the forest temple's sheet");
    let task = h.task_started();
    (h, task)
}

/// The Forest Temple as the store has it now.
fn saved(h: &Harness) -> ItemRecord {
    let key = key("tileset/forest-temple");
    ItemStore::load_item(&h.rig.store.inner, &key)
        .unwrap()
        .unwrap()
}

/// The report notice posted in the conversation, and the turn the
/// Project Agent is given on it.
fn reported(h: &mut Harness) -> (String, String) {
    let report = h.message("the report", &|content| {
        matches!(content, MessageContent::Notice { tone: NoticeTone::Warning, text }
            if text.starts_with("tileset/forest-temple's sheet wasn't made"))
    });
    let MessageContent::Notice { text, .. } = report.content else {
        unreachable!();
    };
    let requests = h.requests(3);
    let last = requests[2].history.last().unwrap().clone();
    let TurnItem::User { text: given, .. } = last else {
        unreachable!("{last:?}");
    };
    (text, given)
}

#[test]
fn live_run_2026_11_10_a_tile_set_with_no_tiles_plans_them_then_draws_its_sheet() {
    let (mut h, plan) = drawing(false);
    let request = h.rig.backend.wait_started(1)[0].clone();
    // One piece of work in two steps: the plan's title says both.
    assert_eq!(
        request.title,
        "Plan Forest Temple's tiles, then draw its sheet"
    );
    assert_eq!(stages(&request.graph), [STAGE]);
    let stage = &request.graph["stages"][0];
    assert_eq!(stage["tools"], json!(["submit_output"]));
    assert_eq!(stage["max_iterations"], json!(MAX_ITERATIONS));
    assert_eq!(stage["output"]["format"], "json");
    let schema = &stage["output"]["schema"];
    assert_eq!(schema["required"], json!(["tiles"]));
    let asked: Vec<&String> = schema["properties"].as_object().unwrap().keys().collect();
    assert_eq!(asked, ["tiles"], "exactly the missing values");
    assert_eq!(
        schema["properties"]["tiles"]["description"],
        "The tiles, in sheet order: each a name, its shape and its look."
    );
    // Leviath is sent no mark of PolyWright's own, and no model by
    // provider.
    assert!(stage.get(crate::context_mcp::OWN_TOOLS).is_none());
    // It is told the item, the part and what it lacks, and what the user
    // asked; never the part's scope, which its own run reads.
    let spec = sent(&request, SPEC).unwrap();
    for said in [
        "The item: tileset/forest-temple; fields {\"name\":\"Forest Temple\",\"theme\":\"mossy temple ruins\"}",
        "It is a Tile Set: Square tiles a level is built from.",
        "Its sheet part holds to tile_sheet@1:",
        "What the kind gives its spec: columns 8, pixel_art true, tile_size 16.",
        "- tiles (the field tiles): The tiles, in sheet order",
        "at /tiles: expected its tiles, found nothing",
    ] {
        assert!(spec.contains(said), "{said}:\n{spec}");
    }
    assert!(!spec.contains("Your last answer"), "{spec}");
    assert_eq!(sent(&request, crate::feed::SCOPE), None);
    assert_eq!(request.instructions, "Draw the Forest Temple's tiles");
    let before = saved(&h);
    // The plan answers; its tiles are saved on the item by the agent.
    let answer = json!({"tiles": three_tiles()}).to_string();
    finish(&h, &plan, TaskStatus::Succeeded, &answer);
    let drawn = h.task_started();
    let request = h.rig.backend.wait_started(2)[1].clone();
    assert_eq!(request.title, "Draw the sheet");
    assert_eq!(
        stages(&request.graph),
        [
            "plan", "draw_1", "keep_1", "load_2", "draw_2", "keep_2", "load_3", "draw_3", "keep_3",
            "report"
        ],
        "the sheet drawn a tile a piece, from the saved tiles"
    );
    // PolyWright's own inputs are given once, never again on top of the
    // ones the dispatch was first given.
    let given = request
        .context
        .iter()
        .filter(|(name, _)| name == crate::tasks::AUTONOMY);
    assert_eq!(given.count(), 1);
    let pieces = sent(&request, crate::pieces::PIECES).unwrap();
    assert!(pieces.contains("vine"), "{pieces}");
    let after = saved(&h);
    assert_eq!(after.fields["tiles"], three_tiles());
    assert_eq!(after.fields["theme"], "mossy temple ruins");
    assert!(after.version > before.version, "one version on");
    let by = after.provenance.unwrap().modified_by.unwrap();
    assert_eq!(
        by,
        Actor::Agent {
            id: "tile-artist".to_owned(),
            run: Some(plan.0.clone()),
        }
    );
    let planned = record(&h, &plan);
    assert_eq!(planned.status, TaskStatus::Succeeded);
    assert_eq!(
        planned.result.unwrap().summary,
        "Planned tileset/forest-temple's tiles and saved them on it: 3 tiles (moss-floor, \
         vine, pillar). Next: Draw the sheet."
    );
    // The plan is done with; the dispatch it stood in for runs on its own.
    assert_eq!(h.rig.backend.started().len(), 2);
    assert!(
        h.rig
            .store
            .inner
            .load_tasks()
            .unwrap()
            .iter()
            .any(|t| t.id == drawn)
    );
    // The plan is let go only once what follows has started, on the plan's
    // own thread, so it is waited for rather than read at once (it raced
    // under a loaded coverage run).
    let file = h.rig.project.root.join(".polywright").join(PLANS_FILE);
    let left =
        || -> serde_json::Value { serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap() };
    wait_until("the plan to be let go", &mut || left() == json!({}));
    h.stop();
}

#[test]
fn an_answer_that_breaks_the_spec_is_sent_back_once_then_reported_in_full() {
    let (mut h, plan) = drawing(true);
    // Two tiles of one name hold to the schema, not to the contract.
    let twice = json!({"tiles": [
        {"name": "moss", "shape": "fill"}, {"name": "moss", "shape": "fill"},
    ]});
    finish(&h, &plan, TaskStatus::Succeeded, &twice.to_string());
    let again = h.task_started();
    let request = h.rig.backend.wait_started(2)[1].clone();
    assert_eq!(
        request.title,
        "Plan Forest Temple's tiles, then draw its sheet"
    );
    let spec = sent(&request, SPEC).unwrap();
    assert!(spec.contains("Your last answer was refused."), "{spec}");
    assert!(spec.contains("\"check\": \"/tiles/1/name\""), "{spec}");
    let first = record(&h, &plan);
    let TaskStatus::Failed { message } = first.status else {
        unreachable!("{:?}", first.status);
    };
    assert!(
        message.starts_with("The planned tiles didn't hold"),
        "{message}"
    );
    // The second answers in words: planning stops, and whoever asked
    // hears why, in full; nothing more is sent.
    finish(
        &h,
        &again,
        TaskStatus::Succeeded,
        "I'd rather ask the user.",
    );
    let (text, given) = reported(&mut h);
    assert!(
        text.starts_with(
            "tileset/forest-temple's sheet wasn't made: tile-artist was to plan the item's \
             tiles first, and 2 answers broke the spec, so planning stopped."
        ),
        "{text}"
    );
    for said in [
        "What was asked:\nDraw the Forest Temple's tiles",
        &format!("The first answer ({}) broke:", plan.0),
        &format!("Answer 2 ({}) broke:", again.0),
        "- /tiles/1/name: expected a name no other tile has",
        "Nothing more is sent for it.",
    ] {
        assert!(text.contains(said), "{said}:\n{text}");
    }
    assert!(given.starts_with(ended::REPORT_LEAD), "{given}");
    h.sync();
    assert_eq!(h.rig.backend.started().len(), 2, "no third plan");
    assert!(!saved(&h).fields.contains_key("tiles"));
    h.stop();
}

#[test]
fn a_plan_the_user_stops_starts_nothing_and_one_that_fails_is_reported() {
    let (mut h, plan) = drawing(false);
    finish(&h, &plan, TaskStatus::Cancelled, "");
    h.sync();
    wait_until("the plan to end", &mut || {
        record(&h, &plan).status == TaskStatus::Cancelled
    });
    h.sync();
    assert_eq!(h.rig.backend.started().len(), 1);
    h.stop();

    let (mut h, plan) = drawing(true);
    let failed = TaskStatus::Failed {
        message: "the model refused".to_owned(),
    };
    finish(&h, &plan, failed, "");
    let (text, _) = reported(&mut h);
    assert!(
        text.contains("and the plan ended without an answer (failed: the model refused)."),
        "{text}"
    );
    h.stop();
}

#[test]
fn an_answer_that_cannot_be_saved_or_a_dispatch_that_cannot_start_is_reported() {
    // The item can't be written when the answer comes.
    let (mut h, plan) = drawing(true);
    h.rig.store.fail.set("save_item");
    let answer = json!({"tiles": three_tiles()}).to_string();
    finish(&h, &plan, TaskStatus::Succeeded, &answer);
    let (text, _) = reported(&mut h);
    assert!(
        text.contains(
            "its answer couldn't be saved: PolyWright couldn't save tileset/forest-temple's"
        ),
        "{text}"
    );
    h.rig.store.fail.clear("save_item");
    let first = record(&h, &plan);
    assert!(matches!(first.status, TaskStatus::Failed { .. }));
    h.stop();

    // The agent is gone when the plan ends: its values are saved, and
    // the part can't be drawn.
    let (mut h, plan) = drawing(true);
    h.rig.store.inner.remove_specialist("tile-artist").unwrap();
    finish(&h, &plan, TaskStatus::Succeeded, &answer);
    let (text, _) = reported(&mut h);
    assert!(
        text.contains("but making its sheet couldn't start: there is no agent \"tile-artist\""),
        "{text}"
    );
    assert_eq!(saved(&h).fields["tiles"], three_tiles());
    h.stop();
}

#[test]
fn a_saved_plan_whose_agent_waits_for_a_model_is_reported() {
    let (mut h, plan) = dancing(true);
    // No model draws pictures any more: the answer queued before it is
    // used up first.
    h.rig.backend.inner.on_models(Ok(vec![muse()]));
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _ = runtime.block_on(polywright_backend::Backend::models(&h.rig.backend.inner));
    let answer = json!({"states": [{"name": "idle", "frames": 2}]});
    finish(&h, &plan, TaskStatus::Succeeded, &answer.to_string());
    let report = h.message("the report", &|content| {
        matches!(content, MessageContent::Notice { tone: NoticeTone::Warning, text }
            if text.starts_with("dancer/mira's sprite wasn't made"))
    });
    let MessageContent::Notice { text, .. } = report.content else {
        unreachable!();
    };
    assert!(
        text.contains(
            "and they were saved on the item, but making its sprite couldn't start: it waits \
             for a model that can make it."
        ),
        "{text}"
    );
    assert!(
        text.ends_with(
            "The planned states are kept on the item. Once that is resolved, ask for its \
             sprite again: nothing is planned again."
        ),
        "{text}"
    );
    h.stop();
}

/// The Project Agent dispatching the dancer's animator on Mira, whose own
/// states are an empty list, started; with a turn scripted for a report
/// when `reported`.
fn dancing(reported: bool) -> (Harness, TaskId) {
    let args = json!({
        "specialist": "dancer-animator",
        "title": "Animate the dancer",
        "task": "Animate Mira dancing",
        "target": "dancer/mira",
        "animation": {"budget": "cheap"},
    });
    let mut steps = vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
        reply("Started."),
    ];
    if reported {
        steps.push(reply("I'll ask which states they want."));
    }
    let rig = Rig::new(steps)
        .settings(UserSettings {
            autonomy: AutonomyLevel::Autonomous,
            ..UserSettings::default()
        })
        .with_lander();
    let dancer: KindDef = toml::from_str(DANCER).unwrap();
    rig.store.inner.save_kind(&dancer).unwrap();
    // Mira's own states are an empty list, which stands over the kind's.
    let mut mira = item("dancer/mira");
    mira.fields.insert("states".to_owned(), json!([]));
    rig.store.inner.save_item(&mira).unwrap();
    rig.store
        .inner
        .save_specialist(&animator("dancer"))
        .unwrap();
    rig.backend.inner.on_models(Ok(vec![muse(), brush()]));
    std::fs::create_dir_all(rig.project.root.join(".polywright")).unwrap();
    std::fs::write(rig.project.root.join(".polywright/project.toml"), "").unwrap();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Animate Mira");
    let plan = h.task_started();
    (h, plan)
}

#[test]
fn an_animation_whose_item_names_no_states_plans_them_through_the_same_path() {
    let (mut h, plan) = dancing(false);
    let request = h.rig.backend.wait_started(1)[0].clone();
    assert_eq!(request.title, "Plan mira's states, then draw its sprite");
    assert_eq!(stages(&request.graph), [STAGE]);
    let schema = &request.graph["stages"][0]["output"]["schema"];
    assert_eq!(schema["required"], json!(["states"]));
    let answer = json!({"states": [{"name": "idle", "frames": 2}, {"name": "spin", "frames": 2}]});
    finish(&h, &plan, TaskStatus::Succeeded, &answer.to_string());
    h.task_started();
    let request = h.rig.backend.wait_started(2)[1].clone();
    assert!(
        stages(&request.graph)
            .iter()
            .any(|stage| stage == "key_pose"),
        "the frames' graph: {:?}",
        stages(&request.graph)
    );
    let mira = ItemStore::load_item(&h.rig.store.inner, &key("dancer/mira"))
        .unwrap()
        .unwrap();
    assert_eq!(mira.fields["states"], answer["states"]);
    h.stop();
}

// ── The panel's button ──────────────────────────────────────────────────

/// The Tile Sets panel: two buttons in its header, the theme's editor and
/// every field's.
const TILE_SETS: &str = r#"
panel_id: tile-sets
title: Tile Sets
layout:
  split: { direction: horizontal, ratio: 0.5, a: notes, b: fields }
header:
  - controllers: [{ pack: ctl.invoke, agent: coder, prompt: "Note it", label: "Note it" }]
  - controllers: [{ pack: ctl.invoke, agent: tile-artist, item: tileset/forest-temple, slot: sheet, prompt: "Draw it", label: "Draw sheet" }]
components:
  - slot: notes
    component: view.field_grid
    bind: { item: tileset/forest-temple }
    controllers: [{ pack: ctl.field_edit, fields: [theme] }]
  - slot: fields
    component: view.field_grid
    bind: { item: tileset/forest-temple }
    controllers: [ctl.field_edit]
"#;

/// A unit with the tile set kind, `set`, the tile artist and the Tile
/// Sets panel, a conversation open.
fn panel_unit(set: &ItemRecord) -> Unit {
    let rig = Rig::new(Vec::new());
    rig.store.inner.save_kind(&tileset()).unwrap();
    rig.store.inner.save_item(set).unwrap();
    rig.store.inner.save_specialist(&tile_artist()).unwrap();
    rig.backend.inner.on_models(Ok(vec![muse(), muse_image()]));
    let view = ViewSpec {
        id: "tile-sets".to_owned(),
        title: "Tile Sets".to_owned(),
        description: String::new(),
        doc: panel_spec::from_yaml(TILE_SETS).unwrap(),
        accepted: true,
        storage: PanelStorage::Committed,
        error: None,
    };
    let workspace = WorkspaceManifest { views: vec![view] };
    rig.store.inner.save_workspace(&workspace).unwrap();
    let unit = rig.unit();
    unit.service.start_panels();
    unit.service.open_conversation();
    unit
}

/// The Draw sheet button's press.
fn draw_press() -> InvokeAsk {
    InvokeAsk {
        agent: "tile-artist".to_owned(),
        prompt: "Draw it".to_owned(),
        items: vec!["tileset/forest-temple".to_owned()],
        slot: Some("sheet".to_owned()),
        only: true,
        ..InvokeAsk::default()
    }
}

#[test]
fn a_press_plans_first_and_the_button_follows_on_to_the_drawing() {
    let unit = panel_unit(&temple());
    let service = &unit.service;
    let press = draw_press();
    let started = service.invoke_once("tile-sets", "Tile Sets", &press);
    let Ok(Dispatched::Started(plan, title)) = started else {
        panic!("{started:?}");
    };
    assert_eq!(title, "tile-artist on tileset/forest-temple");
    let request = unit.rig.backend.wait_started(1)[0].clone();
    assert_eq!(
        request.title,
        "Plan Forest Temple's tiles, then draw its sheet"
    );
    // The panel and the press's prompt go with the plan; its scope does
    // not.
    assert!(sent(&request, "panel").is_some());
    assert_eq!(sent(&request, crate::feed::SCOPE), None);
    let answer = json!({"tiles": three_tiles()}).to_string();
    unit.rig.backend.emit(
        &plan,
        polywright_backend::TaskEvent::Finished {
            task: plan.clone(),
            status: TaskStatus::Succeeded,
            result: Some(polywright_core::task::TaskResult {
                summary: answer,
                ..Default::default()
            }),
        },
    );
    let backend = &unit.rig.backend;
    wait_until("the sheet's task", &mut || backend.started().len() == 2);
    let drawing = backend.started()[1].clone();
    assert!(
        sent(&drawing, crate::feed::SCOPE).is_some(),
        "its own scope"
    );
    // The button goes on with the drawing: a second press starts nothing.
    wait_until("the plan to be done with", &mut || {
        service.spec_plans().get(&plan).is_none()
    });
    let again = service.invoke_once("tile-sets", "Tile Sets", &press);
    assert_eq!(again, Ok(Dispatched::Going(title)));
    let actions = wait_for(&unit, "the button going on", |event| match event {
        Event::Panel(PanelEvent::Actions { actions, .. }) => actions.first().cloned(),
        _ => None,
    });
    assert_eq!(actions.state, panel_spec::ActionState::Running);
}

#[test]
fn a_press_on_tiles_the_item_gives_wrong_says_which_field_to_fix_and_where() {
    // Live run 2026-11-10's refusal read "at /tiles: expected its tiles,
    // found nothing" as a raw MutationNotPermitted. Tiles the user gave
    // are never planned over: the press says what to fix, where.
    let mut set = temple();
    set.fields.insert(
        "tiles".to_owned(),
        json!([{"name": "moss", "shape": "fill"}, {"name": "moss", "shape": "fill"}]),
    );
    let unit = panel_unit(&set);
    unit.service.panel(PanelCommand::Invoke {
        panel: "tile-sets".to_owned(),
        ask: draw_press(),
    });
    let error = wait_for(&unit, "the refusal", |event| match event {
        Event::Panel(PanelEvent::Refused { errors, .. }) => errors.first().cloned(),
        _ => None,
    });
    assert_eq!(
        error.message,
        "Fix the tile set's tiles (in the fields below), then press Draw sheet again."
    );
    assert_eq!(error.code, panel_spec::ErrorCode::SchemaViolation);
    assert_eq!(error.at.component.as_deref(), Some("fields"));
    assert_eq!(
        error.expected.as_deref(),
        Some("/tiles/1/name: a name no other tile has")
    );
    let actual = error.actual.unwrap();
    assert!(
        actual.starts_with("the sheet part's spec isn't complete"),
        "{actual}"
    );
    assert!(unit.rig.backend.started().is_empty(), "nothing started");
    // On a panel that isn't there any more, the words are plainer.
    let why = Refused {
        said: with_details(
            "Fill the tile set's tiles on tileset/forest-temple, then ask again.",
            &spec_problem("sheet", &[]),
        ),
        unfilled: Some(words::Unfilled {
            verb: "Fill",
            kind: "tile set".to_owned(),
            fields: vec!["tiles".to_owned()],
            errors: Vec::new(),
        }),
        unsaved: false,
    };
    let error = unit.service.press_refusal("gone", &draw_press(), &why);
    assert_eq!(
        error.message,
        "Fill the tile set's tiles, then press the button again."
    );
    assert_eq!(error.at.component, None);
    // A refusal with details that is no spec's keeps them as what was
    // found; one with none says only its sentence.
    let other = Refused::from(with_details("The agent can't run.", "its graph is broken"));
    let error = unit
        .service
        .press_refusal("tile-sets", &draw_press(), &other);
    assert_eq!(error.message, "The agent can't run.");
    assert_eq!(error.actual.as_deref(), Some("its graph is broken"));
    assert_eq!(error.code, panel_spec::ErrorCode::MutationNotPermitted);
    let plain = unit.service.press_refusal(
        "tile-sets",
        &InvokeAsk::default(),
        &Refused::from("No.".to_owned()),
    );
    assert_eq!((plain.message.as_str(), plain.actual), ("No.", None));
}

#[test]
fn a_press_on_an_item_with_no_record_is_refused_before_any_plan() {
    // A press's target is the item it shows, which is checked to exist
    // before anything is planned: it never reaches the dispatch's unsaved
    // refusal, and starts nothing.
    let unit = panel_unit(&temple());
    let press = InvokeAsk {
        items: vec!["tileset/stone-keep".to_owned()],
        ..draw_press()
    };
    unit.service.panel(PanelCommand::Invoke {
        panel: "tile-sets".to_owned(),
        ask: press,
    });
    let error = wait_for(&unit, "the refusal", |event| match event {
        Event::Panel(PanelEvent::Refused { errors, .. }) => errors.first().cloned(),
        _ => None,
    });
    assert_eq!(
        error.message,
        "There is no item tileset/stone-keep in this project."
    );
    assert!(unit.rig.backend.started().is_empty(), "nothing started");
}

// ── What can't be planned ───────────────────────────────────────────────

/// The dispatch of the tile artist on the Forest Temple's sheet.
fn sheet_args() -> DispatchArgs {
    DispatchArgs {
        slot: Some("sheet".to_owned()),
        ..handing("tile-artist", &[], Some("tileset/forest-temple"))
    }
}

/// What handing `args` to `unit`'s service comes to, in words when it
/// is refused.
fn handed(unit: &Unit, args: &DispatchArgs) -> Result<Option<Ask>, String> {
    let copy = tempfile::tempdir().unwrap();
    let graph = tile_artist().graph;
    match unit.service.hand_items(args, &graph, copy.path()) {
        Ok(_) => Ok(None),
        Err(Unmade::Plan(ask)) => Ok(Some(*ask)),
        Err(Unmade::Said(refused)) => Err(refused.said),
    }
}

/// A unit whose project has `kind` and `set`, and the tile artist.
fn sheet_unit(kind: &KindDef, set: Option<&ItemRecord>) -> Unit {
    let rig = Rig::new(Vec::new());
    rig.store.inner.save_kind(kind).unwrap();
    if let Some(set) = set {
        rig.store.inner.save_item(set).unwrap();
    }
    rig.store.inner.save_specialist(&tile_artist()).unwrap();
    rig.unit()
}

#[test]
fn what_the_kind_must_fix_or_an_item_with_no_record_is_refused_in_words() {
    // A problem in the kind's own tile size: no item can plan that. (The
    // kind check keeps such a kind out of the catalog; a gap can still
    // name it.)
    let unit = sheet_unit(&tileset(), Some(&temple()));
    let catalog = KindCatalog::with_project(vec![tileset()]).0;
    let gap = Unplanned::gap(
        &key("tileset/forest-temple"),
        "sheet",
        vec![at("/tile_size")],
    );
    let Unmade::Said(Refused { said: refused, .. }) =
        unit.service.planned(&catalog, Some(&temple()), gap)
    else {
        panic!("refused");
    };
    // Live run 7 (2026-11-11) was told to ask the Project Agent to fix the
    // kind, which nothing in PolyWright does: it says the value is the
    // kind's, for every item, and what is true of changing it (live run 9
    // sent the user to edit the kind's file by hand, which no one is sent
    // to do), and its detail is the contract's lines alone, never "fill the
    // item's spec fields".
    let kind_fault = "The tile set kind's own sheet spec has a problem, so no tile set's sheet \
                      can be made. Its values are the kind's, the same for every item, and \
                      changing a kind after setup is not something PolyWright does yet; if a \
                      change to the kind caused it, undo that change in History.\n\nDetails:\n\
                      at /tile_size: expected something, found nothing";
    assert_eq!(refused, kind_fault);
    assert!(!refused.contains(".polywright"), "{refused}");
    // An item with no record has nothing to save values on: live run 7's
    // dispatch on an unsaved tile set is told one thing, to save it and
    // ask again, and nothing about its spec, which was found against an
    // item with no fields at all.
    let unit = sheet_unit(&tileset(), None);
    let unsaved = "tileset/forest-temple isn't saved yet, so its sheet can't be made. Save the \
                   item first, then ask for its sheet again.";
    assert_eq!(handed(&unit, &sheet_args()).unwrap_err(), unsaved);
    let gap = SpecGap {
        item: key("tileset/forest-temple"),
        slot: "sheet".to_owned(),
        errors: vec![at("/tiles")],
    };
    let refused = words::refusal(&catalog, &gap, None);
    assert_eq!((refused.unfilled.clone(), refused.unsaved), (None, true));
    // Only the Project Agent's call hears which of its tools saves it.
    assert_eq!(
        refused.into_agent(),
        format!(
            "{unsaved} Use save_item for it, with the fields the user's words give, then \
             dispatch_specialist again with the same target."
        )
    );
    // Unsaved, a fault in the kind's own spec is said first: saving the
    // item would not help.
    let fault = SpecGap {
        errors: vec![at("/tiles"), at("/tile_size")],
        ..gap.clone()
    };
    let refused = words::refusal(&catalog, &fault, None);
    assert!(!refused.unsaved);
    assert!(
        refused
            .said
            .starts_with("The tile set kind's own sheet spec has a problem"),
        "{}",
        refused.said
    );
    assert_eq!(
        Refused::from("No.".to_owned()).into_agent(),
        "No.",
        "any other refusal as it is"
    );
    // A part starting after its plan is never planned again: the
    // refusal carries the fields to fill with it.
    let unit = sheet_unit(&tileset(), Some(&temple()));
    let part = "tileset/forest-temple#sheet";
    unit.service.spec_plans().following(part, true);
    assert!(unit.service.spec_plans().is_following(part));
    let gap = Unplanned::gap(&key("tileset/forest-temple"), "sheet", vec![at("/tiles")]);
    let Unmade::Said(refused) = unit.service.planned(&catalog, Some(&temple()), gap) else {
        panic!("refused");
    };
    assert!(
        refused
            .said
            .starts_with("Fill the tile set's tiles on tileset/forest-temple, then ask again"),
        "{}",
        refused.said
    );
    let fill = refused.unfilled.unwrap();
    assert_eq!((fill.verb, fill.fields), ("Fill", vec!["tiles".to_owned()]));
    unit.service.spec_plans().following(part, false);
    // Unfollowed, it is planned: the same item, once saved, has its tiles
    // supplied.
    let ask = handed(&unit, &sheet_args()).unwrap().unwrap();
    assert_eq!(ask.params, ["tiles"]);
    // A kind, or a part, the project's kinds no longer have is said as
    // that first, whether or not the item is saved, never as an item to
    // save.
    let gone_kind = SpecGap {
        item: key("mosaic/forest-temple"),
        slot: "sheet".to_owned(),
        errors: vec![at("/tiles")],
    };
    for target in [Some(&temple()), None] {
        let said = words::refusal(&catalog, &gone_kind, target).said;
        assert_eq!(
            said,
            "The project's kinds have no mosaic kind any more, so mosaic/forest-temple's sheet \
             can't be made. Undo the change that removed it in History, or ask for a panel for \
             mosaic items: its proposal lists the kind for you to approve with the panel."
        );
    }
    let gone_part = SpecGap {
        slot: "mural".to_owned(),
        ..gone_kind.clone()
    };
    let gone_part = SpecGap {
        item: key("tileset/forest-temple"),
        ..gone_part
    };
    for target in [Some(&temple()), None] {
        let said = words::refusal(&catalog, &gone_part, target).said;
        assert_eq!(
            said,
            "The tile set kind has no mural part any more, so tileset/forest-temple's mural \
             can't be made: ask for one of its parts."
        );
    }
}

#[test]
fn an_unsaved_target_whose_part_needs_nothing_from_it_is_handed_on_to_be_made() {
    // The service still makes an unsaved target's item when its kind gives
    // every value the part's spec needs: the dispatch is neither refused
    // nor planned, and the item is made with that id when the run lands
    // (`outputs::tests::a_slot_that_keeps_one_file_keeps_the_first_the_run_made_and_its_item_is_recorded`).
    let mut kind = tileset();
    kind.parts[0].spec.insert("tiles".to_owned(), three_tiles());
    let unit = sheet_unit(&kind, None);
    let args = DispatchArgs {
        target: Some("tileset/stone-keep".to_owned()),
        ..sheet_args()
    };
    assert_eq!(handed(&unit, &args), Ok(None));
}

#[test]
fn a_dispatch_aimed_at_no_item_says_there_is_none_and_never_to_fill_its_fields() {
    // With no item to fill (target left out, or of another kind), "fill
    // the item's spec fields first" is the same misdirection live run 7
    // followed: it says a saved item is to be named, or the kind's fault.
    let catalog = KindCatalog::with_project(vec![tileset()]).0;
    let errors = vec![at("/tiles")];
    let Unplanned::Said(said) =
        Unplanned::gap_of(&catalog, ("tileset", None), "sheet", errors.clone())
    else {
        panic!("said");
    };
    assert_eq!(
        said,
        "This task fills no tileset item, so no sheet can be made: its spec needs values a \
         tileset item gives. Give a saved tileset item as its target."
    );
    assert!(!said.contains(INCOMPLETE), "{said}");
    let said = words::unaimed(&catalog, "tileset", "sheet", &[at("/tile_size")]);
    assert!(
        said.starts_with("The tile set kind's own sheet spec has a problem"),
        "{said}"
    );
    assert!(said.ends_with("at /tile_size: expected something, found nothing"));
    // A kind or part the catalog lacks has no spec of its own to blame.
    let said = words::unaimed(&catalog, "mosaic", "sheet", &errors);
    assert!(said.starts_with("This task fills no mosaic item"), "{said}");
}

#[test]
fn a_problem_that_is_no_spec_s_is_said_as_it_was() {
    // A sheet whose file would be no project file.
    let mut far = temple();
    far.id = polywright_core::ItemId("../../../away".to_owned());
    far.fields.insert("tiles".to_owned(), three_tiles());
    let unit = sheet_unit(&tileset(), Some(&far));
    let args = DispatchArgs {
        target: Some(far.key().to_string()),
        ..sheet_args()
    };
    let refused = handed(&unit, &args).unwrap_err();
    assert!(!refused.contains(INCOMPLETE), "{refused}");
    // An item that can't be read is said too.
    let unit = sheet_unit(&tileset(), Some(&temple()));
    unit.rig.store.fail.set("load_kinds");
    assert!(handed(&unit, &sheet_args()).is_err());
}

// ── The pieces ──────────────────────────────────────────────────────────

/// A problem at `pointer`.
fn at(pointer: &str) -> ContractError {
    ContractError::new(pointer, "something", "nothing")
}

#[test]
fn only_values_the_item_gives_are_its_to_plan_or_fix() {
    let def = tileset();
    let slot = &def.parts[0];
    let none = Map::new();
    let level = |fields: &Map<String, Value>, errors: &[ContractError]| {
        item_level(&def, slot, fields, errors)
    };
    // Missing, each once.
    let missing = [at("/tiles"), at("/tiles/0/name"), at("/tiles/1/name")];
    assert_eq!(
        level(&none, &missing),
        Some((vec!["tiles".to_owned()], true))
    );
    assert_eq!(
        suppliable(&def, slot, &none, &missing),
        Some(vec!["tiles".to_owned()])
    );
    // Empty is missing too.
    let mut empty = Map::new();
    empty.insert("tiles".to_owned(), json!([]));
    assert!(level(&empty, &missing).unwrap().1);
    // The item's own, wrong: its to fix, never planned over.
    let mut own = Map::new();
    own.insert("tiles".to_owned(), json!([{"name": "a"}]));
    assert_eq!(
        level(&own, &missing),
        Some((vec!["tiles".to_owned()], false))
    );
    assert_eq!(suppliable(&def, slot, &own, &missing), None);
    // The kind's own value, the whole spec, a name that is no parameter,
    // or nothing at all: none of the item's.
    for errors in [
        vec![at("/tile_size")],
        vec![at("")],
        vec![at("/bogus")],
        vec![],
    ] {
        assert_eq!(level(&none, &errors), None, "{errors:?}");
    }
    // A null leaves the kind's value standing: it is the kind's.
    let mut null = Map::new();
    null.insert("tile_size".to_owned(), Value::Null);
    assert_eq!(level(&null, &[at("/tile_size")]), None);
    // The kind's own value the item overrides is the item's.
    let mut size = Map::new();
    size.insert("tile_size".to_owned(), json!("big"));
    assert_eq!(
        level(&size, &[at("/tile_size"), at("/tiles")]),
        Some((vec!["tile_size".to_owned(), "tiles".to_owned()], false))
    );
}

#[test]
fn a_gap_says_its_problems_and_one_aimed_at_no_item_is_said() {
    let gap = Unplanned::gap(&key("tileset/a"), "sheet", vec![at("/tiles")]);
    assert!(
        gap.to_string()
            .starts_with("the sheet part's spec isn't complete")
    );
    let catalog = KindCatalog::with_project(vec![tileset()]).0;
    let aimed = ("tileset", Some(&key("tileset/a")));
    assert!(matches!(
        Unplanned::gap_of(&catalog, aimed, "sheet", Vec::new()),
        Unplanned::Gap(_)
    ));
    assert_eq!(Unplanned::from("no".to_owned()).to_string(), "no");
    assert!(matches!(Unmade::from("no".to_owned()), Unmade::Said(_)));
}

/// The plan of the Forest Temple's tiles, `def` its kind.
fn ask_of(def: &KindDef) -> Ask {
    let slot = &def.parts[0];
    let contract = slot.contract.unwrap();
    Ask::new(
        (&temple(), def),
        (slot, contract),
        vec!["tiles".to_owned()],
        &[at("/tiles")],
    )
}

#[test]
fn the_plan_runs_one_text_stage_on_the_design_s_plan_model_or_the_open_role() {
    let def = tileset();
    let ask = ask_of(&def);
    let design = tile_artist().graph;
    let graph = build(&design, &ask);
    let stage = &graph["stages"][0];
    assert_eq!(graph["entry"], STAGE);
    assert_eq!(graph["edges"], json!([]));
    assert_eq!(stage["mode"], "output");
    assert_eq!(
        stage["model"],
        crate::job_graph::text_model(&design).unwrap()
    );
    // A design with no text stage plans on the open role's list.
    let mut drawing = design.clone();
    let all = drawing["stages"].as_array_mut().unwrap();
    all.retain(|stage| stage.get("output_routing").is_some());
    let graph = build(&drawing, &ask);
    let open = polywright_core::capability::roles::table()
        .entries(polywright_core::capability::roles::Role::Open);
    assert_eq!(graph["stages"][0]["model"]["models"], json!(open));
    // A part that keeps no picture is made, and a kind with no words of
    // its own is said by name.
    let mut plain = def.clone();
    plain.description.clear();
    plain.parts[0].accepts = vec!["application/json".to_owned()];
    let ask = ask_of(&plain);
    assert_eq!(
        ask.title(),
        "Plan Forest Temple's tiles, then make its sheet"
    );
    let told = [RepairDiff {
        off: None,
        file: None,
        params: Vec::new(),
        check: "/tiles/1/name".to_owned(),
        expected: "a name no other tile has".to_owned(),
        found: "\"moss\" again".to_owned(),
        repair_hint: "give each tile its own name".to_owned(),
    }];
    let text = ask.text(&told);
    assert!(text.contains("It is a Tile Set.\n"), "{text}");
    assert!(text.contains("Your last answer was refused."), "{text}");
    // Several values are said together; one the contract doesn't know is
    // left out of the schema.
    let names =
        |params: &[&str]| graph::words(&params.iter().map(|p| (*p).to_owned()).collect::<Vec<_>>());
    assert_eq!(names(&["tile_size", "tiles"]), "tile size and tiles");
    assert_eq!(names(&["a", "b", "c"]), "a, b and c");
    let schema = schema_of(
        Contract::TileSheet,
        &["tiles".to_owned(), "bogus".to_owned()],
    );
    let named: Vec<&String> = schema["properties"].as_object().unwrap().keys().collect();
    assert_eq!(named, ["tiles"]);
}

#[test]
fn an_answer_is_one_json_object_and_its_card_says_what_was_saved() {
    let tiles = json!({"tiles": three_tiles()});
    let fenced = format!("```json\n{tiles}\n```");
    assert_eq!(Value::Object(parse(&fenced).unwrap()), tiles);
    for wrong in ["[1, 2]", "no answer", ""] {
        let error = parse(wrong).unwrap_err();
        assert_eq!(error.pointer, "", "{wrong}");
    }
    let pending = pending_of(vec!["tile_size".to_owned(), "tiles".to_owned()]);
    let mut values = Map::new();
    values.insert("tile_size".to_owned(), json!(32));
    values.insert("tiles".to_owned(), json!([{"shape": "fill"}]));
    assert_eq!(
        said(&pending, &values),
        "Planned tileset/forest-temple's tile size and tiles and saved them on it: tile size \
         32; 1 tiles. Next: Draw the opening."
    );
}

/// The plan task `p1`'s record, ended in `status`.
fn plan_record(status: TaskStatus) -> TaskRecord {
    TaskRecord {
        id: TaskId("p1".to_owned()),
        conversation: None,
        specialist: "tile-artist".to_owned(),
        title: "Plan Forest Temple's tiles, then draw its sheet".to_owned(),
        instructions: String::new(),
        constraints: Vec::new(),
        workdir: std::path::PathBuf::new(),
        branch: None,
        base: None,
        created_at: Timestamp::now(),
        status,
        run_id: None,
        result: None,
        disposition: polywright_core::task::TaskDisposition::Pending,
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

/// A plan of the Forest Temple's `params`, asked by the tile artist.
fn pending_of(params: Vec<String>) -> Pending {
    Pending {
        item: key("tileset/forest-temple"),
        slot: "sheet".to_owned(),
        params,
        args: sheet_args(),
        context: vec![("project".to_owned(), "Temple Run".to_owned())],
        allow: Vec::new(),
        conversation: ConversationId("c1".to_owned()),
        plans: vec![TaskId("p1".to_owned())],
        failures: Vec::new(),
        outcome: None,
    }
}

#[test]
fn an_answer_is_checked_against_the_item_as_it_is_now() {
    let unit = sheet_unit(&tileset(), Some(&temple()));
    let service = &unit.service;
    let pending = pending_of(vec!["tiles".to_owned()]);
    let tiles = json!({"tiles": three_tiles()}).to_string();
    let Ok(Checked::Holds(item, values)) = service.check_plan(&pending, &tiles) else {
        panic!("holds");
    };
    assert_eq!(item.fields["tiles"], three_tiles());
    assert_eq!(values["tiles"], three_tiles());
    // A name its schema refuses breaks it.
    let shouting = json!({"tiles": [{"name": "Moss Floor", "shape": "fill"}]}).to_string();
    let Ok(Checked::Breaks(errors)) = service.check_plan(&pending, &shouting) else {
        panic!("breaks");
    };
    assert!(errors[0].pointer.starts_with("/tiles/0/name"), "{errors:?}");
    // A part that is gone, an item with no record, kinds that can't be
    // read: nothing to check against.
    let gone = Pending {
        slot: "nope".to_owned(),
        ..pending.clone()
    };
    assert!(
        service
            .check_plan(&gone, &tiles)
            .unwrap_err()
            .contains("is gone")
    );
    let missing = Pending {
        item: key("tileset/other"),
        ..pending.clone()
    };
    assert!(service.check_plan(&missing, &tiles).is_err());
    for failing in ["load_kinds", "load_item"] {
        unit.rig.store.fail.set(failing);
        assert!(service.check_plan(&pending, &tiles).is_err(), "{failing}");
        unit.rig.store.fail.clear(failing);
    }
    // A plan ending then can't have its answer saved.
    let task = TaskId("p1".to_owned());
    service.spec_plans().put(&task, pending.clone());
    unit.rig.store.fail.set("load_kinds");
    let mut result = polywright_core::task::TaskResult {
        summary: tiles.clone(),
        ..Default::default()
    };
    let ended = plan_record(TaskStatus::Succeeded);
    assert!(service.read_plan(&ended, &TaskStatus::Succeeded, &mut result));
    unit.rig.store.fail.clear("load_kinds");
    let verdict = service.spec_plans().verdict(&task).unwrap().unwrap();
    assert!(verdict.starts_with("PolyWright couldn't read"), "{verdict}");
    // Saved against a version the item has moved on from, it is held.
    let mut stale = *item;
    stale.version += 7;
    let plan = plan_record(TaskStatus::Succeeded);
    let refused = service.save_plan(&plan, &pending, stale).unwrap_err();
    assert!(
        refused.starts_with("PolyWright couldn't save tileset/forest-temple's"),
        "{refused}"
    );
}

#[test]
fn a_plan_sent_again_or_after_a_retry_keeps_what_its_dispatch_began_with() {
    let unit = sheet_unit(&tileset(), Some(&temple()));
    let service = &unit.service;
    let ask = ask_of(&tileset());
    let task = TaskId("p2".to_owned());
    let mut graph = tile_artist().graph;
    let mut context = vec![
        ("project".to_owned(), "Temple Run".to_owned()),
        (crate::feed::SCOPE.to_owned(), "only the sheet".to_owned()),
        (crate::panel_host::SELECTION.to_owned(), "{}".to_owned()),
    ];
    // How it was asked, before PolyWright added its own inputs.
    let began = crate::retired::Again {
        args: sheet_args(),
        context: context[..1].to_vec(),
        allow: Vec::new(),
    };
    let owner = ConversationId("c1".to_owned());
    let asked = (&owner, sheet_args(), &mut context);
    let (args, pending) = service.plan_first(&task, (ask, &mut graph), asked, &began);
    assert_eq!(
        args.title,
        "Plan Forest Temple's tiles, then draw its sheet"
    );
    assert_eq!(stages(&graph), [STAGE]);
    let names: Vec<&str> = context.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["project", SPEC]);
    let pending = pending.unwrap();
    assert_eq!(pending.context.len(), 1, "as it began");
    assert_eq!(pending.plans, std::slice::from_ref(&task));
    // Nothing is kept until the task is.
    let plans = service.spec_plans();
    assert!(!plans.holds(&task));
    let caller = Caller {
        conversation: owner.clone(),
        call: "d".to_owned(),
        after: crate::tasks::After::Report,
    };
    // A task that is no plan keeps its own call.
    assert!(
        plans
            .hold(&TaskId("t".to_owned()), None, Some(caller.clone()))
            .is_some()
    );
    assert!(plans.hold(&task, Some(pending), Some(caller)).is_none());
    assert!(plans.holds(&task));
    // Taken, with its call; still held until its end is handled.
    let (taken, caller) = plans.take(&task).unwrap();
    assert_eq!((taken.plans.len(), caller.is_some()), (1, true));
    assert!(plans.holds(&task));
    plans.done(&task);
    assert!(!plans.holds(&task));
    assert!(plans.take(&task).is_none());
    plans.done(&task);
}

#[test]
fn a_plan_whose_models_were_gone_hands_its_count_and_call_to_the_next_and_ends_quietly() {
    let unit = sheet_unit(&tileset(), Some(&temple()));
    let service = &unit.service;
    let plans = service.spec_plans();
    let task = TaskId("p1".to_owned());
    let mut pending = pending_of(vec!["tiles".to_owned()]);
    pending.outcome = Some(Outcome::Refused("bad".to_owned()));
    let caller = Caller {
        conversation: ConversationId("c1".to_owned()),
        call: "d".to_owned(),
        after: crate::tasks::After::Report,
    };
    plans.hold(&task, Some(pending.clone()), Some(caller.clone()));
    // A task that is no plan is started again with its own call.
    let other = TaskId("t".to_owned());
    assert!(plans.restarting(&other, Some(caller)).is_some());
    // A plan hands on its dispatch's call, its plans and none of how its
    // answer came out.
    assert!(plans.restarting(&task, None).is_some());
    let carried = plans.take_retry(&pending.key()).unwrap();
    assert_eq!((carried.plans.len(), carried.outcome), (1, None));
    assert_eq!(plans.verdict(&task), Some(None));
    // Its end says nothing: the plan that took it on goes on.
    let mut ended = plan_record(TaskStatus::Failed {
        message: "gone".to_owned(),
    });
    service.plan_ended(&mut ended);
    assert!(!plans.holds(&task));
    assert_eq!(ended.result, None, "no report");
}

#[test]
fn plans_whose_task_was_never_kept_or_ended_in_a_bug_are_let_go() {
    let unit = sheet_unit(&tileset(), Some(&temple()));
    let service = &unit.service;
    let plans = service.spec_plans();
    let (kept, orphan) = (TaskId("p1".to_owned()), TaskId("p2".to_owned()));
    let record = plan_record(TaskStatus::Succeeded);
    unit.rig.store.inner.save_task(&record).unwrap();
    for task in [&kept, &orphan] {
        plans.put(task, pending_of(vec!["tiles".to_owned()]));
    }
    service.sweep_plans();
    assert!(plans.holds(&kept));
    assert!(!plans.holds(&orphan));
    // Nothing more to let go: the ledger stays as it is.
    service.sweep_plans();
    assert!(plans.holds(&kept));
    // A bug in handling a plan's end lets it go.
    service.task_hit_bug(&kept, "a bug");
    assert!(!plans.holds(&kept));
}

#[test]
fn a_plan_that_cannot_be_kept_as_a_task_keeps_nothing() {
    let unit = panel_unit(&temple());
    unit.rig.store.fail.set("save_task");
    let started = unit
        .service
        .invoke_once("tile-sets", "Tile Sets", &draw_press());
    assert!(started.is_err(), "{started:?}");
    let file = unit.rig.project.root.join(".polywright").join(PLANS_FILE);
    let held: serde_json::Value = std::fs::read(&file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or(json!({}));
    assert_eq!(held, json!({}));
}

#[test]
fn a_press_stays_claimed_while_its_plan_hands_off() {
    let unit = panel_unit(&temple());
    let service = &unit.service;
    let press = draw_press();
    let plan = TaskId("p1".to_owned());
    // The plan has ended (it is no live task) and its end is being
    // handled: a second press starts nothing. Its record is saved first:
    // the host's opening sweep ([`Service::sweep_plans`]) runs on a
    // background job and lets go of a plan with no record, which under a
    // slow (coverage) run came after the plan was put.
    unit.rig
        .store
        .inner
        .save_task(&plan_record(TaskStatus::Succeeded))
        .unwrap();
    service
        .spec_plans()
        .put(&plan, pending_of(vec!["tiles".to_owned()]));
    let going = &service.panels.going;
    going.claim(&press.key(), &|_| true).unwrap();
    going.started(
        &press.key(),
        plan.clone(),
        "tile-artist on tileset/forest-temple".to_owned(),
    );
    let again = service.invoke_once("tile-sets", "Tile Sets", &press);
    assert!(matches!(again, Ok(Dispatched::Going(_))), "{again:?}");
    // Once handled, the press is free.
    service.spec_plans().done(&plan);
    let again = service.invoke_once("tile-sets", "Tile Sets", &press);
    assert!(matches!(again, Ok(Dispatched::Started(..))), "{again:?}");
}

#[test]
fn a_second_plan_that_ends_with_no_answer_says_so_not_that_it_broke_the_spec() {
    let (mut h, plan) = drawing(true);
    let twice = json!({"tiles": [
        {"name": "moss", "shape": "fill"}, {"name": "moss", "shape": "fill"},
    ]});
    finish(&h, &plan, TaskStatus::Succeeded, &twice.to_string());
    let again = h.task_started();
    let failed = TaskStatus::Failed {
        message: "the model refused".to_owned(),
    };
    finish(&h, &again, failed, "");
    let (text, _) = reported(&mut h);
    assert!(
        text.contains("and the plan ended without an answer (failed: the model refused)."),
        "{text}"
    );
    assert!(
        text.contains(&format!("The first answer ({}) broke:", plan.0)),
        "{text}"
    );
    h.stop();
}

#[test]
fn the_plans_outlive_a_restart_and_say_how_each_came_out() {
    let root = tempfile::tempdir().unwrap();
    let plans = Plans::new(root.path());
    let task = TaskId("p1".to_owned());
    assert_eq!(plans.verdict(&task), None);
    let mut pending = pending_of(vec!["tiles".to_owned()]);
    plans.put(&task, pending.clone());
    assert_eq!(plans.verdict(&task), None, "not read yet");
    for (outcome, verdict) in [
        (Outcome::Saved("ok".to_owned()), None),
        (Outcome::Refused("bad".to_owned()), Some("bad".to_owned())),
        (Outcome::Unsaved("held".to_owned()), Some("held".to_owned())),
    ] {
        pending.outcome = Some(outcome);
        plans.put(&task, pending.clone());
        assert_eq!(plans.verdict(&task), Some(verdict));
    }
    let again = Plans::new(root.path());
    assert_eq!(again.get(&task), Some(pending.clone()));
    // A plan sent again waits for the task that takes it, with none of
    // how its last answer came out.
    again.retry(pending.clone());
    let fresh = Pending {
        outcome: None,
        ..pending.clone()
    };
    assert_eq!(again.take_retry(&pending.key()), Some(fresh));
    assert_eq!(again.take_retry(&pending.key()), None);
}

#[test]
fn the_report_says_what_happened_each_answer_and_what_to_do() {
    let plan = plan_record(TaskStatus::Failed {
        message: "it stopped".to_owned(),
    });
    let mut pending = pending_of(vec!["tiles".to_owned()]);
    let text = report_text(&plan, &pending, Some("the agent is gone"));
    assert!(
        text.contains("and what came next couldn't start: the agent is gone."),
        "{text}"
    );
    assert!(
        text.contains("What was asked:\nDraw the opening shot's frame"),
        "{text}"
    );
    let text = report_text(&plan, &pending, None);
    assert!(
        text.contains("the plan ended without an answer (failed: it stopped)"),
        "{text}"
    );
    pending.outcome = Some(Outcome::Unsaved("the item moved on".to_owned()));
    let text = report_text(&plan, &pending, None);
    assert!(
        text.contains("its answer couldn't be saved: the item moved on"),
        "{text}"
    );
}

#[test]
fn a_report_with_no_conversation_open_is_told_the_user() {
    let unit = sheet_unit(&tileset(), Some(&temple()));
    let mut plan = plan_record(TaskStatus::Failed {
        message: "it stopped".to_owned(),
    });
    let pending = pending_of(vec!["tiles".to_owned()]);
    unit.service.report_plan(&mut plan, &pending, None);
    let told = wait_for(&unit, "the warning", |event| match event {
        Event::Notice { text, .. } => Some(text.clone()),
        _ => None,
    });
    assert!(
        told.starts_with("tileset/forest-temple's sheet wasn't made"),
        "{told}"
    );
    let notes = plan.result.unwrap().notes;
    assert_eq!(notes, [told]);
}

#[test]
fn a_button_s_press_follows_on_from_its_plan() {
    use panel_spec::ActionKey;
    let going = crate::panel_host::Going::default();
    let (draw, note) = (
        ActionKey::agent(
            "tile-artist",
            vec!["tileset/a".into()],
            Some("sheet".into()),
        ),
        ActionKey::agent("coder", vec!["tileset/a".into()], None),
    );
    let (plan, other, drawing) = (TaskId("p".into()), TaskId("o".into()), TaskId("d".into()));
    for (key, task) in [(&draw, &plan), (&note, &other)] {
        going.claim(key, &|_| true).unwrap();
        going.started(key, task.clone(), "t".to_owned());
    }
    going.follow_on(&plan, &drawing);
    // Only the drawing is live now: the press goes on, the other is free.
    let live = |task: &TaskId| *task == drawing;
    assert_eq!(going.claim(&draw, &live), Err("t".to_owned()));
    assert_eq!(going.claim(&note, &live), Ok(()));
}

#[test]
fn an_item_is_named_by_its_trimmed_name_else_the_last_part_of_its_key() {
    use super::graph::name_of;
    let mut set = item("tileset/forest-temple");
    assert_eq!(name_of(&set), "forest-temple");
    set.fields.insert("name".to_owned(), json!("  "));
    set.fields
        .insert("title".to_owned(), json!(" Forest Temple "));
    assert_eq!(name_of(&set), "Forest Temple");
    set.id.0 = "a/b".to_owned();
    set.fields.clear();
    assert_eq!(name_of(&set), "b");
}
