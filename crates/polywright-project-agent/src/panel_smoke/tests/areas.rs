//! What a panel's areas show: a live run's Docs panel passed every check as
//! tabs over two empty scrolls, beside a recipe that showed a file the
//! project never had.

use std::path::Path;

use pipeui_core::test_support::FakeAssets;
use serde_json::{Value, json};

use super::super::world::project_docs;
use super::super::*;
use crate::tests::designer::put;

/// The errors of `report` that `rule` names, each as its pointer, its
/// message and its hint.
fn found(report: &Report, rule: Rule) -> Vec<(String, String, String)> {
    report
        .errors
        .iter()
        .filter(|error| error.message.starts_with(rule.word()))
        .map(|error| {
            let hint = error.hint.clone().unwrap_or_default();
            (error.pointer.clone(), error.message.clone(), hint)
        })
        .collect()
}

/// A project with the live run's docs: its README and two under docs/.
fn marketing(root: &Path) {
    put(root, "README.md", "# Seattle to Hawaii\n");
    put(root, "docs/posting-checklist.md", "# Posting checklist\n");
    put(root, "docs/brand-assets.md", "# Brand assets\n");
}

/// The live run's Docs panel as it landed: its builder took the Markdown
/// views out of the README and Architecture tabs and left their scrolls.
fn landed_docs() -> Value {
    json!({
        "pipeui": 1,
        "id": "campaign-docs",
        "title": "Docs",
        "ui": {"kind": "tabs", "labels": ["README", "Architecture", "All docs"], "children": [
            {"kind": "scroll", "children": []},
            {"kind": "scroll", "children": []},
            {"kind": "table", "id": "index", "empty": "No docs yet", "sortable": true}
        ]},
        "sources": {
            "doc-files": {"kind": "files", "globs": ["README.md", "docs/*.md"]}
        },
        "transforms": {
            "file-list": {"kind": "builtin", "name": "pick", "in": {"in": "application/vnd.pipeui.files+json"},
                "out": {"out": "application/json"}, "config": {"pointer": "/files", "default": []}}
        },
        "pipes": [{"from": "doc-files.value", "to": "index.value", "via": ["file-list"]}]
    })
}

#[test]
fn tabs_left_over_empty_scrolls_are_empty_areas_named_by_where_they_are() {
    let temp = tempfile::tempdir().unwrap();
    marketing(temp.path());
    let report = static_problems(
        &landed_docs(),
        &FakeAssets::default(),
        (temp.path(), temp.path()),
    );
    let empty = found(&report, Rule::EmptyArea);
    let pointers: Vec<&str> = empty.iter().map(|(at, _, _)| at.as_str()).collect();
    assert_eq!(pointers, ["/ui/children/0", "/ui/children/1"]);
    let (_, message, hint) = &empty[0];
    assert_eq!(
        message,
        "smoke test: an empty area: the scroll /ui/children/0 holds nothing, so it shows an empty \
         area"
    );
    // Named by their place, the tools reach them, and a tab goes with its
    // label.
    assert!(
        hint.contains("polywright__panel_remove_node {\"id\": \"/ui/children/0\"}"),
        "{hint}"
    );
    // A card with an id is named by it.
    let card = json!({"pipeui": 1, "id": "p", "title": "P", "ui": {"kind": "column", "children": [
        {"kind": "text", "text": "Hi"}, {"kind": "card", "id": "side", "title": "Side"}
    ]}});
    let report = static_problems(&card, &FakeAssets::default(), (temp.path(), temp.path()));
    let empty = found(&report, Rule::EmptyArea);
    assert_eq!(empty.len(), 1, "{report}");
    assert!(
        empty[0].1.contains("the card side holds nothing"),
        "{empty:?}"
    );
    assert!(
        empty[0].2.contains("{\"parent\": \"side\", ...}"),
        "{empty:?}"
    );
}

/// The docs-viewer recipe as it is: a README tab, and an Architecture tab
/// showing `docs/architecture.md`.
fn viewer() -> (Value, impl pipeui_core::host::AssetReader) {
    let recipe = polywright_core::pipe_recipes::get("docs-viewer").unwrap();
    let mut doc = recipe.document();
    doc["ui"] = json!({"kind": "tabs", "labels": ["README", "Architecture"], "children": [
        {"kind": "markdown", "id": "readme"}, {"kind": "markdown", "id": "architecture"}
    ]});
    doc["sources"] = json!({
        "readme-file": {"kind": "file", "path": "README.md"},
        "architecture-file": {"kind": "file", "path": "docs/architecture.md", "default": "None yet."}
    });
    doc["pipes"] = json!([
        {"from": "readme-file.value", "to": "readme.value"},
        {"from": "architecture-file.value", "to": "architecture.value"}
    ]);
    doc.as_object_mut().unwrap().remove("transforms");
    doc.as_object_mut().unwrap().remove("sinks");
    (doc, recipe.reader())
}

