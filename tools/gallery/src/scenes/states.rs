//! The states a panel's views go through besides showing their data: an
//! empty collection, an empty selection, a binding that can't resolve, a
//! source that doesn't parse, controls disabled with the reason, a store
//! refusal, a working copy gone stale under an outside edit, and a heavy
//! transform waiting on Refresh.

use panel_spec::path::ProjectPath;
use panel_spec::slice::{Actor, Origin};
use panel_spec::{ErrorCode, PanelError, Where};
use polywright_context::bound::ConstantBinding;
use polywright_context::item::ItemKey;
use polywright_core::Event;
use polywright_core::worker::{ConflictCard, PanelEvent, SettleOption};
use serde_json::json;

use super::Scene;
use super::kit::{self, single};
use crate::art;
use crate::model::Model;
use crate::stage::Stage;
use crate::studio;

/// Every state's scene.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::script("state-empty-collection", |stage| {
            let model = studio::model();
            let yaml = single(
                "playtests",
                "Playtests",
                "view.table",
                "{ items: [playtest] }",
                "    props: { columns: [title, tester, verdict] }\n    controllers: [{ pack: ctl.create, kind: playtest }]\n",
            );
            kit::open(stage, model, &[&yaml]);
        }),
        Scene::script("state-empty-selection", |stage| {
            let model = studio::model();
            let yaml = "panel_id: cast-detail\ntitle: \"Cast\"\nlayout: { template: browser, list: list, detail: [card, fields] }\nselections:\n  who: { kind: character, cardinality: one, default: none }\ncomponents:\n  - slot: list\n    component: view.table\n    bind: { items: [character] }\n    props: { columns: [name, role] }\n    controllers: [{ pack: ctl.select, into: who }]\n  - slot: card\n    component: view.item_card\n    bind: { item: $who }\n  - slot: fields\n    component: view.field_grid\n    bind: { item: $who }\n    controllers: [ctl.field_edit]\n";
            kit::open(stage, model, &[yaml]);
        }),
        Scene::script("state-errors", |stage| {
            let model = studio::model();
            let yaml = "panel_id: drafts\ntitle: \"Drafts\"\nlayout: { split: { direction: horizontal, a: diagram, b: missing } }\ncomponents:\n  - slot: diagram\n    component: view.diagram\n    bind: { field: [note/broken-flow, /body] }\n  - slot: missing\n    component: view.field_grid\n    bind: { item: brand_asset/old-wordmark }\n    controllers: [ctl.field_edit]\n";
            kit::open(stage, model, &[yaml]);
        }),
        Scene::script("state-disabled", |stage| {
            let model = studio::model();
            let yaml = "panel_id: digest\ntitle: \"Weekly digest\"\nlayout: { split: { direction: horizontal, a: text, b: fields } }\ncomponents:\n  - slot: text\n    component: view.text_doc\n    bind: { item: report/weekly }\n    props: { field: body }\n    controllers: [ctl.text_edit]\n  - slot: fields\n    component: view.field_grid\n    bind: { item: report/weekly }\n    controllers: [ctl.field_edit, { pack: ctl.invoke, agent: brand-asset-maker, prompt: \"What to change\", label: \"Ask for a rewrite\" }]\n";
            kit::open(stage, model, &[yaml]);
        }),
        Scene::script("state-refused", |stage| {
            let model = studio::model();
            let yaml = single(
                "asset-fields",
                "Asset details",
                "view.field_grid",
                "{ item: brand_asset/primary-logo }",
                "    controllers: [ctl.field_edit]\n",
            );
            kit::open(stage, model, &[&yaml]);
            let refusal = PanelError::new(
                ErrorCode::MutationNotPermitted,
                "brand_asset/primary-logo is locked: its title can only change through a new logo version",
            )
            .suggest(["Ask the Brand Asset Maker for a new version"])
            .at(Where::new().panel("asset-fields").component("main"));
            stage.emit(Event::Panel(PanelEvent::Refused {
                panel: "asset-fields".to_owned(),
                errors: vec![refusal],
            }));
            stage.settle();
        }),
        Scene::script("state-broken-binding", broken_binding),
        Scene::script("state-stale-working-copy", |stage| {
            let mut model = studio::model();
            let item = "brand_asset/honolulu-shoreline";
            model.strokes(
                item,
                "content",
                "user-1",
                json!([{"op": "set", "points": [[60, 60], [200, 90], [330, 70]], "color": "#ffffff", "size": 6}]),
            );
            model.edited_outside(item, "content", &art::png(&art::shoreline(480, 320)));
            model.conflicts.push(ConflictCard {
                id: "stale-1".to_owned(),
                item: item.to_owned(),
                title: "Honolulu shoreline reference".to_owned(),
                why: "brand/honolulu.png changed outside PolyWright under your unsaved edits"
                    .to_owned(),
                options: vec![
                    SettleOption {
                        choice: "rebase".to_owned(),
                        label: "Move my edits onto it".to_owned(),
                        loses: "Edits may not line up with the new picture".to_owned(),
                    },
                    SettleOption {
                        choice: "fork".to_owned(),
                        label: "Keep both".to_owned(),
                        loses: "Nothing; your edits become a variant".to_owned(),
                    },
                    SettleOption {
                        choice: "discard".to_owned(),
                        label: "Discard my edits".to_owned(),
                        loses: "Your strokes".to_owned(),
                    },
                ],
            });
            let yaml = single(
                "canvas",
                "Shoreline",
                "view.image_canvas",
                "{ item: brand_asset/honolulu-shoreline, asset: content }",
                "    controllers: [ctl.pixel_edit, ctl.navigate]\n",
            );
            kit::open(stage, model, &[&yaml]);
        }),
        Scene::script("state-pending-refresh", |stage| {
            let model = studio::model();
            let yaml = single(
                "words",
                "Words in the logo",
                "view.text_doc",
                "{ item: brand_asset/primary-logo, asset: content, transform: [tf.ocr] }",
                "",
            );
            kit::open(stage, model, &[&yaml]);
        }),
    ]
}

