//! The tree element: files and tree+json read into rows, folds, clicks,
//! the keyboard, `select`, scrolling, and the icons.

use egui::Key;
use egui_kittest::kittest::{NodeT, Queryable};
use pipeui_core::payload::Payload;
use pipeui_core::wellknown::{FILES, OPEN, TREE, TREE_ICONS, Tree};
use serde_json::{Value, json};

use super::graph_tests::double_click_at;
use super::*;
use crate::tree::icon::{Glyph, Kind};
use crate::tree::model::{self, ROOT_ID};
use crate::tree::{CANT, EMPTY, MAX_HEIGHT};

/// The project most tests draw.
const PROJECT: [&str; 7] = [
    "src/main.rs",
    "src/ui/view.rs",
    "src/ui/Button.rs",
    "README.md",
    "docs/guide.md",
    "Cargo.toml",
    "assets/logo.png",
];

/// `paths` as a files list.
fn files(paths: &[&str]) -> Payload {
    let files: Vec<Value> = paths.iter().map(|path| json!({"path": path})).collect();
    Payload::json_as(decode::mime(FILES), &json!({"files": files}))
}

/// A harness drawing a tree `t` with `props`, fed `paths`.
fn explorer(props: Value, paths: &[&str]) -> Harness<'static, Bench> {
    let mut element = json!({"kind": "tree", "id": "t"});
    for (key, prop) in props.as_object().into_iter().flatten() {
        element[key] = prop.clone();
    }
    let mut harness = harness(element);
    apply(&mut harness, vec![value("t", "value", files(paths))]);
    harness
}

/// Whether the row `label` shows.
fn shows(harness: &Harness<'static, Bench>, label: &str) -> bool {
    harness.query_by_label(label).is_some()
}

/// Whether folder `label` is open, as screen readers see it.
fn expanded(harness: &Harness<'static, Bench>, label: &str) -> Option<bool> {
    harness
        .get_by_label(label)
        .accesskit_node()
        .data()
        .is_expanded()
}

/// Whether row `label` is selected, as screen readers see it.
fn selected(harness: &Harness<'static, Bench>, label: &str) -> bool {
    harness.get_by_label(label).accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
}

/// Click row `label` and settle.
fn click(harness: &mut Harness<'static, Bench>, label: &str) {
    let at = harness.get_by_label(label).rect().center();
    click_at(harness, at);
}

/// Press `key` and settle.
fn press(harness: &mut Harness<'static, Bench>, key: Key) {
    harness.key_press(key);
    harness.run_ok();
}

/// The `select` event for `id` called `label`.
fn picked(id: &str, label: &str, folder: bool) -> (String, String, Value) {
    let mut event = pointer("select", Some(json!(id)));
    event["value"] = json!({"id": id, "label": label, "folder": folder});
    ev("t", "select", event)
}

/// The `toggle` event for `id`.
fn toggled(id: &str, expanded: bool) -> (String, String, Value) {
    ev("t", "toggle", json!({"id": id, "expanded": expanded}))
}

/// The `click` event on `id`.
fn clicked(id: &str) -> (String, String, Value) {
    ev("t", "click", pointer("click", Some(json!(id))))
}

/// Only the events on `port`.
fn only(events: Vec<(String, String, Value)>, port: &str) -> Vec<Value> {
    events
        .into_iter()
        .filter(|event| event.1 == port)
        .map(|event| event.2)
        .collect()
}

#[test]
fn a_files_list_draws_folders_first_and_folds_on_click() {
    let mut harness = explorer(json!({}), &PROJECT);
    let order = ["assets", "docs", "src", "Cargo.toml", "README.md"];
    let tops: Vec<f32> = order
        .iter()
        .map(|label| harness.get_by_label(label).rect().top())
        .collect();
    assert!(tops.windows(2).all(|pair| pair[0] < pair[1]), "{tops:?}");
    assert!(!shows(&harness, "main.rs"));
    assert_eq!(expanded(&harness, "src"), Some(false));
    assert_eq!(expanded(&harness, "README.md"), None);
    harness.get_by_label("Tree, 5 rows");
    click(&mut harness, "src");
    assert_eq!(
        take(&mut harness),
        [
            picked("src", "src", true),
            toggled("src", true),
            clicked("src")
        ]
    );
    assert!(selected(&harness, "src"));
    let ui = harness.get_by_label("ui").rect().top();
    assert!(ui < harness.get_by_label("main.rs").rect().top());
    assert_eq!(expanded(&harness, "src"), Some(true));
    click(&mut harness, "main.rs");
    assert_eq!(
        take(&mut harness),
        [
            picked("src/main.rs", "main.rs", false),
            clicked("src/main.rs")
        ]
    );
    click(&mut harness, "src");
    assert!(!shows(&harness, "main.rs"));
    let level = harness.get_by_label("src").accesskit_node().level();
    assert_eq!(level, Some(1));
}

