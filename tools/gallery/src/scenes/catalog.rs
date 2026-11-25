//! One scene per catalog view, each a small panel over Northstar's model
//! with the packs that view usually wears, so every view and pack is
//! drawn as a person would meet it.
//!
//! | Scene | View | Packs |
//! |---|---|---|
//! | `view-field-grid` | `view.field_grid` | `ctl.field_edit`, `ctl.annotate` |
//! | `view-field-grid-rows` | `view.field_grid` (a tile set's three tiles as rows) | `ctl.field_edit` |
//! | `view-field-grid-unset-cells` | `view.field_grid` (rows leaving a number, a number with a default and a tick box unset) | `ctl.field_edit` |
//! | `view-field-grid-where` | `view.field_grid` (links that take only some items: none held, two, one flagged) | `ctl.field_edit` |
//! | `view-item-card` | `view.item_card` | `ctl.invoke` |
//! | `view-table-long` | `view.table` (42 rows) | `ctl.select`, `ctl.arrange`, `ctl.copy` (in each row's menu) |
//! | `view-table-caption` | `view.table` (a size column, a caption) | — |
//! | `view-table-unnamed` | `view.table` (themes led by a name none holds; defaults for unset fields) | — |
//! | `view-table-files` | `view.table` (the project's files: path and size) | — |
//! | `view-gallery` | `view.gallery` | `ctl.select`, `ctl.arrange`, `ctl.copy` (in each card's menu) |
//! | `view-text-doc` | `view.text_doc` (prose and code) | `ctl.text_edit` |
//! | `view-text-doc-formats` | `view.text_doc` (a screenplay, Markdown and plain text, each headed by its field) | — |
//! | `view-text-doc-empty` | `view.text_doc` (the same three with nothing written: the hint to write by, and the empty page) | `ctl.text_edit` |
//! | `view-image-canvas` | `view.image_canvas` | `ctl.navigate`, `ctl.pixel_edit` |
//! | `view-sprite-sheet` | `view.sprite_sheet` | `ctl.transport` |
//! | `view-animation` | `view.animation` | `ctl.transport` |
//! | `view-animation-whole` | `view.animation` (`show: both`: a sprite's sheet over its frames played, as `image.frames` compiles) | `ctl.transport`, `ctl.navigate` |
//! | `view-tile-set` | `view.tile_set` (a tile set's named tiles; beside it, a set whose sheet isn't made) | — |
//! | `view-tile-grid` | `view.tile_grid` | `ctl.tile_paint`, `ctl.navigate` |
//! | `view-lanes` | `view.lanes` | `ctl.arrange`, `ctl.select_region`, `ctl.transport` |
//! | `view-graph` | `view.graph` | `ctl.navigate`, `ctl.select` |
//! | `view-diagram` | `view.diagram` | `ctl.navigate` |
//! | `view-chart` | `view.chart` (line and bar) | — |
//! | `view-audio` | `view.audio` | `ctl.transport`, `ctl.select_region` |
//! | `view-video` | `view.video` | `ctl.transport` |
//! | `view-model3d` | `view.model3d` | — |
//! | `view-tree` | `view.tree` | `ctl.navigate` |
//! | `view-log` | `view.log` | — |
//! | `view-preview-frame` | `view.preview_frame` | `ctl.run` |
//! | `view-web` | `view.web` | `ctl.web_bridge` |
//! | `view-command` | `view.command` | `ctl.run` |
//! | `view-agent-status` | `view.agent_status` | `ctl.create` (header) |
//! | `panel-can-update` | `view.table` in a panel an older build compiled from its arrangement: the notice that it can be updated, with its one button | — |
//! | `make-status` | `view.table` under an agent's button that says where its agent stands (`status: true`, as an arrangement's `action` area compiles): working on a task the button did not start | `ctl.invoke` (header), `ctl.select` |
//! | `view-gallery-tiles` | `view.gallery` (one tile set's sheet, as its tiles) | — |
//! | `view-gallery-items` | `view.gallery` (tile sets as a list: one card each, the sheet whole over its name) | — |
//! | `view-file` | `view.file` (a text file, a PDF, a file not made yet) | — |

