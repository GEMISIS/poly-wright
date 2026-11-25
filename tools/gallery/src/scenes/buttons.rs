//! Panels' buttons with their live state, drawn straight from their specs
//! over a small in-memory host: Run buttons idle, waiting for approval,
//! running and failed; a Regenerate button running on one sprite while
//! the other's is idle; a header row of buttons that wraps; and a build
//! panel of two buttons, Build and Run, before a run, mid-run (before it
//! printed, and printing on one of its steps), after a
//! build that failed and after one that worked, each card showing the end
//! of what its command printed and each header button what happened.

use std::collections::BTreeMap;
use std::sync::Arc;

use eframe::egui::Ui;
use panel_egui::panel::LAYOUT_STATE;
use panel_egui::{PanelHost, PanelView, Registry, Theme, ViewHost};
use panel_spec::action::{Action, ActionKey, ActionState, RunStep};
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
  - controllers: [{ pack: ctl.copy, item: $hero, select: hero, label: "Duplicate" }]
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
            shows_cut: false,
        },
        Scene {
            name: "buttons-tab-owner-picked",
            kind: Kind::Ui(|ui| tabs(ui, 0, ", default: first")),
            shows_cut: false,
        },
        Scene {
            name: "buttons-tab-inner-owner",
            kind: Kind::Ui(|ui| nested(ui, 0, false)),
            shows_cut: false,
        },
        Scene {
            name: "buttons-tab-inner-other",
            kind: Kind::Ui(|ui| nested(ui, 1, false)),
            shows_cut: false,
        },
        Scene {
            name: "buttons-tab-nested-both",
            kind: Kind::Ui(|ui| nested(ui, 1, true)),
            shows_cut: false,
        },
        Scene {
            name: "buttons-tab-other",
            kind: Kind::Ui(|ui| tabs(ui, 1, "")),
            shows_cut: false,
        },
        Scene {
            name: "buttons-run-states",
            kind: Kind::Ui(runs),
            shows_cut: false,
        },
        Scene {
            name: "buttons-regenerate",
            kind: Kind::Ui(regenerate),
            shows_cut: false,
        },
        Scene {
            name: "buttons-header-row",
            kind: Kind::Ui(header),
            shows_cut: false,
        },
        Scene {
            name: "build-panel-never-run",
            kind: Kind::Ui(|ui| build_panel(ui, Stage::Never)),
            shows_cut: false,
        },
        Scene {
            name: "build-panel-running",
            kind: Kind::Ui(|ui| build_panel(ui, Stage::Running)),
            shows_cut: false,
        },
        Scene {
            name: "build-panel-printing",
            kind: Kind::Ui(|ui| build_panel(ui, Stage::Printing)),
            shows_cut: false,
        },
        Scene {
            name: "build-panel-failed",
            kind: Kind::Ui(|ui| build_panel(ui, Stage::Failed)),
            shows_cut: false,
        },
        Scene {
            name: "build-panel-worked",
            kind: Kind::Ui(|ui| build_panel(ui, Stage::Worked)),
            shows_cut: false,
        },
        Scene {
            name: "build-panel-header-failed",
            kind: Kind::Ui(build_header),
            shows_cut: false,
        },
        Scene {
            name: "preset-workspace",
            kind: Kind::Ui(workspace),
            shows_cut: false,
        },
        Scene {
            name: "buttons-request-box-empty",
            kind: Kind::Ui(|ui| request(ui, "")),
            shows_cut: false,
        },
        Scene {
            name: "buttons-request-box-typed",
            kind: Kind::Ui(|ui| {
                request(
                    ui,
                    "A moss-green frog that blinks while it waits, and \
                     crouches before it jumps.\nKeep its outline two pixels thick.",
                )
            }),
            shows_cut: false,
        },
    ]
}

/// A workspace: the product's live view with its Play button, a request
/// box for the agent that changes it, and the items whose values shape it
/// with the selected one's fields to edit.
const WORKSPACE: &str = r#"
panel_id: workspace
title: Gameplay
layout:
  split:
    direction: horizontal
    ratio: 0.62
    a: { split: { direction: vertical, ratio: 0.66, a: live, b: ask } }
    b: { split: { direction: vertical, ratio: 0.35, a: items, b: values } }
selections:
  picked: { kind: sprite, default: first }
components:
  - slot: live
    component: view.preview_frame
    props: { command: command/play }
    controllers: [{ pack: ctl.run, command: command/play, label: Play }]
  - slot: ask
    component: view.agent_status
    bind: { item: agent/sprite-artist }
    controllers:
      - pack: ctl.invoke
        agent: sprite-artist
        input: { placeholder: "Describe the change you want" }
        prompt: "{{input}}"
        label: Send
  - slot: items
    component: view.table
    bind: { items: [sprite] }
    controllers: [{ pack: ctl.select, into: picked }]
  - slot: values
    component: view.field_grid
    bind: { item: $picked }
    controllers: [ctl.field_edit]