#[test]
fn a_markdown_view_of_a_file_the_project_lacks_names_the_docs_it_has() {
    let temp = tempfile::tempdir().unwrap();
    let (work, project) = (temp.path().join("work"), temp.path().join("project"));
    marketing(&project);
    // A doc its builder wrote in the workspace counts.
    put(&work, "docs/notes/today.md", "# Today\n");
    let (doc, assets) = viewer();
    let report = static_problems(&doc, &assets, (&work, &project));
    let missing = found(&report, Rule::MissingFile);
    assert_eq!(missing.len(), 1, "{missing:?}");
    let (at, message, hint) = &missing[0];
    assert_eq!(at, "/sources/architecture-file/path");
    assert_eq!(
        message,
        "smoke test: shows a missing file: architecture shows docs/architecture.md, which the \
         project doesn't have, so it shows nothing of it"
    );
    assert_eq!(
        hint,
        "Point architecture-file at a doc the project has (README.md, docs/brand-assets.md, \
         docs/notes/today.md, docs/posting-checklist.md): polywright__panel_patch {\"id\": \
         \"architecture-file\", \"set\": {\"path\": \"README.md\"}}; or write \
         docs/architecture.md first, under docs/; or take architecture out (a tab goes with its \
         label)."
    );
    // Pointed at a doc the project has, it is clean.
    let mut fixed = doc.clone();
    fixed["sources"]["architecture-file"]["path"] = json!("docs/brand-assets.md");
    let report = static_problems(&fixed, &assets, (&work, &project));
    assert!(found(&report, Rule::MissingFile).is_empty(), "{report}");
    // A project with no docs at all is told to write one.
    let bare = tempfile::tempdir().unwrap();
    let report = static_problems(&doc, &assets, (bare.path(), bare.path()));
    let missing = found(&report, Rule::MissingFile);
    assert_eq!(missing.len(), 2, "{missing:?}");
    assert!(
        missing[0]
            .2
            .starts_with("The project has no Markdown docs yet: write "),
        "{missing:?}"
    );
    // A world that reads no project calls no file missing.
    let compiled =
        pipeui_core::compile(&doc, &polywright_core::pipe_catalog::catalog(), &assets).unwrap();
    let mut report = Report::new();
    let world = World::new(BTreeMap::new(), None, Arc::new(|_| None));
    statics::statics(&compiled, &world, &mut report);
    assert!(found(&report, Rule::MissingFile).is_empty(), "{report}");
}

#[test]
fn a_project_s_docs_are_its_markdown_at_the_top_and_under_docs() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(root, "README.md", "");
    put(root, "CHANGES.MD", "");
    put(root, "notes.txt", "");
    put(root, "src/deep.md", "");
    put(root, "docs/a/b/c/three.md", "");
    put(root, "docs/a/b/c/d/four.md", "");
    put(root, "docs/.hidden/secret.md", "");
    let docs = project_docs(&[root, &root.join("missing")]);
    assert_eq!(docs, ["CHANGES.MD", "README.md", "docs/a/b/c/three.md"]);
    for n in 0..50 {
        put(root, &format!("docs/many/{n:02}.md"), "");
    }
    assert_eq!(project_docs(&[root]).len(), 40);
}

#[test]
fn the_docs_viewer_made_with_a_project_s_docs_shows_each_and_checks_clean() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    marketing(root);
    let recipe = polywright_core::pipe_recipes::get("docs-viewer").unwrap();
    // What the live run's brief asked for: README, Posting Checklist and
    // Brand Assets, each a tab.
    let docs = json!([
        {"label": "README", "path": "README.md"},
        {"label": "Posting Checklist", "path": "docs/posting-checklist.md"},
        {"label": "Brand Assets", "path": "docs/brand-assets.md"}
    ]);
    let made = crate::panel_recipe::made("docs-viewer", &json!({"docs": docs}), "campaign-docs");
    let doc = made.unwrap().doc;
    assert_eq!(
        doc["ui"]["labels"],
        json!(["README", "Posting Checklist", "Brand Assets", "All docs"])
    );
    let report = static_problems(&doc, &recipe.reader(), (root, root));
    assert!(report.errors.is_empty(), "{report}");
    // As the recipe is, it shows the README the project has, and lists
    // the rest.
    let plain = crate::panel_recipe::made("docs-viewer", &json!({}), "docs").unwrap();
    let report = static_problems(&plain.doc, &recipe.reader(), (root, root));
    assert!(report.errors.is_empty(), "{report}");
}