use panel_spec::slice::Mutation;
use serde_json::json;

use super::Scene;
use super::kit::{self, single};
use crate::studio;

/// A scene of the one-panel spec `yaml` over Northstar's model.
fn scene(name: &'static str, yaml: String) -> Scene {
    Scene::script(name, move |stage| {
        let model = studio::model();
        kit::open(stage, model, &[&yaml]);
    })
}

/// A tile set's form, its tiles a table of rows to edit: live run
/// 2026-11-10's tile set showed its tiles as an empty line nobody could
/// fill. The kind gives its sheet `tile_sheet@1`, whose spec's tiles each
/// item gives as a field.
fn tile_rows() -> Scene {
    Scene::script("view-field-grid-rows", |stage| {
        let kind = r#"
id: tileset
name: Tile set
fields: { type: object, properties: { title: { type: string } } }
parts:
  - name: sheet
    accepts: ["image/*"]
    contract: tile_sheet@1
    spec: { tile_size: 16, columns: 4 }
"#;
        let model = crate::model::Model::new(&[kind]);
        model.create(
            "tileset",
            "pond",
            json!({
                "title": "Pond",
                "tiles": [
                    {"name": "grass", "shape": "fill", "look": "Short meadow grass, a few darker blades"},
                    {"name": "water", "shape": "fill", "look": "Still pond water with a soft ripple"},
                    {"name": "lily_pad", "shape": "subject", "look": "A round lily pad with one pink flower"}
                ]
            }),
        );
        let yaml = kit::single(
            "tileset-form",
            "Tile set",
            "view.field_grid",
            "{ item: tileset/pond }",
            "    controllers: [ctl.field_edit]\n",
        );
        kit::open(stage, model, &[&yaml]);
    })
}

/// A character's states as rows, two of them leaving out what the kind
/// has a default for or nothing at all (#337): the unset whole number (at
/// least 1, no default) shows empty, not as its least, the unset number
/// shows its default, and the unset tick box shows its default of on. The
/// last row sets them all. A number field of the form, also unset, shows
/// empty above.
fn unset_cells() -> Scene {
    Scene::script("view-field-grid-unset-cells", |stage| {
        let kind = r#"
id: character
name: Character
fields:
  type: object
  properties:
    title: { type: string }
    fps: { type: integer, minimum: 1, description: Frames per second of a state with none of its own }
    states:
      type: array
      items:
        type: object
        x-order: [name, frames, fps, speed, loop]
        properties:
          name: { type: string }
          frames: { type: integer, minimum: 1 }
          fps: { type: integer, minimum: 1 }
          speed: { type: number, default: 1.5 }
          loop: { type: boolean, default: true }
"#;
        let model = crate::model::Model::new(&[kind]);
        model.create(
            "character",
            "hero",
            json!({
                "title": "Hero",
                "states": [
                    {"name": "idle", "frames": 4},
                    {"name": "walk", "frames": 6},
                    {"name": "jump", "frames": 3, "fps": 12, "speed": 2.5, "loop": false}
                ]
            }),
        );
        let yaml = kit::single(
            "character-form",
            "Character",
            "view.field_grid",
            "{ item: character/hero }",
            "    controllers: [ctl.field_edit]\n",
        );
        kit::open(stage, model, &[&yaml]);
    })
}

/// A panel compiled from its arrangement by an older build, as the
/// worker lists it: it says it can be updated, and does nothing until its
/// button is pressed.
fn can_update() -> Scene {
    Scene::script("panel-can-update", |stage| {
        use polywright_core::worker::{HostedPanel, PanelEvent};
        let yaml = single(
            "assets-older",
            "Brand assets",
            "view.table",
            "{ items: [brand_asset] }",
            "    props: { columns: [title] }\n",
        );
        kit::open(stage, studio::model(), &[&yaml]);
        let older = HostedPanel {
            can_update: true,
            ..studio::model().hosted(&yaml)
        };
        stage.emit(polywright_core::Event::Panel(PanelEvent::Listed(vec![
            older,
        ])));
    })
}