/// The frog hero's speed bound to `MOVE_SPEED` in `scripts/player.gd`,
/// which no longer defines it; two other files do: the field can't be
/// edited, says why, and its item's card offers the fixes.
fn broken_binding(stage: &mut Stage) {
    const CHARACTER: &str = "id: character\nname: Character\nfields:\n  type: object\n  \
        properties:\n    title: { type: string }\n    speed: { type: number }\n    \
        hit_points: { type: integer }\n";
    let mut model = Model::new(&[CHARACTER]);
    model.create(
        "character",
        "frog-hero",
        json!({"title": "Frog Hero", "speed": 120, "hit_points": 3}),
    );
    model.file("scripts/player.gd", b"extends CharacterBody2D\n");
    model.file("scripts/tuning.gd", b"const MOVE_SPEED := 120.0\n");
    model.file("scripts/old_tuning.gd", b"const MOVE_SPEED := 90.0\n");
    let key = ItemKey::parse("character/frog-hero").expect("a key");
    let mut record = model
        .store
        .backend()
        .load_item(&key)
        .ok()
        .flatten()
        .expect("the frog");
    record.constants = vec![ConstantBinding {
        field: "speed".to_owned(),
        path: ProjectPath::new("scripts/player.gd").expect("a path"),
        name: "MOVE_SPEED".to_owned(),
    }];
    model
        .store
        .apply_record(record, Actor::User, Origin::System, None)
        .expect("bound");
    model.store.check_files();
    for broken in model.store.broken_bindings() {
        let mut options: Vec<SettleOption> = broken
            .candidates
            .iter()
            .map(|path| SettleOption {
                choice: format!("use:{path}"),
                label: format!("Bind it to {} in {path}", broken.name),
                loses: "Panel edits change that file's constant from now on.".to_owned(),
            })
            .collect();
        options.push(SettleOption {
            choice: "agent".to_owned(),
            label: "Ask the Project Agent to fix it".to_owned(),
            loses: "Nothing until the agent proposes a fix.".to_owned(),
        });
        model.conflicts.push(ConflictCard {
            id: format!("binding:{}#{}", broken.item, broken.field),
            item: broken.item.clone(),
            title: broken.reason(),
            why: "PolyWright won't change a constant it can't find exactly once, so the field \
                  can't be edited until its binding is fixed."
                .to_owned(),
            options,
        });
    }
    let yaml = single(
        "frog",
        "Frog hero",
        "view.field_grid",
        "{ item: character/frog-hero }",
        "    controllers: [ctl.field_edit]\n",
    );
    kit::open(stage, model, &[&yaml]);
}