"#;

/// [`WORKSPACE`], drawn.
fn workspace(ui: &mut Ui) {
    draw(ui, WORKSPACE, Vec::new());
}

/// The sprites over an agent's status with a request box: the user types
/// what they want made and sends it, where fixed buttons could only offer
/// what the panel's designer foresaw.
const REQUEST: &str = r#"
panel_id: ask
title: Ask the artist
layout: { split: { direction: vertical, ratio: 0.5, a: tiles, b: ask } }
components:
  - slot: tiles
    component: view.gallery
    bind: { items: [sprite] }
  - slot: ask
    component: view.agent_status
    bind: { item: agent/sprite-artist }
    controllers: [{ pack: ctl.invoke, agent: sprite-artist, input: { placeholder: "Describe the sprite you want" }, prompt: "{{input}}", label: "Send to the artist" }]
"#;

/// The request box holding `typed`: off until something is typed.
fn request(ui: &mut Ui, typed: &str) {
    let mut saved = ViewState::default();
    saved
        .components
        .insert("ask/ctl.invoke".into(), json!({"input": typed}));
    draw_with(ui, REQUEST, Vec::new(), Some(saved));
}

/// A build panel as the designer is asked for one: a Build and a Run
/// button, each on its command's card, which shows how its last run went
/// and the end of what it printed.
const BUILD: &str = r#"
panel_id: build
title: Build
layout: { split: { direction: horizontal, a: build, b: run } }
components:
  - slot: build
    component: view.command
    bind: { item: command/build }
    controllers: [{ pack: ctl.run, label: "Build" }]
  - slot: run
    component: view.command
    bind: { item: command/run }
    controllers: [{ pack: ctl.run, label: "Run" }]
"#;

/// The same two buttons in the header, each saying beside it what
/// happened, over the two cards.
const BUILD_HEADER: &str = r#"
panel_id: build
title: Build
layout: { split: { direction: horizontal, a: build, b: run } }
header:
  - controllers: [{ pack: ctl.run, command: command/build, label: "Build" }]
  - controllers: [{ pack: ctl.run, command: command/run, label: "Run" }]
components:
  - slot: build
    component: view.command
    bind: { item: command/build }
  - slot: run
    component: view.command
    bind: { item: command/run }
"#;

/// Where the build panel's scene is.
#[derive(Clone, Copy)]
enum Stage {
    /// Neither command has run.
    Never,
    /// The build is going, the run never ran.
    Running,
    /// The build is going, on the second of its three steps, and has
    /// printed lines; the game ran before.
    Printing,
    /// The build failed: the end of its output shows the error.
    Failed,
    /// The build worked and the game ran.
    Worked,
}

/// What a failed build printed.
const FAILED_LOG: &str = "-- Configuring done (0.4s)\n-- Generating done (0.0s)\n\
-- Build files have been written to: build\n\
[1/4] Building CXX object CMakeFiles/game.dir/src/main.cpp.o\n\
[2/4] Building CXX object CMakeFiles/game.dir/src/player.cpp.o\n\
FAILED: CMakeFiles/game.dir/src/player.cpp.o\n\
src/player.cpp:42:5: error: use of undeclared identifier 'jumpSpeed'\n\
1 error generated.\nninja: build stopped: subcommand failed.";

/// What a build going has printed so far, both of its streams.
const PRINTING_LOG: &str = "-- Configuring done (0.4s)\n-- Generating done (0.0s)\n\
-- Build files have been written to: build\n\
[1/6] Building CXX object CMakeFiles/game.dir/src/main.cpp.o\n\
[2/6] Building CXX object CMakeFiles/game.dir/src/player.cpp.o\n\
src/player.cpp:17:9: warning: unused variable 'speed' [-Wunused-variable]\n\
[3/6] Building CXX object CMakeFiles/game.dir/src/level.cpp.o\n\
[4/6] Building CXX object CMakeFiles/game.dir/src/enemy.cpp.o\n\
[5/6] Building CXX object CMakeFiles/game.dir/src/audio.cpp.o";

/// The error line a failed build said.
const FAILED_ERROR: &str = "src/player.cpp:42:5: error: use of undeclared identifier 'jumpSpeed'";