#[test]
fn a_double_click_opens_a_file_and_leaves_a_folder_open() {
    let mut harness = explorer(json!({"expand": 2}), &PROJECT);
    assert!(shows(&harness, "main.rs") && shows(&harness, "guide.md"));
    assert!(!shows(&harness, "view.rs"));
    let at = harness.get_by_label("main.rs").rect().center();
    double_click_at(&mut harness, at);
    let open = json!({"target": "file", "path": "src/main.rs"});
    assert_eq!(only(take(&mut harness), "open"), [open]);
    let at = harness.get_by_label("ui").rect().center();
    double_click_at(&mut harness, at);
    let events = take(&mut harness);
    assert_eq!(only(events.clone(), "toggle").len(), 1);
    assert!(only(events.clone(), "open").is_empty());
    assert_eq!(only(events, "click").len(), 2);
    assert!(shows(&harness, "view.rs"));
}

#[test]
fn the_open_it_emits_is_open_json() {
    let mut harness = explorer(json!({"expand": 2}), &PROJECT);
    click(&mut harness, "Cargo.toml");
    take(&mut harness);
    press(&mut harness, Key::Enter);
    let event = harness.state_mut().events.remove(0);
    assert_eq!(event.port, "open");
    assert_eq!(event.signal.mime.essence(), OPEN);
}

#[test]
fn the_keyboard_moves_folds_and_opens() {
    let mut harness = explorer(json!({}), &PROJECT);
    // Without the focus, keys are left alone.
    press(&mut harness, Key::ArrowDown);
    assert!(take(&mut harness).is_empty());
    click(&mut harness, "docs");
    take(&mut harness);
    // Down and Up move; at the ends they stay.
    press(&mut harness, Key::ArrowDown);
    assert_eq!(
        take(&mut harness),
        [picked("docs/guide.md", "guide.md", false)]
    );
    press(&mut harness, Key::ArrowUp);
    press(&mut harness, Key::ArrowUp);
    press(&mut harness, Key::ArrowUp);
    assert_eq!(
        take(&mut harness),
        [
            picked("docs", "docs", true),
            picked("assets", "assets", true)
        ]
    );
    press(&mut harness, Key::End);
    press(&mut harness, Key::ArrowDown);
    assert_eq!(
        take(&mut harness),
        [picked("README.md", "README.md", false)]
    );
    press(&mut harness, Key::Home);
    assert_eq!(take(&mut harness), [picked("assets", "assets", true)]);
    // Right opens a folder, then steps into it; Left steps out, then
    // closes it.
    press(&mut harness, Key::ArrowRight);
    assert_eq!(take(&mut harness), [toggled("assets", true)]);
    press(&mut harness, Key::ArrowRight);
    assert_eq!(
        take(&mut harness),
        [picked("assets/logo.png", "logo.png", false)]
    );
    press(&mut harness, Key::ArrowRight);
    press(&mut harness, Key::Enter);
    let open = json!({"target": "file", "path": "assets/logo.png"});
    assert_eq!(take(&mut harness), [ev("t", "open", open)]);
    press(&mut harness, Key::ArrowLeft);
    assert_eq!(take(&mut harness), [picked("assets", "assets", true)]);
    press(&mut harness, Key::ArrowLeft);
    assert_eq!(take(&mut harness), [toggled("assets", false)]);
    press(&mut harness, Key::ArrowLeft);
    assert!(take(&mut harness).is_empty());
    // Enter toggles a folder that opens nothing.
    press(&mut harness, Key::Enter);
    assert_eq!(take(&mut harness), [toggled("assets", true)]);
    assert!(shows(&harness, "logo.png"));
    // A selection that went away leaves no cursor: Up starts at the top,
    // and Right or Left do nothing.
    apply(
        &mut harness,
        vec![value("t", "value", files(&["b.md", "a.md"]))],
    );
    press(&mut harness, Key::ArrowRight);
    press(&mut harness, Key::ArrowLeft);
    assert!(take(&mut harness).is_empty());
    press(&mut harness, Key::ArrowUp);
    assert_eq!(take(&mut harness), [picked("a.md", "a.md", false)]);
    apply(&mut harness, vec![value("t", "value", files(&["c.md"]))]);
    press(&mut harness, Key::ArrowDown);
    assert_eq!(take(&mut harness), [picked("c.md", "c.md", false)]);
    // Keys reach an empty tree, which does nothing with them.
    apply(&mut harness, vec![value("t", "value", files(&[]))]);
    harness.get_by_label(EMPTY);
    press(&mut harness, Key::ArrowDown);
    assert!(take(&mut harness).is_empty());
}

