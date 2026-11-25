//! The components that show a file, as a kind's own panel draws them: each
//! scene is the automatic arrangement of one kind, compiled here the way
//! PolyWright compiles it, over a model that holds the kind.
//!
//! | Scene | Component | What it shows |
//! |---|---|---|
//! | `component-grid-paint` | `grid` | a tile map painted in place: its tiles, a thing to place for each kind its spec names, Erase and Select |
//! | `component-grid-place` | `grid` | the same, with a thing in hand |
//! | `component-grid-look` | `grid`, `paint` off | the map looked at only |
//! | `component-grid-empty` | `grid` | a map not made yet, which offers to start empty |
//! | `component-image-edit` | `image`, `edit` on | a picture with its paint tools |
//! | `component-image-look` | `image` | the same picture looked at only |
//! | `component-image-empty` | `image`, `edit` on | a picture not made yet |
//! | `component-image-select` | `image`, `select` on | a picture a part of which is dragged out |
//! | `component-audio-select` | `audio`, `select` on | a sound, playing and scrubbing as ever, a stretch of which is dragged out |
//! | `component-video-select` | `video`, `select` on | a clip, the same |
//! | `component-audio-empty` | `audio` | a sound not made yet |

use panel_spec::arrange::{self, ArrangeKind, ArrangeModel};
use polywright_context::kind::KindDef;
use serde_json::json;

use super::{Scene, kit};
use crate::art;
use crate::model::Model;
use crate::stage::Stage;

/// A set of tiles in one picture.
const TILE_SET: &str = r#"
id: tile-set
name: Tile set
fields: { type: object, properties: { name: { type: string } } }
parts:
  - name: sheet
    accepts: ["image/*"]
    contract: tile_sheet@1
    spec:
      tile_size: 16
      columns: 4
      tiles:
        - { name: grass, shape: fill }
        - { name: sand, shape: fill }
        - { name: water, shape: fill }
        - { name: stone, shape: fill }
"#;

/// A plan laid out in the set's tiles, with three kinds of thing placed on
/// it. `PAINT` is where its piece says whether it is painted.
const PLAN: &str = r#"
id: plan
name: Plan
fields:
  type: object
  properties:
    name: { type: string }
  PAINT
parts:
  - name: layout
    accepts: ["application/json"]
    contract: tile_map@1
    spec:
      width: 12
      height: 8
      tileset: tiles
      entities:
        - { name: entrance }
        - { name: exit }
        - { name: marker }
refs:
  - { name: tiles, kind: tile-set }
"#;

/// The plan's piece, looked at only.
const LOOKED_AT: &str =
    "x-pieces: { layout: { shown: { component: grid, options: { paint: false } } } }";

/// A picture. `EDIT` is where its piece says whether it is edited.
const PICTURE: &str = r#"
id: picture
name: Picture
fields:
  type: object
  properties:
    name: { type: string }
  EDIT
parts:
  - { name: art, accepts: ["image/*"] }
"#;

/// The picture's piece, edited in place.
const EDITED: &str = "x-pieces: { art: { shown: { component: image, options: { edit: true } } } }";

/// The picture's piece, a part of it dragged out.
const PART_OF_ART: &str =
    "x-pieces: { art: { shown: { component: image, options: { select: true } } } }";

/// A recording: one file, `PIECE`, of the type `TYPE`, a stretch of it
/// dragged out.
const RECORDING: &str = r#"
id: recording
name: Recording
fields:
  type: object
  properties:
    name: { type: string }
  x-pieces:
    sound: { shown: { component: audio, options: { select: true } } }
    clip: { shown: { component: video, options: { select: true } } }
parts:
  - { name: PIECE, accepts: ["TYPE"] }
"#;

/// The automatic panel of the kind `id` among `kinds`, as PolyWright
/// compiles it, as YAML.
fn own_panel(kinds: &[&str], id: &str) -> String {
    let kinds = kinds.iter().map(|text| {
        let kind: KindDef = panel_spec::yaml::from_yaml(text).expect("a kind");
        ArrangeKind {
            id: kind.id.to_string(),
            name: kind.name.clone(),
            pieces: kind.pieces(),
            ..ArrangeKind::default()
        }
    });
    let model = ArrangeModel {
        kinds: kinds.collect(),
        ..ArrangeModel::default()
    };
    let kind = model.kind(id).expect("the kind");
    let spec = arrange::compile(&arrange::automatic(kind, &model), &model)
        .expect("a kind's own panel compiles");
    panel_spec::yaml::to_yaml(&spec)
}

