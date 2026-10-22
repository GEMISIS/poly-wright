use std::collections::BTreeMap;

use polywright_testkit::projects::{game_folder, rust_workspace, write_files};

use super::*;

fn crates_layout() -> Layout {
    Layout {
        discover: Some("crates/*/Cargo.toml".to_string()),
        parts: BTreeMap::from([
            ("manifest".to_string(), "Cargo.toml".to_string()),
            ("source".to_string(), "src/**/*.rs".to_string()),
        ]),
        ..Layout::new("crates", "{id}/{slot}.{ext}")
    }
}

fn paths(item: &Adopted) -> Vec<(&str, &str)> {
    item.parts
        .iter()
        .map(|(slot, path)| (slot.as_str(), path.as_str()))
        .collect()
}

#[test]
fn a_crate_layout_adopts_each_crate_folder_in_place() {
    let dir = tempfile::tempdir().unwrap();
    rust_workspace(dir.path());
    let layout = crates_layout();
    assert_eq!(layout.check(), Ok(()));
    assert!(layout.adopts());
    let items = layout.discover_items(dir.path());
    let ids: Vec<&str> = items.iter().map(|item| item.id.as_str()).collect();
    assert_eq!(ids, ["gears-cli", "gears-core"]);
    assert_eq!(items[1].dir, "crates/gears-core");
    assert_eq!(
        paths(&items[1]),
        [
            ("manifest", "crates/gears-core/Cargo.toml"),
            ("source", "crates/gears-core/src/lib.rs"),
            ("source", "crates/gears-core/src/wheel.rs"),
        ]
    );
    // A new crate's files go in its own folder, where its globs find them:
    // its manifest as named, its sources at a path `src/**/*.rs` matches.
    let path = |slot: &str, n: usize, ext: &str| {
        layout
            .path_for("gears-web", slot, n, ext)
            .unwrap()
            .as_str()
            .to_owned()
    };
    assert_eq!(path("manifest", 1, "toml"), "crates/gears-web/Cargo.toml");
    assert_eq!(path("source", 1, "rs"), "crates/gears-web/src/gears-web.rs");
    assert_eq!(
        path("source", 2, "rs"),
        "crates/gears-web/src/gears-web-2.rs"
    );
    // A slot with no glob, or one no file can be told from, follows the
    // template.
    assert_eq!(path("docs", 1, "md"), "crates/gears-web/docs.md");
    let odd = Layout {
        parts: BTreeMap::from([("source".to_string(), "src/?.rs".to_string())]),
        ..crates_layout()
    };
    assert_eq!(
        odd.path_for("gears-web", "source", 1, "rs")
            .unwrap()
            .as_str(),
        "crates/gears-web/source.rs"
    );
    assert_eq!(fill("{x}.*", "a", "png"), Some("{x}.png".to_string()));
    assert_eq!(fill("**", "a", "png"), None);
    assert_eq!(numbered("a", 0), "a");
}

#[test]
fn a_file_layout_adopts_each_file_named_after_it() {
    let dir = tempfile::tempdir().unwrap();
    game_folder(dir.path());
    write_files(
        dir.path(),
        &[("scenes/level_1.png", "thumb"), ("scenes/notes", "x")],
    );
    let layout = Layout {
        discover: Some("scenes/*.tscn".to_string()),
        parts: BTreeMap::from([
            ("scene".to_string(), "{id}.tscn".to_string()),
            ("thumb".to_string(), "{id}.png".to_string()),
        ]),
        ..Layout::new("scenes", "{id}.{ext}")
    };
    let items = layout.discover_items(dir.path());
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].id, "level_1");
    assert_eq!(items[0].dir, "scenes");
    assert_eq!(
        paths(&items[0]),
        [
            ("scene", "scenes/level_1.tscn"),
            ("thumb", "scenes/level_1.png")
        ]
    );
    assert_eq!(paths(&items[1]), [("scene", "scenes/main.tscn")]);
    assert_eq!(layout.item_dir("x").as_deref(), Some("scenes"));
    assert_eq!(
        layout.path_for("boss", "thumb", 1, "png").unwrap().as_str(),
        "scenes/boss.png"
    );
}

#[test]
fn ids_are_record_ids_and_every_match_gets_its_own() {
    assert_eq!(item_id("My Level (v2)"), "My-Level--v2");
    assert_eq!(item_id("..."), "");
    let dir = tempfile::tempdir().unwrap();
    write_files(
        dir.path(),
        &[
            ("levels/a b.json", "{}"),
            ("levels/a-b.json", "{}"),
            ("levels/a.json", "{}"),
            ("levels/a.b.json", "{}"),
            ("levels/日本.json", "{}"),
            ("levels/森.json", "{}"),
            ("apps/web/package.json", "{}"),
            ("libs/web/package.json", "{}"),
        ],
    );
    let layout = Layout {
        discover: Some("levels/*.json".to_string()),
        ..Layout::new("levels", "{id}.{ext}")
    };
    let items = layout.discover_items(dir.path());
    let ids: Vec<&str> = items.iter().map(|item| item.id.as_str()).collect();
    // Named by the file without its last extension; a name already taken,
    // or one that leaves no id, is numbered rather than left out.
    assert_eq!(ids, ["a-b", "a-b-2", "a-b-3", "a", "item", "item-2"]);
    assert_eq!(
        layout.discover_item(dir.path(), "a-b-3").unwrap().dir,
        "levels"
    );
    assert_eq!(layout.discover_item(dir.path(), "zzz"), None);
    let packages = Layout {
        discover: Some("*/*/package.json".to_string()),
        ..Layout::new("packages", "{id}.{ext}")
    };
    let found = packages.discover_items(dir.path());
    let ids: Vec<(&str, &str)> = found
        .iter()
        .map(|item| (item.id.as_str(), item.dir.as_str()))
        .collect();
    assert_eq!(ids, [("web", "apps/web"), ("web-2", "libs/web")]);
}