#[test]
fn a_click_below_the_rows_takes_the_keyboard_without_selecting() {
    let mut harness = explorer(json!({"height": 400}), &PROJECT);
    let tree = harness.get_by_label("Tree, 5 rows").rect();
    click_at(&mut harness, tree.center_bottom() - egui::vec2(0.0, 10.0));
    assert!(take(&mut harness).is_empty());
    press(&mut harness, Key::ArrowDown);
    assert_eq!(take(&mut harness), [picked("assets", "assets", true)]);
}

#[test]
fn an_empty_tree_takes_the_focus_when_clicked() {
    let mut harness = harness(json!({"kind": "tree", "id": "t"}));
    let at = harness.get_by_label("Tree, 0 rows").rect().center();
    click_at(&mut harness, at);
    assert!(harness.get_by_label("Tree, 0 rows").is_focused());
    harness.get_by_label(EMPTY);
}

#[test]
fn an_empty_tree_says_what_its_empty_text_says_wrapped_to_its_width() {
    let said = "Nothing to add yet: the project's clips, pictures and sounds show here once \
                they are made";
    let harness = harness(json!({"kind": "tree", "id": "t", "empty": said}));
    let shown = harness.get_by_label(said).rect();
    let tree = harness.get_by_label("Tree, 0 rows").rect();
    assert!(shown.right() <= tree.right(), "{shown:?} in {tree:?}");
}

#[test]
fn select_shows_an_item_opening_its_folders() {
    let mut harness = explorer(json!({}), &PROJECT);
    apply(
        &mut harness,
        vec![value("t", "select", Payload::text("src/ui/view.rs"))],
    );
    assert!(selected(&harness, "view.rs"));
    assert_eq!(expanded(&harness, "ui"), Some(true));
    assert!(take(&mut harness).is_empty());
    // The same value again changes nothing: the user's fold stays.
    click(&mut harness, "src");
    apply(
        &mut harness,
        vec![value("t", "select", Payload::text("src/ui/view.rs"))],
    );
    assert!(!shows(&harness, "view.rs"));
    // An item the data doesn't have yet is selected once it arrives.
    apply(
        &mut harness,
        vec![value("t", "select", Payload::json(&json!("later.md")))],
    );
    let mut more = PROJECT.to_vec();
    more.push("later.md");
    apply(&mut harness, vec![value("t", "value", files(&more))]);
    assert!(selected(&harness, "later.md"));
    // The user's folds survive new data.
    assert_eq!(expanded(&harness, "src"), Some(false));
}

#[test]
fn a_long_tree_lays_out_only_the_rows_in_view() {
    let paths: Vec<String> = (0..10_000)
        .map(|n| format!("big/file-{n:05}.txt"))
        .collect();
    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
    let mut harness = explorer(json!({"expand": 2, "height": 300}), &paths);
    let tree = harness.get_by_label("Tree, 10001 rows").rect();
    assert!((tree.height() - 292.0).abs() < 1.0, "{tree:?}");
    assert!(shows(&harness, "file-00003.txt"));
    assert!(!shows(&harness, "file-09000.txt"));
    // Selecting one far down scrolls it into view.
    apply(
        &mut harness,
        vec![value("t", "select", Payload::text("big/file-09000.txt"))],
    );
    let row = harness.get_by_label("file-09000.txt").rect();
    assert!(tree.contains_rect(row), "{row:?} in {tree:?}");
    assert!(!shows(&harness, "file-00003.txt"));
    // And back up with the keyboard.
    click(&mut harness, "file-09000.txt");
    press(&mut harness, Key::Home);
    assert!(shows(&harness, "big"));
    // Unsized, it grows only so tall.
    let mut harness = explorer(json!({"expand": 2}), &paths[..100]);
    let tree = harness.get_by_label("Tree, 101 rows").rect();
    assert!((tree.height() - MAX_HEIGHT).abs() < 1.0, "{tree:?}");
    apply(&mut harness, vec![value("t", "value", files(&paths[..1]))]);
    let tree = harness.get_by_label("Tree, 2 rows").rect();
    assert!((tree.height() - 2.0 * crate::tree::row::ROW).abs() < 1.0);
}

