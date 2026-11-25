//! Whole panels: the Brand Assets master-detail (the first asset, a row
//! picked, then a region dragged out), a sprite editor, a level editor, a
//! check runner with its approval, the outputs Inbox, History's timeline,
//! a panel whose spec has problems with its Spec drawer open, a diagram
//! drawn from a Markdown document under `docs/`, Settings > Workspace, and a
//! Music table whose one sound no longer meets the length its tune asks
//! (out of date, and why on hover), and a workshop whose tabs follow the
//! system picked, one through a link.

use polywright_core::clock::{Duration, Timestamp};
use eframe::egui::{self, accesskit::Role};
use egui_kittest::kittest::{NodeT, Queryable};
use panel_spec::slice::{Actor, Mutation, Origin};
use polywright_core::Event;
use polywright_core::inbox::{Envelope, InboxEntry};
use polywright_core::timeline::{TimelineEntry, TimelineKind};
use polywright_core::worker::{PanelEvent, RunAsk};
use polywright_ui::SettingsSection;
use serde_json::{Map, json};

use super::common::{self, Startup};
use super::kit;
use super::{Launch, Scene};
use crate::fixtures;
use crate::stage::Stage;
use crate::studio;

/// The plan's Brand Assets panel.
pub const BRAND: &str = r#"
panel_id: brand-assets
title: "Brand Assets"
layout: { template: browser, list: assets, detail: [preview, details] }
selections:
  asset: { kind: brand_asset, cardinality: one, default: first }
  region: { of: preview, shape: rect }
header:
  - component: view.agent_status
    bind: { item: "agent/brand-asset-maker" }
  - controllers: [{ pack: ctl.create, kind: brand_asset, select: asset }]
components:
  - slot: assets
    component: view.table
    bind: { items: [brand_asset] }
    props: { columns: [title, type, rights_notes, "part_status:content"] }
    controllers: [{ pack: ctl.select, into: asset }]
  - slot: preview
    component: view.image_canvas
    bind: { item: $asset, asset: content }
    controllers:
      - ctl.navigate
      - { pack: ctl.select_region, into: region }
      - { pack: ctl.invoke, agent: brand-asset-maker, slice: $region,
          prompt: "Redraw the selected area of {{item.title}}'s content{{#item.description}} to match: {{item.description}}{{/item.description}}", label: "Generate content" }
  - slot: details
    component: view.field_grid
    bind: { item: $asset }
    controllers: [ctl.field_edit]
"#;

/// A diagram panel bound to a document under `docs/`, as a panel
/// designer writes one: the document's fenced `mermaid` block drawn.
const DIAGRAM_DOC: &str = r#"
panel_id: architecture-doc
title: "Architecture"
description: "How the app's parts connect, from docs/architecture.md."
layout: { single: diagram }
components:
  - slot: diagram
    component: view.diagram
    bind: { item: file/docs/architecture.md, asset: content }
    controllers: [ctl.navigate]
"#;

/// The document it draws: a line on what it shows, then a dozen nodes in
/// three groups.
const ARCHITECTURE_DOC: &str = "# How Northstar fits together

The app, its sync service and the stores they share. Each arrow is a call.

```mermaid
flowchart LR
  subgraph app[Desktop app]
    shell[Shell] --> plans[Plan list]
    shell --> editor[Plan editor]
    shell --> search[Search]
    editor --> quick[Quick add]
  end
  subgraph data[Storage]
    local[(Local store)]
    cloud[(Cloud backup)]
  end
  subgraph service[Sync service]
    api[API] --> auth[Sign-in]
    api --> merge[Merger]
  end
  plans --> local
  editor --> local
  search --> local
  local --> api
  merge --> cloud
  merge --> phone[Phone app]
```
";

/// A sprite editor: the sheet on the canvas, its frames as a strip and
/// the bounce playing under, the sprite's fields beside.
const SPRITE: &str = r#"
panel_id: sprite-editor
title: "Slime sprite"
layout: { template: editor, main: canvas, side: [fields], bottom: [frames, play] }
components:
  - slot: canvas
    component: view.image_canvas
    bind: { item: sprite/slime, asset: sprite }
    controllers: [ctl.pixel_edit, ctl.navigate]
  - slot: frames
    component: view.sprite_sheet
    bind: { item: sprite/slime, asset: sprite }
  - slot: play
    component: view.animation
    bind: { item: sprite/slime, asset: sprite }
    controllers: [ctl.transport]
  - slot: fields
    component: view.field_grid
    bind: { item: sprite/slime }
    controllers: [ctl.field_edit]
