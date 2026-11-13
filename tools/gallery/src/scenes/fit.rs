//! Panels fitting their window: content with a natural height shown whole,
//! lists taking what is left, and a panel taller than its window scrolling
//! once, as a whole. Media over a long form, a list with a note and busy
//! rows beside a form, tabs holding a split under their buttons, a sprite
//! editor over its fields, and three forms that need more than the window.
//! Each is rendered at every size; the gallery fails one that cuts
//! anything off.

use std::collections::BTreeMap;
use std::sync::Arc;

use eframe::egui::Ui;
use panel_egui::{PanelHost, PanelView, Registry, Theme, ViewHost};
use panel_spec::action::{Action, ActionKey, ActionState};
use panel_spec::binding::ItemRef;
use panel_spec::presets::PresetLayers;
use panel_spec::slice::{ModelSlice, SliceItem, ViewState};
use panel_spec::{Binding, Catalog, Source, parse_panel};
use serde_json::{Value, json};

use super::{Kind, Scene, kit};
use crate::art;
use crate::model::Model;
use crate::studio;

/// The mascots' kind: an animated sprite with eight fields, one of them
/// a long description.
const MASCOT: &str = r#"
id: sprite
name: Mascot
identity: [name]
fields:
  type: object
  properties:
    name: { type: string }
    role: { type: string }
    description: { type: string, format: textarea }
    greeting: { type: string }
    height: { type: integer, minimum: 16, maximum: 128 }
    colour: { type: string }
    page: { type: string }
    mood: { enum: [calm, cheerful, sorry] }
parts:
  - name: sprite
    accepts: ["image/*", "application/json"]
    many: false
    description: "The animated sprite: its index and one sheet."
    contract: "sprite_animation@1"
    spec:
      alpha: true
      facing: right
      fps: 8
      frame_size: "32x32"
      pixel_art: true
      states:
        - { name: bounce, frames: 4, loop: true }
"#;

/// A help centre's two mascots, the first with a long description.
fn mascots() -> Model {
    let m = Model::new(&[MASCOT]);
    // Each mascot's index names its own key pose and sheet.
    let index = |id: &str| {
        json!({
            "frame_size": "32x32", "fps": 8, "storage": "sheet",
            "sheet": format!("{id}-sheet.png"), "key": format!("{id}-key.png"),
            "states": [{"name": "bounce", "loop": true,
                        "frames": [{"x": 0, "y": 0}, {"x": 32, "y": 0}, {"x": 64, "y": 0}, {"x": 96, "y": 0}]}]
        })
    };
    for (id, fields) in [
        (
            "pip",
            json!({"name": "Pip", "role": "Help centre guide", "greeting": "Hi! Looking for something?",
                   "description": "A soft green blob who greets visitors on the help pages. Pip \
                    bounces gently while a page loads, points at the search box when someone \
                    seems lost, and nods when a question is answered. Keep the bounce small \
                    and calm so it never pulls the eye from what the visitor is reading, and \
                    make every loop end where it starts so it can repeat without a jump.",
                   "height": 48, "colour": "Soft green", "page": "Help centre home", "mood": "cheerful"}),
        ),
        (
            "tally",
            json!({"name": "Tally", "role": "Error pages", "greeting": "That page moved.",
                   "description": "Shrugs, kindly.", "height": 32, "colour": "Grey",
                   "page": "Not found", "mood": "sorry"}),
        ),
    ] {
        let paths = ["json", "key.png", "sheet.png"].map(|end| match end {
            "json" => format!("mascots/{id}.json"),
            _ => format!("mascots/{id}-{end}"),
        });
        m.sprite(
            id,
            fields,
            vec![
                (&paths[0], index(id).to_string().into_bytes()),
                (&paths[1], art::png(&art::slime(0))),
                (&paths[2], art::png(&art::sheet(4, art::slime))),
            ],
        );
    }
    m
}