#[test]
fn a_layout_that_adopts_nothing_finds_nothing_and_knows_no_item_folder() {
    let dir = tempfile::tempdir().unwrap();
    rust_workspace(dir.path());
    let plain = Layout::new("crates", "{id}-{slot}.{ext}");
    assert!(!plain.adopts());
    assert_eq!(plain.discover_items(dir.path()), []);
    assert_eq!(plain.item_dir("x"), None);
    let deep = Layout {
        discover: Some("packages/**/package.json".to_string()),
        ..plain.clone()
    };
    assert_eq!(deep.item_dir("x"), None);
    let at_root = Layout {
        discover: Some("*.fcpxml".to_string()),
        ..plain
    };
    assert_eq!(at_root.item_dir("x"), None);
}

#[test]
fn deep_globs_follow_folders_skip_hidden_ones_and_stop_at_the_depth_limit() {
    let dir = tempfile::tempdir().unwrap();
    let deep = format!("{}/x.json", ["d"; MAX_DEPTH + 2].join("/"));
    write_files(
        dir.path(),
        &[
            ("packages/web/package.json", "{}"),
            ("packages/tools/lint/package.json", "{}"),
            ("packages/.cache/package.json", "{}"),
            (
                "packages/package.json/inner.txt",
                "a folder named like the file",
            ),
            (&deep, "{}"),
        ],
    );
    let found = walk(dir.path(), "", "packages/**/package.json", 10);
    assert_eq!(
        found,
        [
            "packages/tools/lint/package.json",
            "packages/web/package.json"
        ]
    );
    assert_eq!(walk(dir.path(), "", "**/x.json", 10), Vec::<String>::new());
    // `**/**` is `**`, and a trailing `**` takes every file below.
    assert_eq!(
        walk(dir.path(), "", "packages/**/**/package.json", 10),
        found
    );
    assert_eq!(walk(dir.path(), "", "packages/**", 10).len(), 3);
    // A file where the glob wants a folder is passed over.
    assert_eq!(
        walk(dir.path(), "", "packages/web/package.json/x", 10),
        Vec::<String>::new()
    );
    assert_eq!(walk(dir.path(), "", "packages/*/package.json", 1).len(), 1);
    assert_eq!(walk(dir.path(), "missing", "*", 10), Vec::<String>::new());
}

#[test]
fn the_walk_sees_the_project_as_git_does_and_leaves_build_output_alone() {
    let dir = tempfile::tempdir().unwrap();
    rust_workspace(dir.path());
    write_files(
        dir.path(),
        &[
            (".gitignore", "generated/\n"),
            ("crates/gears-core/generated/out.rs", ""),
            ("crates/gears-core/target/debug/x.rs", ""),
            // A module named like build output, not beside a manifest.
            ("crates/gears-core/src/build/mod.rs", ""),
            ("crates/gears-core/src/node_modules/x.rs", ""),
        ],
    );
    let found = walk(dir.path(), "crates/gears-core", "**/*.rs", 50);
    assert_eq!(
        found,
        [
            "crates/gears-core/src/build/mod.rs",
            "crates/gears-core/src/lib.rs",
            "crates/gears-core/src/wheel.rs",
            "crates/gears-core/tests/turns.rs",
        ]
    );
}

#[test]
fn an_adopting_layout_s_globs_must_stay_inside_the_project() {
    let layout = crates_layout();
    let with = |discover: &str| Layout {
        discover: Some(discover.to_string()),
        ..layout.clone()
    };
    for bad in [
        "/crates/*/Cargo.toml",
        "../*/Cargo.toml",
        "crates//*",
        ".polywright/*/x",
        "a\\*",
    ] {
        let problem = with(bad).check().unwrap_err();
        assert!(problem.contains("relative glob"), "{bad}: {problem}");
    }
    assert!(
        with("crates/core/Cargo.toml")
            .check()
            .unwrap_err()
            .contains("names one file")
    );
    let bad_part = Layout {
        parts: BTreeMap::from([("source".to_string(), "../src/*.rs".to_string())]),
        ..layout.clone()
    };
    assert!(bad_part.check().unwrap_err().contains("part \"source\""));
    let no_discover = Layout {
        discover: None,
        ..layout
    };
    assert!(no_discover.check().unwrap_err().contains("add discover"));
}

#[test]
fn a_kind_s_layout_may_adopt_only_its_own_or_inherited_parts() {
    let crate_kind = |parts: &str| -> KindDefParts {
        toml::from_str(&format!(
            r#"
id = "crate"
name = "Crate"
{parts}

[[parts]]
name = "manifest"
accepts = ["application/toml"]

[layout]
folder = "crates"
discover = "crates/*/Cargo.toml"
parts = {{ manifest = "Cargo.toml", content = "src/lib.rs" }}
"#
        ))
        .unwrap()
    };
    let (_, problems) = super::super::KindCatalog::with_project(vec![crate_kind("")]);
    assert_eq!(problems.len(), 1);
    assert!(problems[0].message.contains("the part \"content\""));
    let (catalog, problems) =
        super::super::KindCatalog::with_project(vec![crate_kind("extends = \"file\"")]);
    assert_eq!(problems, []);
    assert!(catalog.get("crate").is_some());
}

type KindDefParts = super::super::KindDef;