"#;

/// A level editor: the map with its tile palette, the tiles and the
/// level's fields beside it.
const LEVEL: &str = r#"
panel_id: level-editor
title: "Level 1"
layout: { template: editor, main: map, side: [tiles, fields] }
selections:
  cells: { of: map, shape: cell_range }
components:
  - slot: map
    component: view.tile_grid
    bind: { item: level/beach }
    props: { cells_from: grid, tiles_via_link: tiles }
    controllers: [ctl.tile_paint, ctl.navigate, { pack: ctl.select_region, into: cells }]
  - slot: tiles
    component: view.gallery
    bind: { linked: [level/beach, tiles] }
    props: { asset: sheet, caption: name }
  - slot: fields
    component: view.field_grid
    bind: { item: level/beach }
    props: { fields: [title] }
    controllers: [ctl.field_edit]
"#;

/// The check runner: the command with its Run button over the log of
/// what changed.
const CHECKS: &str = r#"
panel_id: checks
title: "Checks"
layout: { split: { direction: vertical, a: command, b: changes } }
components:
  - slot: command
    component: view.command
    bind: { item: command/tests }
    controllers: [ctl.run]
  - slot: changes
    component: view.log
    bind: { log: { limit: 12 } }
"#;

/// A panel an agent wrote wrong: an undeclared selection and a component
/// the catalog doesn't have.
const BROKEN: &str = r#"
panel_id: press-kit
title: "Press kit"
layout: { split: { direction: horizontal, a: list, b: preview } }
components:
  - slot: list
    component: view.table
    bind: { items: [brand_asset] }
    controllers: [{ pack: ctl.select, into: picked }]
  - slot: preview
    component: view.picture
    bind: { item: $picked }
"#;

/// A Music panel: each tune with how long it asks to be and whether its
/// sound is made.
const MUSIC: &str = r#"
panel_id: music
title: "Music"
layout: { single: tunes }
components:
  - slot: tunes
    component: view.table
    bind: { items: [tune] }
    props: { columns: [title, seconds, "part_status:sound"] }
"#;

/// The kind of a tune: one sound, as long as its `seconds` asks.
const TUNE: &str = r#"
id: tune
name: Tune
fields:
  type: object
  properties:
    title: { type: string }
    seconds: { type: number }
parts:
  - { name: sound, accepts: ["audio/*"], contract: "audio@1", spec: { seconds: 2 } }
"#;

/// A workshop over a game's systems: a graph of them drawn from the items,
/// the list, and beside it the picked system's own fields and, through
/// its `tuning` link, its numbers.
const WORKSHOP: &str = r#"
panel_id: workshop
title: "Gameplay Workshop"
layout:
  split:
    direction: horizontal
    ratio: 0.5
    a: { split: { direction: vertical, ratio: 0.5, a: map, b: systems } }
    b: { tabs: [{ title: System, content: details }, { title: Tuning, content: tuning }] }
selections:
  system: { kind: system, cardinality: one, default: first }
components:
  - slot: map
    component: view.graph
    bind: { items: [system] }
    controllers: [{ pack: ctl.select, into: system }]
  - slot: systems
    component: view.table
    bind: { items: [system] }
    props: { columns: [name, status, summary] }
    controllers: [{ pack: ctl.select, into: system }]
  - slot: details
    component: view.field_grid
    bind: { item: $system }
    controllers: [ctl.field_edit]
  - slot: tuning
    component: view.field_grid
    bind: { item: $system.tuning }
    controllers: [ctl.field_edit, { pack: ctl.create, kind: tuning, link: $system.tuning }]
"#;

/// A game system, linked to what it needs and to its own numbers.
const SYSTEM: &str = r#"
id: system
name: System
fields:
  type: object
  properties:
    name: { type: string }
    summary: { type: string }
    status: { type: string, enum: [planned, working, needs_work] }
refs:
  - { name: needs, kind: system, many: true }
  - { name: tuning, kind: tuning }
"#;

/// The numbers a system's code reads.
const TUNING: &str = r#"
id: tuning
name: Tuning
fields:
  type: object
  properties:
    gravity: { type: number, description: "Downward acceleration, px per tick squared" }
    max_fall_speed: { type: number, description: "Terminal fall speed, px per tick" }
    move_speed: { type: number, description: "Walking speed, px per tick" }
    jump_speed: { type: number, description: "Upward speed at jump, px per tick" }