/// A list of mascots beside the picked one's sheet and its playback, over
/// its eight fields.
const MEDIA_OVER_FORM: &str = r#"
panel_id: mascots
title: "Mascots"
layout:
  split:
    direction: horizontal
    ratio: 0.28
    a: list
    b:
      split:
        direction: vertical
        ratio: 0.6
        a: { split: { direction: horizontal, ratio: 0.55, a: sheet, b: playback } }
        b: fields
selections:
  mascot: { kind: sprite, cardinality: one, default: first }
components:
  - slot: list
    component: view.table
    bind: { items: [sprite] }
    props:
      caption: "Mascots appear on the help pages; their fields are notes for whoever draws them."
      columns: [name, role, "part_status:sprite"]
    controllers: [{ pack: ctl.select, into: mascot }]
  - slot: sheet
    component: view.image_canvas
    bind: { item: $mascot, asset: sprite }
    controllers: [ctl.navigate]
  - slot: playback
    component: view.animation
    bind: { item: $mascot, asset: sprite }
    props: { state: bounce }
    controllers: [ctl.transport]
  - slot: fields
    component: view.field_grid
    bind: { item: $mascot }
    props: { fields: [name, role, description, greeting, height, colour, page, mood] }
    controllers: [ctl.field_edit]
"#;

/// A sprite editor: the sheet on its canvas beside its frames over its
/// playback, all over the sprite's fields.
const SPRITE_OVER_FORM: &str = r#"
panel_id: mascot-editor
title: "Pip"
layout:
  split:
    direction: vertical
    ratio: 0.6
    a:
      split:
        direction: horizontal
        ratio: 0.5
        a: canvas
        b: { split: { direction: vertical, ratio: 0.5, a: frames, b: play } }
    b: fields
components:
  - slot: canvas
    component: view.image_canvas
    bind: { item: sprite/pip, asset: sprite }
    controllers: [ctl.navigate]
  - slot: frames
    component: view.sprite_sheet
    bind: { item: sprite/pip, asset: sprite }
  - slot: play
    component: view.animation
    bind: { item: sprite/pip, asset: sprite }
    controllers: [ctl.transport]
  - slot: fields
    component: view.field_grid
    bind: { item: sprite/pip }
    props: { fields: [name, role, greeting, height, colour, page, mood] }
    controllers: [ctl.field_edit]
"#;

/// Tabs in the top of a split, the first holding a list beside the picked
/// asset's card with a button scoped to it, over the icon's fields.
const TABS_OVER_FORM: &str = r#"
panel_id: brand-kit
title: "Brand kit"
selections:
  asset: { kind: brand_asset, cardinality: one, default: first }
header:
  - controllers: [{ pack: ctl.invoke, agent: brand-asset-maker, item: $asset, label: Redraw, prompt: "Redraw {{item.title}}" }]
layout:
  split:
    direction: vertical
    ratio: 0.55
    a:
      tabs:
        - { title: Assets, content: { split: { direction: horizontal, ratio: 0.5, a: list, b: card } } }
        - { title: Plan, content: plan }
    b: fields
components:
  - slot: list
    component: view.table
    bind: { items: [brand_asset] }
    props: { columns: [title, type] }
    controllers: [{ pack: ctl.select, into: asset }]
  - slot: card
    component: view.item_card
    bind: { item: $asset }
  - slot: plan
    component: view.text_doc
    bind: { item: note/launch-plan }
    props: { field: body }
  - slot: fields
    component: view.field_grid
    bind: { item: brand_asset/app-icon }
    controllers: [ctl.field_edit]
"#;

/// Three assets' fields, one over the other: more than a short window.
const TALLER_THAN_WINDOW: &str = r#"
panel_id: assets
title: "Assets"
layout:
  split:
    direction: vertical
    a: first
    b: { split: { direction: vertical, a: second, b: third } }
components:
  - slot: first
    component: view.field_grid
    bind: { item: brand_asset/honolulu-shoreline }
    controllers: [ctl.field_edit]
  - slot: second
    component: view.field_grid
    bind: { item: brand_asset/primary-logo }
    controllers: [ctl.field_edit]
  - slot: third
    component: view.field_grid
    bind: { item: brand_asset/app-icon }
    controllers: [ctl.field_edit]
