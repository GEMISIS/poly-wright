//! Panels' buttons with their live state, drawn straight from their specs
//! over a small in-memory host: Run buttons idle, waiting for approval,
//! running and failed; a Regenerate button running on one sprite while
//! the other's is idle; and a header row of buttons that wraps.

use std::collections::BTreeMap;
use std::sync::Arc;

use eframe::egui::Ui;
use panel_egui::panel::LAYOUT_STATE;
use panel_egui::{PanelHost, PanelView, Registry, Theme, ViewHost};
use panel_spec::action::{Action, ActionKey, ActionState};
use panel_spec::binding::ItemRef;
use panel_spec::presets::PresetLayers;
use panel_spec::slice::{ModelSlice, SliceItem, ViewState};
use panel_spec::{Binding, Catalog, Source, parse_panel};
use serde_json::{Value, json};

use super::{Kind, Scene};

/// Four commands, each with its Run button, in four states.
const RUNS: &str = r#"
panel_id: commands
title: Commands
layout: { grid: { rows: 2, cols: 2, cells: [build, test, play, deploy] } }
components:
  - slot: build
    component: view.command
    bind: { item: command/build }
    controllers: [{ pack: ctl.run, label: "Build" }]
  - slot: test
    component: view.command
    bind: { item: command/test }
    controllers: [{ pack: ctl.run, label: "Run tests" }]
  - slot: play
    component: view.command
    bind: { item: command/play }
    controllers: [{ pack: ctl.run, label: "Play" }]
  - slot: deploy
    component: view.command
    bind: { item: command/deploy }
    controllers: [{ pack: ctl.run, label: "Deploy" }]
"#;

/// Two sprites, each with its Regenerate button for its sheet, and the
/// sprites as tiles.
const SPRITES: &str = r#"
panel_id: sprites
title: Sprites
layout: { split: { direction: vertical, a: tiles, b: { split: { direction: horizontal, a: frog, b: beetle } } } }
components:
  - slot: tiles
    component: view.gallery
    bind: { items: [sprite] }
  - slot: frog
    component: view.item_card
    bind: { item: sprite/frog }
    controllers: [{ pack: ctl.invoke, agent: sprite-artist, item: sprite/frog, slot: sheet, prompt: "Draw {{item.title}}'s sheet again", label: "Regenerate" }]
  - slot: beetle
    component: view.item_card
    bind: { item: sprite/beetle }
    controllers: [{ pack: ctl.invoke, agent: sprite-artist, item: sprite/beetle, slot: sheet, prompt: "Draw {{item.title}}'s sheet again", label: "Regenerate" }]
"#;

/// A header of buttons around an agent's status, over a table.
const HEADER: &str = r#"
panel_id: board
title: Board
layout: { single: list }
header:
  - component: view.agent_status
    bind: { item: agent/sprite-artist }
  - controllers: [{ pack: ctl.create, kind: sprite, label: "New sprite" }]
  - controllers: [{ pack: ctl.invoke, agent: sprite-artist, item: sprite/frog, slot: sheet, prompt: "Draw {{item.title}}'s sheet again", label: "Regenerate frog" }]
  - controllers: [{ pack: ctl.invoke, agent: level-designer, item: sprite/beetle, prompt: "Place {{item.title}} in the level", label: "Place beetle" }]
  - controllers: [{ pack: ctl.run, command: command/build, label: "Build" }]
  - controllers: [{ pack: ctl.run, command: command/play, label: "Play" }]
  - controllers: [{ pack: ctl.run, command: command/test, label: "Run tests" }]
components:
  - slot: list
    component: view.table
    bind: { items: [sprite] }
    props: { columns: [title, size] }
"#;

/// A header over two tabs: a New button for the whole panel above the
/// strip, and under the Sprites tab's strip an agent's status and a
/// button on the selection only that tab's table fills (`PICK` is what
/// the scenes put in or leave out of the selection).
const TABS: &str = r#"
panel_id: sprites
title: Sprites
layout: { tabs: [{ title: Sprites, content: list }, { title: Notes, content: card }] }
selections:
  hero: { kind: sprite PICK }
header:
  - controllers: [{ pack: ctl.create, kind: sprite, label: "New sprite" }]
  - component: view.agent_status
    bind: { item: agent/sprite-artist }
  - controllers: [{ pack: ctl.invoke, agent: sprite-artist, item: $hero, slot: sheet, prompt: "Draw {{item.title}}'s sheet again", label: "Regenerate" }]