"#;

/// Three systems: physics and movement each with their numbers, spells
/// with none yet.
fn systems() -> crate::model::Model {
    let model = crate::model::Model::new(&[TUNING, SYSTEM]);
    model.create(
        "tuning",
        "physics",
        json!({"gravity": 0.5, "max_fall_speed": 16}),
    );
    model.create(
        "tuning",
        "movement",
        json!({"move_speed": 4, "jump_speed": 10}),
    );
    let system = |id: &str, name: &str, status: &str, summary: &str| {
        let fields = json!({"name": name, "status": status, "summary": summary});
        model.create("system", id, fields);
    };
    system(
        "physics",
        "Physics",
        "working",
        "Gravity, terminal speed and landing on the floor.",
    );
    system(
        "movement",
        "Movement",
        "working",
        "Walking, a grounded jump and air control.",
    );
    system(
        "spells",
        "Spells",
        "planned",
        "Mages cast elemental spells. No casting code yet.",
    );
    model.link("system/physics", "tuning", "tuning/physics");
    model.link("system/movement", "tuning", "tuning/movement");
    model.link("system/movement", "needs", "system/physics");
    model.link("system/spells", "needs", "system/movement");
    model
}

/// The workshop with the system called `pick` picked in its list and its
/// tab `tab` open.
fn workshop(stage: &mut Stage, pick: &str, tab: &str) {
    kit::open(stage, systems(), &[WORKSHOP]);
    let row = stage
        .harness
        .query_all_by_label(pick)
        .find(|node| node.accesskit_node().role() == Role::Button);
    match row {
        Some(node) => node.click(),
        None => eprintln!("    (no {pick} row)"),
    }
    stage.serve();
    stage.click_tab(tab);
    stage.serve();
}

/// `seconds` of silence, as a mono WAV file at 8 kHz.
fn silence(seconds: usize) -> Vec<u8> {
    polywright_context::join::wav(&vec![0.0; 8_000 * seconds], 1, 8_000)
}

/// Two tunes whose sounds were made at 2 s: the title theme still asks
/// 2 s, and the battle theme now asks 4 s, so its sound is out of date.
fn tunes() -> crate::model::Model {
    let model = crate::model::Model::new(&[TUNE]);
    for (id, title) in [("title", "Title theme"), ("battle", "Battle theme")] {
        model.create("tune", id, json!({"title": title, "seconds": 2}));
        let path = format!("music/{id}.wav");
        model.asset(&format!("tune/{id}"), "sound", &path, &silence(2));
    }
    model.apply(Mutation::SetField {
        item: "tune/battle".to_owned(),
        path: "/seconds".to_owned(),
        value: json!(4),
    });
    model
}

/// The panels' scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        // New panel asks what the panel is for.
        Scene::script("new-panel-asking", |stage| {
            kit::open(stage, crate::studio::model(), &[BRAND]);
            stage.click("New panel");
            stage.settle();
        }),
        Scene::script("panel-music-statuses", |stage| {
            kit::open(stage, tunes(), &[MUSIC]);
        }),
        Scene::script("panel-music-out-of-date-why", |stage| {
            kit::open(stage, tunes(), &[MUSIC]);
            stage.hover("Battle theme");
        }),
        Scene::script("panel-follows-pick", |stage| {
            workshop(stage, "Movement", "System");
        }),
        Scene::script("panel-follows-link", |stage| {
            workshop(stage, "Movement", "Tuning");
        }),
        Scene::script("panel-follows-link-other", |stage| {
            workshop(stage, "Physics", "Tuning");
        }),
        Scene::script("panel-follows-link-none", |stage| {
            workshop(stage, "Spells", "Tuning");
        }),
        Scene::script("panel-brand-assets-first", |stage| brand(stage, false)),
        Scene::script("panel-brand-assets", |stage| brand(stage, true)),
        Scene::script("panel-brand-assets-region", brand_region),
        Scene::script("panel-sprite-editor", |stage| {
            let model = studio::model();
            kit::open(stage, model, &[SPRITE]);
        }),
        Scene::script("panel-sprite-unloadable", |stage| {
            let model = studio::model();
            studio::damaged(&model);
            let ghost = SPRITE.replace("sprite/slime", "sprite/ghost");
            kit::open(stage, model, &[&ghost]);
        }),
        Scene::script("panel-sprite-one-frame-damaged", |stage| {
            let model = studio::model();
            studio::damaged(&model);
            let walker = SPRITE.replace("sprite/slime", "sprite/walker");
            kit::open(stage, model, &[&walker]);
        }),
        Scene::script("panel-diagram-doc", |stage| {
            let model = studio::model();
            model.file("docs/architecture.md", ARCHITECTURE_DOC.as_bytes());
            kit::open(stage, model, &[DIAGRAM_DOC]);
        }),
        Scene::script("panel-level-editor", |stage| {
            let model = studio::model();
            kit::open(stage, model, &[LEVEL]);
        }),
        Scene::script("panel-check-runner", check_runner),
        Scene::script("panel-inbox", inbox),
        Scene::script("panel-history-timeline", history),
        Scene::script("panel-spec-error", spec_error),
        Scene::app("settings-workspace", Launch::Project, settings_workspace),
    ]
}