/// An agent's button above a list, as an arrangement's `action` area
/// compiles it, while the agent works on a task started elsewhere: the
/// button says so beside it, with no status view on the panel.
fn make_status() -> Scene {
    Scene::script("make-status", |stage| {
        let model = studio::model();
        let yaml = "panel_id: assets-made\ntitle: \"Brand assets\"\nlayout: { single: list }\nselections:\n  asset: { kind: brand_asset, default: first }\nheader:\n  - controllers: [{ pack: ctl.invoke, agent: brand-asset-maker, item: $asset, prompt: \"Work on {{item.title}}.\", label: Generate picture, tip: Brand Asset Maker, status: true }]\ncomponents:\n  - slot: list\n    component: view.table\n    bind: { items: [brand_asset] }\n    props: { columns: [title] }\n    controllers: [{ pack: ctl.select, into: asset }]\n";
        kit::open(stage, model, &[yaml]);
        let working = crate::fixtures::task(
            "t1",
            "Draw the spring banner",
            "brand-asset-maker",
            polywright_core::TaskStatus::Running { stage: None },
            2,
        );
        stage.emit(polywright_core::Event::Tasks(vec![working]));
    })
}

/// A tile set as its named tiles, and beside it a set whose sheet isn't
/// made yet: the empty state of `image.tiles`.
fn tile_sets() -> Scene {
    Scene::script("view-tile-set", |stage| {
        let model = studio::model();
        model.create("tile-set", "dunes", json!({"name": "Dunes"}));
        let yaml = "panel_id: tile-sets-cut\ntitle: \"Tile sets\"\nlayout: { split: { direction: horizontal, a: beach, b: dunes } }\ncomponents:\n  - slot: beach\n    component: view.tile_set\n    bind: { item: tile-set/beach, asset: sheet }\n  - slot: dunes\n    component: view.tile_set\n    bind: { item: tile-set/dunes, asset: sheet }\n";
        kit::open(stage, model, &[yaml]);
    })
}

/// Three meetings' forms, whose reviewers are people who review or lead
/// and whose chair leads (#269: a link offered every item of its kind, and
/// drew them as if held). The first holds nothing, the second two
/// reviewers and its chair, the third a reviewer who has since become an
/// author and a chair who doesn't lead: kept, and flagged.
fn ref_where() -> Scene {
    Scene::script("view-field-grid-where", |stage| {
        let person = r#"
id: person
name: Person
fields:
  type: object
  properties:
    name: { type: string }
    role: { type: string, enum: [author, reviewer, lead], default: author }
"#;
        let meeting = r#"
id: meeting
name: Meeting
fields: { type: object, properties: { title: { type: string } }, x-order: [title] }
refs:
  - name: reviewers
    kind: person
    many: true
    description: Who reviews what the meeting decides.
    where: { role: [reviewer, lead] }
  - name: chair
    kind: person
    description: Who runs it.
    where: { role: lead }
"#;
        let model = crate::model::Model::new(&[person, meeting]);
        for (id, name, role) in [
            ("ada", "Ada Okafor", "lead"),
            ("bo", "Bo Lindqvist", "reviewer"),
            ("cy", "Cy Park", "reviewer"),
            ("dee", "Dee Moreau", "reviewer"),
            ("eli", "Eli Santos", "author"),
        ] {
            model.create("person", id, json!({"name": name, "role": role}));
        }
        for (id, title) in [
            ("kickoff", "Kickoff"),
            ("design-review", "Design review"),
            ("launch-check", "Launch check"),
        ] {
            model.create("meeting", id, json!({"title": title}));
        }
        model.link("meeting/design-review", "reviewers", "person/bo");
        model.link("meeting/design-review", "reviewers", "person/cy");
        model.link("meeting/design-review", "chair", "person/ada");
        model.link("meeting/launch-check", "reviewers", "person/dee");
        model.link("meeting/launch-check", "reviewers", "person/cy");
        model.link("meeting/launch-check", "chair", "person/ada");
        // Dee moves to writing, and Ada hands the lead to no one: both are
        // kept where they are linked, and flagged.
        for (who, role) in [("person/dee", "author"), ("person/ada", "reviewer")] {
            model.apply(Mutation::SetField {
                item: who.to_owned(),
                path: "/role".to_owned(),
                value: json!(role),
            });
        }
        let form = |slot: &str, item: &str| {
            format!(
                "  - slot: {slot}\n    component: view.field_grid\n    bind: {{ item: meeting/{item} }}\n    props: {{ fields: [title, reviewers, chair] }}\n    controllers: [ctl.field_edit]\n"
            )
        };
        let yaml = format!(
            "panel_id: meetings\ntitle: \"Meetings\"\nlayout: {{ split: {{ direction: horizontal, ratio: 0.33, a: empty, b: {{ split: {{ direction: horizontal, a: held, b: flagged }} }} }} }}\ncomponents:\n{}{}{}",
            form("empty", "kickoff"),
            form("held", "design-review"),
            form("flagged", "launch-check"),
        );
        kit::open(stage, model, &[&yaml]);
    })
}