components:
  - slot: list
    component: view.table
    bind: { items: [sprite] }
    props: { columns: [title, size] }
    controllers: [{ pack: ctl.select, into: hero }]
  - slot: card
    component: view.item_card
    bind: { item: sprite/frog }
"#;

/// The same header over nested tabs: the Sprites tab holds inner tabs, a
/// table that fills the selection and a card of one sprite. Only the List
/// tab shows the selection, so the agent's status and Regenerate sit under
/// the inner strip, on List alone (`BOTH` makes the card show it too:
/// then they sit under the outer strip, whichever inner tab is open).
const NESTED: &str = r#"
panel_id: nested
title: Nested
layout: { tabs: [{ title: Sprites, content: { tabs: [{ title: List, content: list }, { title: Card, content: card }] } }, { title: Notes, content: notes }] }
selections:
  hero: { kind: sprite }
header:
  - controllers: [{ pack: ctl.create, kind: sprite, label: "New sprite" }]
  - component: view.agent_status
    bind: { item: agent/sprite-artist }
  - controllers: [{ pack: ctl.invoke, agent: sprite-artist, item: $hero, slot: sheet, prompt: "Draw {{item.title}}'s sheet again", label: "Regenerate" }]
components:
  - slot: list
    component: view.table
    bind: { items: [sprite] }
    props: { columns: [title, size] }
    controllers: [{ pack: ctl.select, into: hero }]
  - slot: card
    component: view.item_card
    bind: { item: sprite/frog }
  - slot: notes
    component: view.item_card
    bind: { item: sprite/beetle }
"#;

/// The scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene {
            name: "buttons-tab-owner-empty",
            kind: Kind::Ui(|ui| tabs(ui, 0, "")),
        },
        Scene {
            name: "buttons-tab-owner-picked",
            kind: Kind::Ui(|ui| tabs(ui, 0, ", default: first")),
        },
        Scene {
            name: "buttons-tab-inner-owner",
            kind: Kind::Ui(|ui| nested(ui, 0, false)),
        },
        Scene {
            name: "buttons-tab-inner-other",
            kind: Kind::Ui(|ui| nested(ui, 1, false)),
        },
        Scene {
            name: "buttons-tab-nested-both",
            kind: Kind::Ui(|ui| nested(ui, 1, true)),
        },
        Scene {
            name: "buttons-tab-other",
            kind: Kind::Ui(|ui| tabs(ui, 1, "")),
        },
        Scene {
            name: "buttons-run-states",
            kind: Kind::Ui(runs),
        },
        Scene {
            name: "buttons-regenerate",
            kind: Kind::Ui(regenerate),
        },
        Scene {
            name: "buttons-header-row",
            kind: Kind::Ui(header),
        },
    ]
}

/// An in-memory host: items by key, and its buttons' work.
struct Host {
    items: BTreeMap<String, SliceItem>,
    actions: Vec<Action>,
}

impl ViewHost for Host {
    fn actions(&self) -> Vec<Action> {
        self.actions.clone()
    }
}

impl PanelHost for Host {
    fn resolve(&self, binding: &Binding, _state: &ViewState) -> ModelSlice {
        match &binding.source {
            Source::Item(ItemRef::Key(key)) => match self.items.get(key) {
                Some(item) => ModelSlice::Item { item: item.clone() },
                None => ModelSlice::Pending,
            },
            Source::Items { kind, .. } => ModelSlice::Collection {
                items: self
                    .items
                    .values()
                    .filter(|item| &item.kind == kind)
                    .cloned()
                    .collect(),
            },
            _ => ModelSlice::Pending,
        }
    }
}

/// An item of `kind` called `id` with `fields`.
fn item(kind: &str, id: &str, fields: Value) -> SliceItem {
    let mut item = SliceItem::new(kind, id);
    if let Value::Object(map) = fields {
        item.fields = map;
    }
    item
}

/// The scenes' model: four commands, two sprites, two agents.
fn model() -> BTreeMap<String, SliceItem> {
    let command = |id: &str, title: &str, argv: &[&str], last: Option<&str>| {
        let mut fields = json!({"title": title, "argv": argv});
        if let Some(last) = last {
            fields["last_status"] = json!(last);
        }
        item("command", id, fields)
    };
    [
        command(
            "build",
            "Build",
            &["godot", "--headless", "--export-release", "macOS"],
            Some("passed"),
        ),
        command(
            "test",
            "Tests",
            &["godot", "--headless", "-s", "tests/run.gd"],
            None,
        ),
        command("play", "Play", &["godot", "--path", "."], None),
        command(
            "deploy",
            "Upload to itch.io",
            &["butler", "push", "build", "hop/game:mac"],
            None,
        ),
        item(
            "sprite",
            "frog",
            json!({"title": "Frog", "size": "32×32", "frames": 8}),
        ),
        item(
            "sprite",
            "beetle",
            json!({"title": "Beetle", "size": "24×24", "frames": 6}),
        ),
        item(
            "agent",
            "sprite-artist",
            json!({"name": "Sprite Artist", "status": "ready", "now": "Waiting for a request"}),
        ),
    ]
    .into_iter()
    .map(|item| (item.key.clone(), item))
    .collect()
}

