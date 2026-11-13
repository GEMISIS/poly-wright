use egui::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;

use super::*;
use crate::tests::{ViewBench, item, view_harness};

fn size() -> egui::Vec2 {
    egui::vec2(420.0, 400.0)
}

fn files() -> Vec<SliceItem> {
    vec![
        item("file", "src/main.rs", json!({})),
        item("file", "src/lib.rs", json!({})),
        item("file", "README.md", json!({})),
        item(
            "file",
            "docs/guide/intro.md",
            json!({"where": "manual/intro.md"}),
        ),
    ]
}

#[test]
fn an_items_path_is_its_field_else_the_id_half_of_its_key() {
    let one = &files()[3];
    assert_eq!(path_of(one, Some("where")), "manual/intro.md");
    assert_eq!(path_of(one, Some("absent")), "docs/guide/intro.md");
    assert_eq!(path_of(one, None), "docs/guide/intro.md");
    let mut loose = item("file", "x", json!({}));
    loose.key = "plain".into();
    assert_eq!(path_of(&loose, None), "plain");
}

#[test]
fn an_item_whose_path_field_gives_no_segment_sits_under_its_id() {
    let items = vec![
        item("file", "empty", json!({"where": ""})),
        item("file", "slashes", json!({"where": "//"})),
        item("file", "normal", json!({"where": "a/b.md"})),
    ];
    assert_eq!(path_of(&items[0], Some("where")), "empty");
    assert_eq!(path_of(&items[1], Some("where")), "slashes");
    let root = build(&items, Some("where"));
    let all = rows(&root, &[]);
    let names: Vec<&str> = all.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(names, ["a", "b.md", "empty", "slashes"]);
    assert_eq!(all[2].key.as_deref(), Some("file/empty"));
    assert_eq!(all[3].key.as_deref(), Some("file/slashes"));
}

#[test]
fn folders_come_first_and_closed_ones_hide_their_children() {
    let root = build(&files(), None);
    let all = rows(&root, &[]);
    let names: Vec<&str> = all.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "docs",
            "guide",
            "intro.md",
            "src",
            "lib.rs",
            "main.rs",
            "README.md"
        ]
    );
    assert!(all[0].folder && all[0].open && all[0].key.is_none());
    assert_eq!(all[2].depth, 2);
    assert_eq!(all[2].key.as_deref(), Some("file/docs/guide/intro.md"));
    let folded = rows(&root, &["docs".to_owned(), "src/lib".to_owned()]);
    let names: Vec<&str> = folded.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(names, ["docs", "src", "lib.rs", "main.rs", "README.md"]);
    assert!(!folded[0].open);
    // A file on a path with empty segments still lands.
    let odd = build(&[item("file", "/a//b", json!({}))], None);
    assert_eq!(rows(&odd, &[]).len(), 2);
}

/// A bench of the files, picked from (`ctl.select` attached).
fn picking() -> ViewBench {
    let mut bench = ViewBench::new(ModelSlice::Collection { items: files() });
    bench.needs.pick = true;
    bench
}

#[test]
fn a_tree_folds_and_reports_a_click_on_an_item() {
    let mut harness = view_harness(Tree, picking(), size());
    assert!(
        harness
            .query_by_role_and_label(Role::TreeItem, "main.rs")
            .is_some()
    );
    harness.get_by_role_and_label(Role::TreeItem, "src").click();
    harness.run_ok();
    assert!(
        harness
            .query_by_role_and_label(Role::TreeItem, "main.rs")
            .is_none()
    );
    assert_eq!(harness.state().state["closed"], json!(["src"]));
    // Open again.
    harness.get_by_role_and_label(Role::TreeItem, "src").click();
    harness.run_ok();
    assert!(
        harness
            .query_by_role_and_label(Role::TreeItem, "main.rs")
            .is_some()
    );
    harness
        .get_by_role_and_label(Role::TreeItem, "main.rs")
        .click();
    harness.run_ok();
    assert!(
        harness
            .state()
            .responses
            .iter()
            .any(|r| r.clicked.as_deref() == Some("file/src/main.rs"))
    );
    assert!(
        harness
            .state()
            .responses
            .iter()
            .any(|r| r.hovered.as_deref() == Some("file/src/main.rs"))
    );
}