"#;

/// A list of assets with a note under it, two rows being redrawn, beside
/// one asset's fields.
const LIST_BESIDE_FORM: &str = r#"
panel_id: board
title: "Board"
layout: { split: { direction: horizontal, ratio: 0.5, a: list, b: fields } }
components:
  - slot: list
    component: view.table
    bind: { items: [brand_asset] }
    props:
      caption: "Rights notes are checked by the legal team each quarter; a row being redrawn says so."
      columns: [title, rights_notes]
  - slot: fields
    component: view.field_grid
    bind: { item: brand_asset/primary-logo }
    controllers: [ctl.field_edit]
"#;

/// The scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::script("fit-media-over-form", |stage| {
            kit::open(stage, mascots(), &[MEDIA_OVER_FORM]);
        }),
        Scene {
            name: "fit-list-beside-form",
            kind: Kind::Ui(list_beside_form),
            shows_cut: false,
        },
        Scene::script("fit-tabs-over-form", |stage| {
            kit::open(stage, studio::model(), &[TABS_OVER_FORM]);
        }),
        Scene::script("fit-sprite-over-form", |stage| {
            kit::open(stage, mascots(), &[SPRITE_OVER_FORM]);
        }),
        Scene::script("fit-taller-than-window", |stage| {
            kit::open(stage, studio::model(), &[TALLER_THAN_WINDOW]);
        }),
    ]
}

/// An in-memory host: items by key, and the agents' work on them.
struct Host {
    items: BTreeMap<String, SliceItem>,
    actions: Vec<Action>,
}

impl ViewHost for Host {
    fn actions(&self) -> &[Action] {
        &self.actions
    }
}

impl PanelHost for Host {
    fn resolve(&self, binding: &Binding, _state: &ViewState) -> ModelSlice {
        match &binding.source {
            Source::Item(ItemRef::Key(key)) => match self.items.get(key) {
                Some(item) => ModelSlice::Item { item: item.clone() },
                None => ModelSlice::Pending,
            },
            _ => ModelSlice::Collection {
                items: self.items.values().cloned().collect(),
            },
        }
    }
}

/// The board's assets: four, the logo's rights note long.
fn assets() -> BTreeMap<String, SliceItem> {
    [
        (
            "primary-logo",
            "Primary logo",
            "Ours, registered in every market we sell in",
        ),
        ("app-icon", "App icon", "Ours"),
        (
            "honolulu",
            "Honolulu shoreline reference",
            "Licensed from Kai Photo Co. through 2027",
        ),
        ("pattern", "Wave pattern", "Ours"),
    ]
    .into_iter()
    .map(|(id, title, notes)| {
        let mut item = SliceItem::new("brand_asset", id);
        if let Value::Object(fields) =
            json!({"title": title, "type": "logo", "rights_notes": notes})
        {
            item.fields = fields;
        }
        (item.key.clone(), item)
    })
    .collect()
}

/// The board, the logo and the shoreline being redrawn.
fn list_beside_form(ui: &mut Ui) {
    let spec = parse_panel(LIST_BESIDE_FORM).expect("the scene's spec parses");
    let mut view = PanelView::new(
        spec,
        Arc::new(Catalog::builtin()),
        PresetLayers::builtin_ref(),
        Arc::new(Registry::builtin()),
        None,
    );
    view.set_theme(Theme::for_visuals(ui.visuals()));
    let busy = ["brand_asset/primary-logo", "brand_asset/honolulu"].map(str::to_owned);
    let host = Host {
        items: assets(),
        actions: vec![Action {
            key: ActionKey::agent("brand-asset-maker", busy.to_vec(), None),
            state: ActionState::Running,
            title: "brand-asset-maker on 2 items".to_owned(),
            since_ms: 0,
            said: String::new(),
            output: String::new(),
            step: None,
        }],
    };
    let _ = view.show(ui, &host);
}