/// A table led by `name` over themes saved with a `title` (or nothing but
/// a mood), and a `hp` that one hero never set (#313): each row says which
/// item it is, and an unset cell shows the kind's default, as the form does.
fn unnamed() -> Scene {
    Scene::script("view-table-unnamed", |stage| {
        let hero = r#"
id: hero
name: Hero
fields:
  type: object
  properties:
    title: { type: string }
    hp: { type: integer, default: 100 }
    mana: { type: integer, default: 50 }
"#;
        let theme = r#"
id: theme
name: Theme
fields:
  type: object
  properties:
    name: { type: string }
    mood: { type: string }
"#;
        let model = crate::model::Model::new(&[hero, theme]);
        model.create("theme", "dusk", json!({"title": "Dusk", "mood": "calm"}));
        model.create("theme", "dawn", json!({"mood": "bright"}));
        model.create("hero", "ann", json!({"title": "Ann"}));
        model.create("hero", "bob", json!({"title": "Bob", "hp": 70, "mana": 20}));
        let yaml = "panel_id: roster\ntitle: \"Roster\"\nlayout: { split: { direction: vertical, ratio: 0.5, a: themes, b: heroes } }\ncomponents:\n  - slot: themes\n    component: view.table\n    bind: { items: [theme] }\n    props: { columns: [name, mood] }\n  - slot: heroes\n    component: view.table\n    bind: { items: [hero] }\n    props: { columns: [title, hp, mana] }\n";
        kit::open(stage, model, &[yaml]);
    })
}

/// The project's files, listed by path and size: the path says which file
/// a row is, so the table leads with it and adds no Title column.
fn files() -> Scene {
    Scene::script("view-table-files", |stage| {
        let model = crate::model::Model::new(&[]);
        for (path, size) in [
            ("src/main.rs", 4_812),
            ("src/player.rs", 2_304),
            ("assets/hero.png", 18_432),
            ("README.md", 960),
        ] {
            model.file(path, &vec![b'x'; size]);
        }
        let yaml = "panel_id: files\ntitle: \"Files\"\nlayout: { single: list }\ncomponents:\n  - slot: list\n    component: view.table\n    bind: { items: [file] }\n    props: { columns: [path, size] }\n";
        kit::open(stage, model, &[yaml]);
    })
}