#[test]
fn the_selected_item_is_marked_and_the_path_prop_is_followed() {
    let mut bench =
        ViewBench::new(ModelSlice::Collection { items: files() }).props(json!({"path": "where"}));
    bench.selected = vec!["file/docs/guide/intro.md".into()];
    let harness = view_harness(Tree, bench, size());
    let node = harness.get_by_role_and_label(Role::TreeItem, "intro.md");
    assert_eq!(
        node.accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True)
    );
    assert!(
        harness
            .query_by_role_and_label(Role::TreeItem, "manual")
            .is_some()
    );
}

#[test]
fn an_asset_slice_is_a_one_node_tree() {
    let harness = view_harness(
        Tree,
        ViewBench::new(ModelSlice::Asset {
            item: item("file", "a/b.txt", json!({})),
            slot: "content".into(),
        }),
        size(),
    );
    assert!(
        harness
            .query_by_role_and_label(Role::TreeItem, "b.txt")
            .is_some()
    );
}

#[test]
fn one_item_is_a_one_node_tree_and_the_wrong_slices_say_so() {
    let harness = view_harness(
        Tree,
        ViewBench::new(ModelSlice::Item {
            item: item("file", "a/b.txt", json!({})),
        }),
        size(),
    );
    assert!(
        harness
            .query_by_role_and_label(Role::TreeItem, "b.txt")
            .is_some()
    );
    let harness = view_harness(
        Tree,
        ViewBench::new(ModelSlice::Collection { items: Vec::new() }),
        size(),
    );
    assert!(harness.query_by_label("Nothing here").is_some());
    let harness = view_harness(Tree, ViewBench::new(ModelSlice::Pending), size());
    assert!(harness.query_by_label("Working on it...").is_some());
    let harness = view_harness(
        Tree,
        ViewBench::new(ModelSlice::Value { value: json!(1) }),
        size(),
    );
    assert!(
        harness
            .query_by_label("view.tree cannot show a value")
            .is_some()
    );
}

#[test]
fn a_tree_nothing_picks_from_has_items_that_do_not_look_clickable() {
    // Live run 9's Open in Godot tab: a file tree with no ctl.select, whose
    // rows lit up under the pointer and did nothing when clicked.
    let mut harness = view_harness(
        Tree,
        ViewBench::new(ModelSlice::Collection { items: files() }),
        size(),
    );
    let click = egui::accesskit::Action::Click;
    let file = harness.get_by_role_and_label(Role::TreeItem, "main.rs");
    assert!(!file.accesskit_node().data().supports_action(click));
    // Folders still fold.
    let folder = harness.get_by_role_and_label(Role::TreeItem, "src");
    assert!(folder.accesskit_node().data().supports_action(click));
    let at = harness
        .get_by_role_and_label(Role::TreeItem, "main.rs")
        .rect()
        .center();
    harness.hover_at(at);
    harness.run_ok();
    harness.drag_at(at);
    harness.run_ok();
    harness.drop_at(at);
    harness.run_ok();
    assert!(
        harness
            .state()
            .responses
            .iter()
            .all(|r| r.clicked.is_none() && r.hovered.is_none())
    );
    // Picked from, they do.
    let harness = view_harness(Tree, picking(), size());
    let file = harness.get_by_role_and_label(Role::TreeItem, "main.rs");
    assert!(file.accesskit_node().data().supports_action(click));
}

#[test]
fn a_tree_filling_its_pane_runs_to_its_bottom() {
    // Live run 9's Open in Godot file tree stopped at 480 px in a pane
    // that ran on below it.
    let many: Vec<SliceItem> = (0..60)
        .map(|n| item("file", &format!("scripts/f{n:02}.gd"), json!({})))
        .collect();
    let lowest = |fill: bool| {
        let mut bench = ViewBench::new(ModelSlice::Collection {
            items: many.clone(),
        });
        bench.fill = fill;
        let harness = view_harness(Tree, bench, egui::vec2(420.0, 900.0));
        harness
            .query_all_by_role(Role::TreeItem)
            .map(|node| node.rect().bottom())
            .fold(0.0_f32, f32::max)
    };
    assert!(lowest(true) > 850.0, "{}", lowest(true));
    assert!(lowest(false) < MAX_HEIGHT + 100.0, "{}", lowest(false));
}