/// The build panel's two commands at `stage`.
fn build_model(stage: Stage) -> BTreeMap<String, SliceItem> {
    let mut build = json!({"title": "Build", "argv": ["cmake", "--build", "--preset", "debug"]});
    let mut run = json!({"title": "Run", "argv": ["./build/debug/game"]});
    match stage {
        Stage::Never | Stage::Running => {}
        // The run before this one worked: its log waits under what the
        // build prints now.
        Stage::Printing => {
            run["last_run"] = json!({
                "status": "succeeded", "exit": 0, "ended": "2026-11-12T16:45:02+00:00",
                "errors": [], "said": "Ran for 48 s",
                "log": "Window 1280x720 opened\nLevel 1 loaded: 3 enemies, 12 coins\nQuit"
            });
        }
        Stage::Failed => {
            build["last_run"] = json!({
                "status": "failed", "exit": 1, "ended": "2026-11-12T16:42:00+00:00",
                "errors": [FAILED_ERROR], "log": FAILED_LOG,
                "said": format!("Build failed: {FAILED_ERROR}")
            });
        }
        Stage::Worked => {
            build["last_run"] = json!({
                "status": "succeeded", "exit": 0, "ended": "2026-11-12T16:44:10+00:00",
                "errors": [], "said": "Built in 12 s",
                "log": "[1/4] Building CXX object CMakeFiles/game.dir/src/main.cpp.o\n\
                        [2/4] Building CXX object CMakeFiles/game.dir/src/player.cpp.o\n\
                        [3/4] Building CXX object CMakeFiles/game.dir/src/level.cpp.o\n\
                        [4/4] Linking CXX executable game"
            });
            run["last_run"] = json!({
                "status": "succeeded", "exit": 0, "ended": "2026-11-12T16:45:02+00:00",
                "errors": [], "said": "Ran for 48 s",
                "log": "Window 1280x720 opened\nLevel 1 loaded: 3 enemies, 12 coins\nQuit"
            });
        }
    }
    [item("command", "build", build), item("command", "run", run)]
        .into_iter()
        .map(|item| (item.key.clone(), item))
        .collect()
}

/// A command's ended state, as its host reports it with what it said.
fn ended(id: &str, state: ActionState, said: &str) -> Action {
    Action {
        said: said.to_owned(),
        ..at(ActionKey::command(&format!("command/{id}")), state, id)
    }
}

/// The build panel at `stage`.
fn build_panel(ui: &mut Ui, stage: Stage) {
    let actions = match stage {
        Stage::Running => vec![at(
            ActionKey::command("command/build"),
            ActionState::Running,
            "Build",
        )],
        Stage::Printing => vec![Action {
            output: PRINTING_LOG.to_owned(),
            step: Some(RunStep {
                at: 2,
                of: 3,
                argv: "cmake --build --preset debug".to_owned(),
            }),
            ..at(
                ActionKey::command("command/build"),
                ActionState::Running,
                "Build",
            )
        }],
        _ => Vec::new(),
    };
    draw_model(ui, BUILD, build_model(stage), actions);
}

/// The build panel with its buttons in the header, just after the build
/// failed and the run before it worked.
fn build_header(ui: &mut Ui) {
    let mut model = build_model(Stage::Worked);
    let failed = build_model(Stage::Failed);
    model.insert("command/build".into(), failed["command/build"].clone());
    let why = FAILED_ERROR.to_owned();
    let actions = vec![
        ended(
            "build",
            ActionState::Failed {
                reason: why.clone(),
            },
            &format!("Build failed: {why}"),
        ),
        ended("run", ActionState::Done, "Ran for 48 s"),
    ];
    draw_model(ui, BUILD_HEADER, model, actions);
}

/// An in-memory host: items by key, and its buttons' work.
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
        said: String::new(),
        output: String::new(),
        step: None,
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
    draw_over(ui, yaml, model(), actions, saved);
}

/// Draw the panel `yaml` over `items` with `actions`.
fn draw_model(ui: &mut Ui, yaml: &str, items: BTreeMap<String, SliceItem>, actions: Vec<Action>) {
    draw_over(ui, yaml, items, actions, None);
}

/// Draw the panel `yaml` over `items` with `actions`, from the view state
/// `saved`.
fn draw_over(
    ui: &mut Ui,
    yaml: &str,
    items: BTreeMap<String, SliceItem>,
    actions: Vec<Action>,
    saved: Option<ViewState>,
) {
    let spec = parse_panel(yaml).expect("the scene's spec parses");
    let mut view = PanelView::new(
        spec,
        Arc::new(Catalog::builtin()),
        PresetLayers::builtin_ref(),
        Arc::new(Registry::builtin()),
        saved,
    );
    view.set_theme(Theme::for_visuals(ui.visuals()));
    let host = Host { items, actions };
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