/// A beat of a film: a screenplay, a summary in Markdown and plain notes,
/// each with a hint for whoever fills it in.
const BEAT: &str = r#"
id: beat
name: Beat
fields:
  type: object
  properties:
    title: { type: string }
    script: { type: string, title: Screenplay, format: textarea }
    summary: { type: string, format: textarea }
    notes: { type: string, title: "Director's notes", format: textarea }
  x-pieces:
    script: { hint: "Write the scene: INT. or EXT., then who does and says what" }
    summary: { hint: "What happens, in a line or two" }
    notes: { hint: "Anything the crew should know" }
"#;

/// A beat's three texts side by side, each in its format; the screenplay
/// and the notes take `controllers` (YAML, or nothing for read-only).
fn beat_panel(id: &str, title: &str, item: &str, controllers: &str) -> String {
    format!(
        "panel_id: {id}\ntitle: \"{title}\"\nlayout: {{ grid: {{ rows: 1, cols: 3, cells: [script, summary, notes] }} }}\ncomponents:\n  - slot: script\n    component: view.text_doc\n    bind: {{ item: {item} }}\n    props: {{ field: script, format: screenplay }}\n{controllers}  - slot: summary\n    component: view.text_doc\n    bind: {{ item: {item} }}\n    props: {{ field: summary }}\n  - slot: notes\n    component: view.text_doc\n    bind: {{ item: {item} }}\n    props: {{ field: notes, format: plain }}\n{controllers}"
    )
}

/// `view.text_doc` in each format, written and with nothing written yet.
fn text_formats() -> [Scene; 2] {
    let model = || {
        let model = crate::model::Model::new(&[BEAT]);
        model.create(
            "beat",
            "opening",
            json!({
                "title": "Opening",
                "script": "INT. LIGHTHOUSE - NIGHT\n\nRain on the glass. MARA climbs the last steps, lamp in hand.\n\nMARA\n(calling up)\nJon? The light's out.\n\nJON (O.S.)\nI know. Come and see why.\n\nShe stops at the door.\n\nCUT TO:\n\nEXT. SHORE - CONTINUOUS\n\nA boat with no lights, drifting in.",
                "summary": "## Opening\n\nMara finds the lamp **dark** and Jon already at the top.\n\n- Sets up the boat\n- First mention of the keeper's log\n\nReference: [how lighthouses work](https://example.com/lighthouses).",
                "notes": "Shoot at dusk, not night: the rain needs backlight.\n* two lamps *\nKeep the stairs wet.",
            }),
        );
        model.create("beat", "blank", json!({"title": "Untitled beat"}));
        model
    };
    [
        Scene::script("view-text-doc-formats", move |stage| {
            let yaml = beat_panel("beat", "Opening", "beat/opening", "");
            kit::open(stage, model(), &[&yaml]);
        }),
        Scene::script("view-text-doc-empty", move |stage| {
            let edit = "    controllers: [ctl.text_edit]\n";
            let yaml = beat_panel("blank", "Untitled beat", "beat/blank", edit);
            kit::open(stage, model(), &[&yaml]);
        }),
    ]
}