/// A plan's kind and the tile set's, the plan painted or (`look`) not, and
/// one plan: with `made`, 12 by 8 cells with three things on it.
fn plans(look: bool, made: bool) -> (Model, String) {
    let plan = PLAN.replace("PAINT", if look { LOOKED_AT } else { "" });
    let kinds = [TILE_SET, plan.as_str()];
    let model = Model::new(&kinds);
    let names = ["grass", "sand", "water", "stone"];
    model.create("tile-set", "ground", json!({"name": "Ground"}));
    model.asset(
        "tile-set/ground",
        "sheet",
        "tiles/ground.png",
        &art::png(&art::tile_sheet(&names)),
    );
    model.create("plan", "yard", json!({"name": "Yard"}));
    model.link("plan/yard", "tiles", "tile-set/ground");
    if made {
        let grid: Vec<Vec<&str>> = (0..8)
            .map(|row| {
                let tile = |col: usize| match (row, col) {
                    (0 | 7, _) | (_, 0 | 11) => "stone",
                    (3 | 4, 4..=7) => "water",
                    (2 | 5, 3..=8) => "sand",
                    _ => "grass",
                };
                (0..12).map(tile).collect()
            })
            .collect();
        let map = json!({
            "width": 12, "height": 8, "tileset": "ground", "grid": grid,
            "entities": [
                {"kind": "entrance", "x": 1, "y": 1},
                {"kind": "marker", "x": 6, "y": 2},
                {"kind": "exit", "x": 10, "y": 6}
            ]
        });
        let bytes = serde_json::to_vec_pretty(&map).expect("a map");
        model.asset("plan/yard", "layout", "plans/yard.json", &bytes);
    }
    (model, own_panel(&kinds, "plan"))
}

/// A recording's kind holding one file `piece` of the type `accepts`, and
/// one recording: with `bytes`, its file made.
fn recordings(piece: &str, accepts: &str, bytes: Option<(&str, Vec<u8>)>) -> (Model, String) {
    let kind = RECORDING.replace("PIECE", piece).replace("TYPE", accepts);
    let kinds = [kind.as_str()];
    let model = Model::new(&kinds);
    model.create("recording", "take", json!({"name": "First take"}));
    if let Some((path, bytes)) = bytes {
        model.asset("recording/take", piece, path, &bytes);
    }
    (model, own_panel(&kinds, "recording"))
}

/// A picture's kind, its piece told `how` it is shown, and one picture:
/// with `made`, a shoreline.
fn pictures_shown(how: &str, made: bool) -> (Model, String) {
    let picture = PICTURE.replace("EDIT", how);
    let kinds = [picture.as_str()];
    let model = Model::new(&kinds);
    model.create("picture", "shore", json!({"name": "Shore"}));
    if made {
        let art = art::png(&art::shoreline(320, 200));
        model.asset("picture/shore", "art", "pictures/shore.png", &art);
    }
    (model, own_panel(&kinds, "picture"))
}

/// A picture's kind, edited in place or (`look`) not, and one picture:
/// with `made`, a shoreline.
fn pictures(look: bool, made: bool) -> (Model, String) {
    pictures_shown(if look { "" } else { EDITED }, made)
}

/// Open the one panel of `made`.
fn open(stage: &mut Stage, (model, panel): (Model, String)) {
    kit::open(stage, model, &[&panel]);
}

/// The file components' scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::script("component-grid-paint", |stage| {
            open(stage, plans(false, true));
        }),
        Scene::script("component-grid-place", |stage| {
            open(stage, plans(false, true));
            stage.click("Place marker");
        }),
        Scene::script("component-grid-look", |stage| {
            open(stage, plans(true, true));
        }),
        Scene::script("component-grid-empty", |stage| {
            open(stage, plans(false, false));
        }),
        Scene::script("component-image-edit", |stage| {
            open(stage, pictures(false, true));
        }),
        Scene::script("component-image-look", |stage| {
            open(stage, pictures(true, true));
        }),
        Scene::script("component-image-empty", |stage| {
            open(stage, pictures(false, false));
        }),
        Scene::script("component-image-select", |stage| {
            open(stage, pictures_shown(PART_OF_ART, true));
        }),
        Scene::script("component-audio-select", |stage| {
            let sound = ("recordings/take.wav", art::wav());
            open(stage, recordings("sound", "audio/*", Some(sound)));
        }),
        Scene::script("component-video-select", |stage| {
            let clip = ("recordings/take.mp4", b"\0\0\0\x18ftypmp42".to_vec());
            open(stage, recordings("clip", "video/*", Some(clip)));
        }),
        Scene::script("component-audio-empty", |stage| {
            open(stage, recordings("sound", "audio/*", None));
        }),
    ]
}