/// A state reported a moment ago.
fn at(key: ActionKey, state: ActionState, title: &str) -> Action {
    Action {
        key,
        state,
        title: title.to_owned(),
        since_ms: 0,
    }
}

/// The frog's Regenerate.
fn frog() -> ActionKey {
    ActionKey::agent(
        "sprite-artist",
        vec!["sprite/frog".into()],
        Some("sheet".into()),
    )
}

/// Draw the panel `yaml` over the model with `actions`.
fn draw(ui: &mut Ui, yaml: &str, actions: Vec<Action>) {
    draw_with(ui, yaml, actions, None);
}

/// Draw the panel `yaml` over the model with `actions`, from the view
/// state `saved`.
fn draw_with(ui: &mut Ui, yaml: &str, actions: Vec<Action>, saved: Option<ViewState>) {
    let spec = parse_panel(yaml).expect("the scene's spec parses");
    let mut view = PanelView::new(
        spec,
        Arc::new(Catalog::builtin()),
        PresetLayers::builtin_ref(),
        Arc::new(Registry::builtin()),
        saved,
    );
    view.set_theme(Theme::for_visuals(ui.visuals()));
    let host = Host {
        items: model(),
        actions,
    };
    let _ = view.show(ui, &host);
}

/// The tabs panel on its tab `open`, the selection `pick` (a `default`
/// or nothing): the New button and the strip sit in the same place on
/// each tab, and the agent's status and Regenerate are under the strip on
/// the tab that shows the selection alone, Regenerate off until a sprite
/// is picked.
fn tabs(ui: &mut Ui, open: usize, pick: &str) {
    let mut saved = ViewState::default();
    saved
        .components
        .insert(LAYOUT_STATE.to_owned(), json!({"tabs": {"root": open}}));
    draw_with(ui, &TABS.replace("PICK", pick), Vec::new(), Some(saved));
}

/// The nested tabs panel on the Sprites tab, with its inner tab `inner`
/// open, and the card showing the selection too when `both`.
fn nested(ui: &mut Ui, inner: usize, both: bool) {
    let mut saved = ViewState::default();
    saved.components.insert(
        LAYOUT_STATE.to_owned(),
        json!({"tabs": {"root": 0, "root/tab0": inner}}),
    );
    let yaml = if both {
        NESTED.replace("bind: { item: sprite/frog }", "bind: { item: $hero }")
    } else {
        NESTED.to_owned()
    };
    draw_with(ui, &yaml, Vec::new(), Some(saved));
}

/// Run buttons: idle (built before), waiting for approval, running, and
/// failed with its reason on hover.
fn runs(ui: &mut Ui) {
    let actions = vec![
        at(
            ActionKey::command("command/test"),
            ActionState::Waiting,
            "Tests",
        ),
        at(
            ActionKey::command("command/play"),
            ActionState::Running,
            "Play",
        ),
        at(
            ActionKey::command("command/deploy"),
            ActionState::Failed {
                reason: "butler exited 1: not logged in".into(),
            },
            "Upload",
        ),
    ];
    draw(ui, RUNS, actions);
}

/// The frog's sheet being drawn again while the beetle's button is idle.
fn regenerate(ui: &mut Ui) {
    draw(
        ui,
        SPRITES,
        vec![at(frog(), ActionState::Running, "sprite-artist on 1 item")],
    );
}

/// A header row: a status line, then six buttons that wrap, two of them
/// going.
fn header(ui: &mut Ui) {
    let actions = vec![
        at(frog(), ActionState::Running, "sprite-artist on 1 item"),
        at(
            ActionKey::command("command/play"),
            ActionState::Waiting,
            "Play",
        ),
    ];
    // Narrow, so the row wraps.
    let room = eframe::egui::vec2(560.0, ui.available_height());
    ui.allocate_ui(room, |ui| draw(ui, HEADER, actions));
}