#[test]
fn folds_are_saved_and_restored() {
    let mut harness = explorer(json!({}), &PROJECT);
    click(&mut harness, "docs");
    let saved = harness.state().view.ui_state();
    assert!(saved.elements["t"].folders["docs"]);
    let doc = compiled(json!({"kind": "tree", "id": "t"}));
    let mut view = PanelView::new(&doc);
    view.restore(saved);
    let mut harness = bench(view, StandaloneHost::default());
    apply(&mut harness, vec![value("t", "value", files(&PROJECT))]);
    assert!(shows(&harness, "guide.md"));
}

#[test]
fn tree_json_draws_icons_details_badges_and_a_root() {
    let source = json!({"items": [
        {"id": "guide", "label": "Guide", "icon": "folder", "detail": "3 pages", "badge": "new",
         "open": {"target": "file", "path": "docs/guide.md"},
         "children": [
            {"id": "start", "label": "Getting started", "icon": "file-text", "badge": "M"},
            {"id": "empty", "label": "Nothing inside", "children": []}
         ]},
        {"id": "ref", "label": "Reference", "icon": "spaceship", "expanded": true, "children": [
            {"id": "api", "label": "API", "icon": "file-code"}
        ]}
    ]});
    let mut harness = harness(json!({"kind": "tree", "id": "t", "source": source, "root": "Docs"}));
    for label in ["Docs", "Guide", "Reference", "API"] {
        assert!(shows(&harness, label), "{label}");
    }
    assert!(!shows(&harness, "Getting started"));
    assert_eq!(expanded(&harness, "Docs"), Some(true));
    assert_eq!(
        harness.get_by_label("Guide").accesskit_node().level(),
        Some(2)
    );
    // A folder with an open opens it on Enter; Right still opens it.
    click(&mut harness, "Guide");
    click(&mut harness, "Guide");
    take(&mut harness);
    press(&mut harness, Key::Enter);
    let open = json!({"target": "file", "path": "docs/guide.md"});
    assert_eq!(take(&mut harness), [ev("t", "open", open)]);
    press(&mut harness, Key::ArrowRight);
    press(&mut harness, Key::ArrowRight);
    press(&mut harness, Key::ArrowDown);
    press(&mut harness, Key::ArrowRight);
    press(&mut harness, Key::ArrowRight);
    assert_eq!(
        only(take(&mut harness), "toggle"),
        [
            json!({"id": "guide", "expanded": true}),
            json!({"id": "empty", "expanded": true})
        ]
    );
    // The root row folds everything; its id is "".
    click(&mut harness, "Docs");
    assert_eq!(
        only(take(&mut harness), "toggle"),
        [json!({"id": "", "expanded": false})]
    );
    assert!(!shows(&harness, "Guide"));
    // Hovered rows tint.
    harness.get_by_label("Docs").hover();
    harness.run_ok();
}

#[test]
fn narrow_rows_cut_labels_and_drop_details() {
    let source = json!({"items": [
        {"id": "a", "label": "A rather long label that cannot fit", "detail": "and its detail"},
        {"id": "b", "label": "B", "detail": "a detail that shows"}
    ]});
    let element = json!({"kind": "tree", "id": "t", "source": source});
    let view = PanelView::new(&compiled(element));
    let mut harness = sized(view, StandaloneHost::default(), egui::vec2(160.0, 200.0));
    let long = "A rather long label that cannot fit";
    harness.get_by_label(long).hover();
    harness.run_ok();
    assert!(harness.query_all_by_label(long).count() >= 1);
}

#[test]
fn data_that_isnt_a_tree_says_why() {
    let mut harness = harness(json!({"kind": "tree", "id": "t", "source": {"nope": 1}}));
    harness.get_by_label_contains(CANT);
    apply(
        &mut harness,
        vec![value("t", "value", typed(TREE, "not json"))],
    );
    harness.get_by_label_contains(CANT);
    let bad = Payload::json(&json!({"files": 3}));
    apply(&mut harness, vec![value("t", "value", bad)]);
    harness.get_by_label_contains(CANT);
    // The same bytes again are read once; a new tree replaces them.
    apply(&mut harness, vec![value("t", "value", files(&["x.rs"]))]);
    apply(&mut harness, vec![value("t", "value", files(&["x.rs"]))]);
    assert!(shows(&harness, "x.rs"));
}