/// The Brand Assets panel; with `pick`, the shoreline's row pressed.
fn brand(stage: &mut Stage, pick: bool) {
    let model = studio::model();
    kit::open(stage, model, &[BRAND]);
    if pick {
        let row = stage
            .harness
            .query_all_by_label("Honolulu shoreline reference")
            .find(|node| node.accesskit_node().role() == Role::Button);
        match row {
            Some(node) => node.click(),
            None => eprintln!("    (no shoreline row)"),
        }
        stage.serve();
    }
}

/// The shoreline picked, a region dragged out over the sun, the question
/// opened and a prompt typed.
fn brand_region(stage: &mut Stage) {
    brand(stage, true);
    let canvas = stage
        .harness
        .query_all_by_role(Role::Image)
        .find(|node| {
            node.accesskit_node()
                .label()
                .is_some_and(|label| label.starts_with("Honolulu"))
        })
        .map(|node| node.rect());
    if let Some(rect) = canvas {
        let from = rect.center() + egui::vec2(rect.width() * 0.05, -rect.height() * 0.3);
        let to = rect.center() + egui::vec2(rect.width() * 0.32, rect.height() * 0.05);
        stage.drag(from, to);
    }
    // One press starts the agent on the selected area: its prompt template
    // is rendered from the asset, so nothing is asked first.
    stage.click("Generate content");
    stage.settle();
    stage.serve();
}

/// The check runner, a run of the tests waiting for approval and another
/// going.
fn check_runner(stage: &mut Stage) {
    let model = studio::model();
    kit::open(stage, model, &[CHECKS]);
    stage.emit(Event::Panel(PanelEvent::Approval {
        panel: "checks".to_owned(),
        ask: RunAsk {
            run: 7,
            command: "command/tests".to_owned(),
            title: "Tests".to_owned(),
            argv: vec!["cargo".into(), "test".into(), "--workspace".into()],
            cwd: None,
            env: [("RUST_BACKTRACE".to_owned(), "1".to_owned())].into(),
            timeout_s: Some(600),
            scripts: Vec::new(),
            before: Vec::new(),
            category: "check".to_owned(),
            can_remember: true,
            asked_in: None,
            panel_title: "Checks".to_owned(),
        },
    }));
    stage.emit(Event::Panel(PanelEvent::Running {
        panel: "checks".to_owned(),
        run: 6,
        title: "Lint".to_owned(),
        going: true,
    }));
    stage.serve();
}

/// An agent's proposal, for the Inbox.
fn proposal(
    id: &str,
    mutation: Mutation,
    target: Option<&str>,
    diff: &str,
    ago: i64,
) -> InboxEntry {
    InboxEntry {
        id: id.to_owned(),
        run: "run-12".to_owned(),
        proposal: Envelope::new(
            mutation,
            Actor::Agent {
                id: "brand-asset-maker".to_owned(),
                run: Some("run-12".to_owned()),
            },
            Origin::Run {
                id: "run-12".to_owned(),
            },
        ),
        target: target.map(str::to_owned),
        diff: diff.to_owned(),
        created: Timestamp::now() - Duration::minutes(ago),
    }
}