/// Every view's scene.
pub fn scenes() -> Vec<Scene> {
    let [text_formats, text_empty] = text_formats();
    vec![
        scene(
            "view-field-grid",
            single(
                "asset-fields",
                "Asset details",
                "view.field_grid",
                "{ item: brand_asset/honolulu-shoreline }",
                "    controllers: [ctl.field_edit, ctl.annotate]\n",
            ),
        ),
        scene(
            "view-item-card",
            single(
                "asset-card",
                "Asset card",
                "view.item_card",
                "{ item: brand_asset/honolulu-shoreline }",
                "    controllers: [{ pack: ctl.invoke, agent: brand-asset-maker, prompt: \"Rework {{item.title}}\", label: \"Ask the maker\" }]\n",
            ),
        ),
        scene(
            "view-table-long",
            "panel_id: issues\ntitle: \"Issues\"\nlayout: { single: list }\nselections:\n  issue: { kind: issue, cardinality: one, default: first }\ncomponents:\n  - slot: list\n    component: view.table\n    bind: { items: [issue] }\n    props: { columns: [title, status, owner, points] }\n    controllers: [{ pack: ctl.select, into: issue }, ctl.arrange, { pack: ctl.copy, rows: true, select: issue }]\n".to_owned(),
        ),
        scene(
            "view-table-caption",
            "panel_id: downloads\ntitle: \"Downloads\"\nlayout: { single: list }\ncomponents:\n  - slot: list\n    component: view.table\n    bind: { items: [download] }\n    props:\n      columns: [name, size]\n      caption: \"Owner unavailable: the download kind has no owner field\"\n".to_owned(),
        ),
        files(),
        unnamed(),
        tile_rows(),
        unset_cells(),
        ref_where(),
        scene(
            "view-gallery",
            single(
                "asset-gallery",
                "Brand gallery",
                "view.gallery",
                "{ items: [brand_asset] }",
                "    props: { asset: content, caption: title }\n    controllers: [ctl.arrange, { pack: ctl.copy, rows: true }]\n",
            ),
        ),
        scene(
            "view-text-doc",
            "panel_id: notes\ntitle: \"Notes\"\nlayout: { split: { direction: horizontal, a: prose, b: code } }\ncomponents:\n  - slot: prose\n    component: view.text_doc\n    bind: { item: note/launch-plan }\n    props: { field: body }\n    controllers: [ctl.text_edit]\n  - slot: code\n    component: view.text_doc\n    bind: { item: note/sync-flow }\n    props: { field: body, language: mermaid }\n".to_owned(),
        ),
        text_formats,
        text_empty,
        scene(
            "view-image-canvas",
            single(
                "canvas",
                "Shoreline",
                "view.image_canvas",
                "{ item: brand_asset/honolulu-shoreline, asset: content }",
                "    controllers: [ctl.navigate, ctl.pixel_edit]\n",
            ),
        ),
        scene(
            "view-sprite-sheet",
            single(
                "frames",
                "Slime frames",
                "view.sprite_sheet",
                "{ linked: [sprite/slime, frames] }",
                "    controllers: [ctl.transport]\n",
            ),
        ),
        scene(
            "view-animation",
            single(
                "slime-play",
                "Slime bounce",
                "view.animation",
                "{ linked: [sprite/slime, frames] }",
                "    props: { fps: 8 }\n    controllers: [ctl.transport]\n",
            ),
        ),
        scene(
            "view-animation-whole",
            single(
                "slime-whole",
                "Slime",
                "view.animation",
                "{ item: sprite/slime, asset: sprite }",
                "    props: { show: both }\n    controllers: [ctl.transport, ctl.navigate]\n",
            ),
        ),
        tile_sets(),
        make_status(),
        can_update(),
        scene(
            "view-tile-grid",
            single(
                "beach",
                "Beach map",
                "view.tile_grid",
                "{ item: level/beach }",
                "    props: { cells_from: grid, tiles_via_link: tiles }\n    controllers: [ctl.tile_paint, ctl.navigate]\n",
            ),
        ),
        scene(
            "view-lanes",
            "panel_id: cues\ntitle: \"Cue sheet\"\nlayout: { single: lanes }\nselections:\n  span: { of: lanes, shape: time_range }\ncomponents:\n  - slot: lanes\n    component: view.lanes\n    bind: { items: [cue] }\n    controllers: [ctl.arrange, ctl.transport, { pack: ctl.select_region, into: span }]\n".to_owned(),
        ),
        scene(
            "view-graph",
            "panel_id: cast\ntitle: \"Cast\"\nlayout: { single: graph }\nselections:\n  who: { kind: character, cardinality: one, default: none }\ncomponents:\n  - slot: graph\n    component: view.graph\n    bind: { items: [character] }\n    controllers: [ctl.navigate, { pack: ctl.select, into: who }]\n".to_owned(),
        ),
        scene(
            "view-diagram",
            single(
                "sync",
                "How sync works",
                "view.diagram",
                "{ field: [note/sync-flow, /body] }",
                "    controllers: [ctl.navigate]\n",
            ),
        ),
        scene(
            "view-chart",
            "panel_id: growth\ntitle: \"Growth\"\nlayout: { split: { direction: vertical, a: line, b: bars } }\ncomponents:\n  - slot: line\n    component: view.chart\n    bind: { items: [metric] }\n    props: { kind: line, x: day, y: [visits] }\n  - slot: bars\n    component: view.chart\n    bind: { items: [metric] }\n    props: { kind: bar, x: day, y: [signups] }\n".to_owned(),
        ),
        scene(
            "view-audio",
            "panel_id: theme\ntitle: \"Main theme\"\nlayout: { single: wave }\nselections:\n  span: { of: wave, shape: time_range }\ncomponents:\n  - slot: wave\n    component: view.audio\n    bind: { item: sound/theme, asset: content }\n    controllers: [ctl.transport, { pack: ctl.select_region, into: span }]\n".to_owned(),
        ),
        scene(
            "view-video",
            single(
                "trailer",
                "Launch trailer",
                "view.video",
                "{ item: video/trailer, asset: content }",
                "    controllers: [ctl.transport]\n",
            ),
        ),
        scene(
            "view-model3d",
            single(
                "boat",
                "Outrigger canoe",
                "view.model3d",
                "{ item: mesh/boat, asset: content }",
                "",
            ),
        ),
        scene(
            "view-tree",
            single(
                "docs",
                "Docs",
                "view.tree",
                "{ items: [page] }",
                "    props: { path: path }\n    controllers: [ctl.navigate]\n",
            ),
        ),
        scene(
            "view-log",
            single("changes", "Changes", "view.log", "{ log: { limit: 30 } }", ""),
        ),
        scene(
            "view-preview-frame",
            single(
                "preview",
                "Live preview",
                "view.preview_frame",
                "{ item: command/tests }",
                "    props: { command: command/tests }\n    controllers: [ctl.run]\n",
            ),
        ),
        scene(
            "view-web",
            single(
                "site",
                "Press kit page",
                "view.web",
                "{ item: brand_asset/primary-logo }",
                "    props: { entry: site/press.html }\n    controllers: [{ pack: ctl.web_bridge, emits: [SetField] }]\n",
            ),
        ),
        scene(
            "view-command",
            single(
                "checks",
                "Checks",
                "view.command",
                "{ item: command/tests }",
                "    controllers: [ctl.run]\n",
            ),
        ),
        scene(
            "view-agent-status",
            "panel_id: maker\ntitle: \"Brand Asset Maker\"\nlayout: { single: status }\nheader:\n  - controllers: [{ pack: ctl.create, kind: brand_asset }]\ncomponents:\n  - slot: status\n    component: view.agent_status\n    bind: { item: agent/brand-asset-maker }\n".to_owned(),
        ),
        scene(
            "view-gallery-tiles",
            single(
                "beach-tiles",
                "Beach tiles",
                "view.gallery",
                "{ item: tile-set/beach, asset: sheet }",
                "",
            ),
        ),
        scene(
            "view-gallery-items",
            single(
                "tile-sets",
                "Tile sets",
                "view.gallery",
                "{ items: [tile-set] }",
                "    props: { asset: sheet, cards: items }\n",
            ),
        ),
        scene(
            "view-file",
            "panel_id: handouts\ntitle: \"Handouts\"\nlayout: { split: { direction: horizontal, a: changelog, b: { split: { direction: vertical, a: guide, b: kit } } } }\ncomponents:\n  - slot: changelog\n    component: view.file\n    bind: { item: download/changelog-txt, asset: file }\n    props: { label: Changelog }\n  - slot: guide\n    component: view.file\n    bind: { item: download/brand-guide-pdf, asset: file }\n    props: { label: Brand guide }\n  - slot: kit\n    component: view.file\n    bind: { item: download/press-kit-zip, asset: file }\n".to_owned(),
        ),
    ]
}