#[test]
fn files_become_folders_by_path() {
    let removed = json!({"path": "gone.rs", "change": "removed"});
    let list = json!({"files": [
        {"path": "b/Z.rs"}, {"path": "b/a.rs"}, {"path": "a//deep/x.md"}, removed,
        {"path": "c"}, {"path": "c/inside.rs"}, {"path": "B.txt"}, {"path": "b.txt"}
    ]});
    let forest = model::read(&list).unwrap();
    let labels = |list: &[usize]| -> Vec<&str> {
        list.iter()
            .map(|at| forest.items[*at].label.as_str())
            .collect()
    };
    assert_eq!(labels(&forest.top), ["a", "b", "B.txt", "b.txt", "c"]);
    let b = forest.find("b").unwrap();
    assert_eq!(labels(&forest.items[b].children), ["a.rs", "Z.rs"]);
    let deep = forest.find("a/deep/x.md").unwrap();
    assert_eq!(forest.items[deep].depth, 2);
    assert_eq!(forest.ancestors(deep).len(), 2);
    assert!(forest.find("gone.rs").is_none());
    assert_eq!(
        forest.items[deep].open,
        Some(json!({"target": "file", "path": "a/deep/x.md"}))
    );
    assert!(forest.items[b].open.is_none() && forest.icons);
    // A file whose path a folder shares stays a file.
    let c = forest.find("c").unwrap();
    assert!(!forest.items[c].folder);
}

#[test]
fn tree_json_keeps_its_order_and_drops_repeated_ids() {
    let tree: Tree = serde_json::from_value(json!({"items": [
        {"id": "z", "label": "Zed", "children": [{"id": "z1", "label": "One"}]},
        {"id": "a", "label": "Ay"},
        {"id": "z", "label": "Again", "children": [{"id": "z2", "label": "Two"}]},
        {"id": "", "label": "Blank"}
    ]}))
    .unwrap();
    let forest = model::from_tree(&tree);
    assert_eq!(forest.items.len(), 4);
    assert!(forest.find("z2").is_none() && !forest.icons);
    let rows = model::rows(&forest, &|_| true);
    assert_eq!(rows.len(), 4);
    assert_eq!(model::rows(&forest, &|_| false).len(), 3);
    // Under a root row, the item with the root's id is dropped.
    let rooted = forest.rooted("Root");
    assert_eq!(rooted.items[0].id, ROOT_ID);
    assert_eq!(rooted.items.len(), 4);
    assert!(rooted.starts_open(0, 1));
    let z = rooted.find("z").unwrap();
    assert!(!rooted.starts_open(z, 1) && rooted.starts_open(z, 2));
    assert_eq!(rooted.items[rooted.find("z1").unwrap()].depth, 2);
}

#[test]
fn icons_by_name_and_extension() {
    for name in TREE_ICONS {
        let glyph = Glyph::named(name).unwrap();
        assert_eq!(glyph.name(false), name);
    }
    assert_eq!(Glyph::named("rocket"), None);
    assert_eq!(Glyph::Folder.name(true), "folder-open");
    let cases = [
        ("main.rs", Kind::Code),
        ("README.md", Kind::Text),
        ("data.JSON", Kind::Data),
        ("Cargo.toml", Kind::Config),
        (".gitignore", Kind::Config),
        ("Dockerfile", Kind::Config),
        ("logo.png", Kind::Image),
        ("take.flac", Kind::Media),
        ("notes", Kind::Plain),
        ("archive.zip", Kind::Plain),
    ];
    for (path, kind) in cases {
        assert_eq!(Glyph::for_path(path), Glyph::File(kind), "{path}");
    }
    let theme = Theme::dark();
    let mut tints: Vec<egui::Color32> = TREE_ICONS
        .iter()
        .filter_map(|name| Glyph::named(name))
        .map(|glyph| glyph.tint(&theme))
        .collect();
    tints.dedup();
    assert!(tints.len() >= 6, "{tints:?}");
}

#[test]
fn every_icon_paints_through_the_raw_controls() {
    let source = json!({"items": TREE_ICONS
        .iter()
        .map(|name| json!({"id": name, "label": name, "icon": name}))
        .collect::<Vec<_>>()});
    let mut harness = harness(json!({"kind": "tree", "id": "t", "source": source}));
    for name in TREE_ICONS {
        assert!(shows(&harness, name), "{name}");
    }
    harness.run_ok();
}