/// Three proposals waiting in the Inbox.
fn inbox(stage: &mut Stage) {
    let model = studio::model();
    kit::open(stage, model, &[BRAND]);
    let mut fields = Map::new();
    fields.insert("title".to_owned(), json!("Sunset banner"));
    fields.insert("type".to_owned(), json!("photo"));
    stage.emit(Event::Inbox(vec![
        proposal(
            "a",
            Mutation::CreateItem {
                kind: "brand_asset".to_owned(),
                id: Some("sunset-banner".to_owned()),
                fields,
            },
            None,
            "A new brand asset, “Sunset banner”, made from the shoreline reference.",
            4,
        ),
        proposal(
            "b",
            Mutation::SetField {
                item: "brand_asset/app-icon".to_owned(),
                path: "/rights_notes".to_owned(),
                value: json!("Ours. Made by the Brand Asset Maker."),
            },
            Some("brand_asset/app-icon"),
            "- Ours.\n+ Ours. Made by the Brand Asset Maker.",
            9,
        ),
        proposal(
            "c",
            Mutation::SetAsset {
                item: "brand_asset/app-icon".to_owned(),
                slot: "content".to_owned(),
                path: "brand/app-icon.png".to_owned(),
            },
            Some("brand_asset/app-icon"),
            "The app icon’s picture: brand/app-icon.png (512 x 512).",
            11,
        ),
    ]));
    stage.click_tab("Inbox");
    stage.serve();
}

/// A timeline entry `ago` minutes back.
fn entry(
    seq: u64,
    ago: i64,
    actor: &str,
    origin: &str,
    summary: &str,
    keys: &[&str],
) -> TimelineEntry {
    TimelineEntry {
        seq,
        at: Timestamp::now() - Duration::minutes(ago),
        actor: actor.to_owned(),
        origin: origin.to_owned(),
        kind: TimelineKind::Mutation,
        summary: summary.to_owned(),
        keys: keys.iter().map(|key| (*key).to_owned()).collect(),
        undone: false,
    }
}

/// History with the model's changes on its timeline, beside a landed task.
fn history(stage: &mut Stage) {
    let task = fixtures::task(
        "t1",
        "Add the press kit page",
        "coder",
        polywright_core::TaskStatus::Succeeded,
        40,
    );
    let views = vec![kit::view(BRAND)];
    common::answer(
        stage,
        Startup {
            workspace: polywright_core::workspace::WorkspaceManifest { views },
            tasks: vec![task],
            ..Startup::default()
        },
    );
    stage.click("Close the Project Agent");
    stage.click_tab("History");
    stage.emit(Event::History(Vec::new()));
    let mut undone = entry(
        3,
        52,
        "user",
        "panel brand-assets",
        "Set /approved of brand_asset/app-icon",
        &["brand_asset/app-icon"],
    );
    undone.undone = true;
    stage.emit(Event::Timeline(vec![
        entry(
            9,
            2,
            "user",
            "panel brand-assets",
            "Set /rights_notes of brand_asset/honolulu-shoreline",
            &["brand_asset/honolulu-shoreline"],
        ),
        entry(
            8,
            6,
            "brand-asset-maker",
            "run run-12",
            "Created brand_asset/sunset-banner",
            &["brand_asset/sunset-banner"],
        ),
        entry(
            7,
            14,
            "external",
            "the file watcher",
            "brand/honolulu.png of brand_asset/honolulu-shoreline changed outside PolyWright",
            &["brand_asset/honolulu-shoreline"],
        ),
        TimelineEntry {
            kind: TimelineKind::Landed {
                task: "t1".to_owned(),
            },
            ..entry(5, 40, "coder", "task t1", "Landed the changes of t1", &[])
        },
        undone,
    ]));
    stage.settle();
    stage.click("Set /rights_notes of brand_asset/honolulu-shoreline");
}

/// A panel whose spec has problems, its Spec drawer open.
fn spec_error(stage: &mut Stage) {
    let model = studio::model();
    kit::open(stage, model, &[BROKEN]);
    // In a short window the problems push the drawer's toggle down: scroll
    // to it as a person would; opened, the drawer brings itself into view.
    if let Some(toggle) = stage.harness.query_all_by_label("Spec").next() {
        toggle.scroll_to_me();
    }
    stage.settle();
    stage.click("Spec");
    // Long enough for the drawer's scroll into view to finish.
    for _ in 0..6 {
        stage.settle();
    }
}

/// Settings > Workspace, where new panels' files go.
fn settings_workspace(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
    stage.click("Close the Project Agent");
    stage
        .harness
        .state_mut()
        .open_settings(Some(SettingsSection::Workspace));
    stage.settle();
}
