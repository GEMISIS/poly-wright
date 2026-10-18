//! Tests for the structure rules.
//!
//! A sibling file so the fixtures stay out of the production-line count, the
//! layout Leviath's xtask uses for its larger suites.

use super::*;
use crate::workspace::{member, workspace_root};

fn reader(files: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Result<String> {
    move |p: &str| {
        files
            .iter()
            .find(|(name, _)| *name == p)
            .map(|(_, body)| (*body).to_owned())
            .ok_or_else(|| anyhow::anyhow!("no such fixture: {p}"))
    }
}

fn measured(path: &str, lines: usize) -> Measured {
    Measured {
        path: path.to_owned(),
        lines,
    }
}

fn args(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

/// A member with this manifest body under a `[package]` header.
fn member_with(path: &str, body: &str) -> Member {
    member(path, format!("[package]\nname = \"m\"\n{body}")).unwrap()
}

/// Write `files` under a fresh temp directory.
fn tree(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (path, body) in files {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, body).unwrap();
    }
    dir
}

const INHERITS: &str = "[lints]\nworkspace = true\n";

/// A small workspace that passes every rule.
fn passing_tree() -> tempfile::TempDir {
    tree(&[
        (
            "Cargo.toml",
            "[workspace]\nmembers = [\"crates/polywright-ui\", \"xtask\"]\n",
        ),
        (
            "crates/polywright-ui/Cargo.toml",
            "[package]\nname = \"polywright-ui\"\n[dependencies]\neframe = \"0.37\"\n[lints]\nworkspace = true\n",
        ),
        ("crates/polywright-ui/src/lib.rs", "//! UI.\n"),
        ("crates/polywright-ui/tests/ui.rs", "//! Tests.\n"),
        ("crates/polywright-ui/target/debug/build.rs", "junk\n"),
        (
            "xtask/Cargo.toml",
            "[package]\nname = \"xtask\"\n[lints]\nworkspace = true\n",
        ),
        ("xtask/src/main.rs", "fn main() {}\n"),
        ("xtask/README.md", "not rust\n"),
    ])
}

// ── Mode ─────────────────────────────────────────────────────────────────────

#[test]
fn mode_parses_its_forms() {
    assert_eq!(StructureMode::parse(&[]).unwrap(), StructureMode::Check);
    assert_eq!(
        StructureMode::parse(&args(&["--check"])).unwrap(),
        StructureMode::Check
    );
    assert_eq!(
        StructureMode::parse(&args(&["--list"])).unwrap(),
        StructureMode::List
    );
    let err = StructureMode::parse(&args(&["--list", "--nope"])).unwrap_err();
    assert!(err.to_string().contains("--list --nope"), "{err}");
}

// ── Counting ─────────────────────────────────────────────────────────────────

#[test]
fn production_lines_stops_at_the_test_module() {
    let src = "one\ntwo\n#[cfg(test)]\nmod tests {\n    fn a() {}\n}\n";
    assert_eq!(production_lines(src), 2);
}

#[test]
fn an_indented_cfg_test_is_not_the_test_section() {
    let src = "one\n    #[cfg(test)]\n    field: u8,\ntwo\n";
    assert_eq!(production_lines(src), 4);
}

#[test]
fn a_file_with_no_tests_counts_every_line() {
    assert_eq!(production_lines("a\nb\nc\n"), 3);
}

#[test]
fn production_resumes_after_a_test_item() {
    let src =
        "one\n#[cfg(test)]\nmod a {\n    fn x() {}\n}\ntwo\nthree\n#[cfg(test)]\nmod b {\n}\n";
    assert_eq!(production_lines(src), 3);
}

#[test]
fn a_sibling_test_module_declaration_is_one_item() {
    assert_eq!(production_lines("one\n#[cfg(test)]\nmod tests;\ntwo\n"), 2);
}

#[test]
fn a_test_only_import_does_not_end_the_count() {
    let src = "use a::B;\n#[cfg(test)]\nuse c::D;\nfn one() {}\nfn two() {}\n";
    assert_eq!(production_lines(src), 3);
}

#[test]
fn stacked_attributes_belong_to_the_test_item() {
    let src = "one\n#[cfg(test)]\n#[rustfmt::skip]\nmod tests {\n    fn a() {}\n}\ntwo\n";
    assert_eq!(production_lines(src), 2);
}

#[test]
fn cfg_all_test_is_a_test_item_too() {
    let src = "one\n#[cfg(all(test, unix))]\nmod tests {\n    fn a() {}\n}\n";
    assert_eq!(production_lines(src), 1);
}

#[test]
fn an_attribute_at_the_end_of_the_file_is_skipped() {
    assert_eq!(production_lines("one\n#[cfg(test)]\n"), 1);
    assert_eq!(production_lines("one\n#[cfg(test)]\n#[rustfmt::skip]\n"), 1);
}

#[test]
fn slice_and_tuple_closers_end_a_test_item() {
    let slice = "one\n#[cfg(test)]\nstatic X: &[u8] = &[\n    1,\n];\ntwo\n";
    assert_eq!(production_lines(slice), 2);
    let tuple = "one\n#[cfg(test)]\nstruct T(\n    u8,\n);\ntwo\n";
    assert_eq!(production_lines(tuple), 2);
}

/// A bare `)` at column zero (inside a raw string, say) does not close the
/// item; only the exact closers do.
#[test]
fn a_bare_paren_does_not_close_a_test_item() {
    let src = "one\n#[cfg(test)]\nmod tests {\n    const S: &str = r\"\n)\n\";\n}\ntwo\n";
    assert_eq!(production_lines(src), 2);
}

#[test]
fn test_paths_are_recognised_by_every_convention() {
    for p in [
        "crates/x/src/tests.rs",
        "crates/x/src/host_tests.rs",
        "crates/x/tests/integration.rs",
        "xtask/tests/integration.rs",
    ] {
        assert!(is_test_path(p), "{p}");
    }
    for p in ["crates/x/src/lib.rs", "crates/x/src/testing.rs"] {
        assert!(!is_test_path(p), "{p}");
    }
}

#[test]
fn measure_skips_tests_and_sorts_longest_first() {
    const FILES: &[(&str, &str)] = &[
        ("a.rs", "x\nx\nx\n"),
        ("b.rs", "x\n"),
        ("tests.rs", "x\nx\nx\nx\nx\n"),
    ];
    let paths = args(&["b.rs", "a.rs", "tests.rs"]);
    assert_eq!(
        measure(&paths, &reader(FILES)).unwrap(),
        vec![measured("a.rs", 3), measured("b.rs", 1)]
    );
}

#[test]
fn a_read_failure_is_reported_rather_than_swallowed() {
    const FILES: &[(&str, &str)] = &[];
    let err = measure(&args(&["missing.rs"]), &reader(FILES)).unwrap_err();
    assert!(err.to_string().contains("missing.rs"), "{err}");
}

#[test]
fn the_cap_is_at_most_not_fewer_than() {
    assert!(!measured("a.rs", MAX_PRODUCTION_LINES).is_over());
    assert!(measured("a.rs", MAX_PRODUCTION_LINES + 1).is_over());
}

// ── Walking ──────────────────────────────────────────────────────────────────

#[test]
fn walk_finds_rust_files_and_skips_build_output() {
    let dir = passing_tree();
    assert_eq!(
        walk(dir.path(), SOURCE_DIRS).unwrap(),
        vec![
            "crates/polywright-ui/src/lib.rs",
            "crates/polywright-ui/tests/ui.rs",
            "xtask/src/main.rs",
        ]
    );
}

#[test]
fn walk_fails_on_a_missing_directory() {
    let dir = tree(&[]);
    let err = walk(dir.path(), &["crates"]).unwrap_err();
    assert!(err.to_string().contains("crates"), "{err}");
}

// ── Lints ────────────────────────────────────────────────────────────────────

#[test]
fn a_member_inheriting_the_lints_is_fine() {
    assert!(
        lint_gaps(&[member_with("crates/a", INHERITS)])
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_member_without_inherited_lints_is_reported() {
    let gaps = lint_gaps(&[
        member_with("crates/none", ""),
        member_with("crates/false", "[lints]\nworkspace = false\n"),
        member_with("crates/own", "[lints.rust]\nunsafe_code = \"allow\"\n"),
        member_with("crates/fine", INHERITS),
    ])
    .unwrap();
    assert_eq!(gaps.len(), 3, "{gaps:?}");
    assert!(
        gaps[0].starts_with("crates/none/Cargo.toml has no"),
        "{gaps:?}"
    );
    assert!(gaps[2].starts_with("crates/own/Cargo.toml"), "{gaps:?}");
}

#[test]
fn a_malformed_member_manifest_is_an_error() {
    let broken = Member {
        path: "crates/x".to_owned(),
        name: "x".to_owned(),
        manifest: "[lints\n".to_owned(),
    };
    assert!(lint_gaps(&[broken]).is_err());
}

// ── UI dependencies ──────────────────────────────────────────────────────────

#[test]
fn the_ui_may_depend_on_anything_off_the_list() {
    let ui = "[package]\nname = \"polywright-ui\"\n[dependencies]\neframe = \"0.37\"\n\
              polywright-core = { workspace = true }\n[dev-dependencies]\ntokio = \"1\"\n";
    assert!(ui_dependency_violations(ui).unwrap().is_empty());
    assert!(
        ui_dependency_violations("[package]\nname = \"x\"\n")
            .unwrap()
            .is_empty()
    );
}

#[test]
fn every_banned_ui_dependency_is_reported() {
    let ui = "[dependencies]\ntokio = \"1\"\nreqwest = { workspace = true }\n\
              rodio = { workspace = true }\ncpal = \"0.15\"\nureq = \"2\"\neframe = \"0.37\"\n";
    let found = ui_dependency_violations(ui).unwrap();
    assert_eq!(found.len(), 5, "{found:?}");
    for banned in UI_DENYLIST {
        let needle = format!("`{banned}` in [dependencies]");
        assert!(
            found.iter().any(|m| m.contains(&needle)),
            "{needle}: {found:?}"
        );
    }
    assert!(found[0].contains("the UI thread never blocks"), "{found:?}");
}

#[test]
fn a_renamed_or_target_specific_ui_dependency_is_still_caught() {
    let ui = "[dependencies]\nrt = { package = \"tokio\", version = \"1\" }\n\
              [target.'cfg(unix)'.dependencies]\ncpal = \"0.15\"\n\
              [target.'cfg(windows)'.dev-dependencies]\nrodio = \"0.23\"\n";
    let found = ui_dependency_violations(ui).unwrap();
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].contains("`tokio` in [dependencies]"), "{found:?}");
    assert!(
        found[1].contains("`cpal` in [target.'cfg(unix)'.dependencies]"),
        "{found:?}"
    );
}

#[test]
fn a_malformed_ui_manifest_is_an_error() {
    assert!(ui_dependency_violations("[dependencies\n").is_err());
}

// ── Reporting ────────────────────────────────────────────────────────────────

#[test]
fn problems_lists_every_rule_in_order() {
    let found = problems(
        &[
            measured("crates/x/src/long.rs", MAX_PRODUCTION_LINES + 1),
            measured("crates/x/src/short.rs", 10),
        ],
        &[member_with("crates/x", "")],
        "[dependencies]\nrodio = \"0.23\"\n",
    )
    .unwrap();
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(
        found[0].starts_with("crates/x/src/long.rs holds 1201"),
        "{found:?}"
    );
    assert!(found[1].contains("[lints] workspace = true"), "{found:?}");
    assert!(found[2].contains("`rodio`"), "{found:?}");
}

#[test]
fn problems_propagates_a_malformed_manifest() {
    let broken = Member {
        path: "crates/x".to_owned(),
        name: "x".to_owned(),
        manifest: "[lints\n".to_owned(),
    };
    assert!(problems(&[], &[broken], "").is_err());
    assert!(problems(&[], &[], "[dependencies\n").is_err());
}

#[test]
fn report_passes_clean_and_fails_on_any_problem() {
    assert!(report(&[], 3).is_ok());
    let err = report(&["one".to_owned(), "two".to_owned()], 3).unwrap_err();
    assert_eq!(err.to_string(), "2 structural problem(s); see above");
}

#[test]
fn list_mode_prints_and_never_fails() {
    print_list(&[measured("anything.rs", 99_999)]);
    let dir = passing_tree();
    std::fs::write(
        dir.path().join("xtask/src/main.rs"),
        "x\n".repeat(MAX_PRODUCTION_LINES + 1),
    )
    .unwrap();
    assert!(run_in(dir.path(), StructureMode::List).is_ok());
    assert!(run_in(dir.path(), StructureMode::Check).is_err());
}

#[test]
fn run_in_passes_a_clean_tree_and_fails_a_broken_one() {
    let dir = passing_tree();
    assert!(run_in(dir.path(), StructureMode::Check).is_ok());

    std::fs::write(
        dir.path().join("crates/polywright-ui/Cargo.toml"),
        "[package]\nname = \"polywright-ui\"\n[dependencies]\ntokio = \"1\"\n[lints]\nworkspace = true\n",
    )
    .unwrap();
    assert!(run_in(dir.path(), StructureMode::Check).is_err());
}

#[test]
fn run_in_fails_when_the_tree_cannot_be_read() {
    let empty = tree(&[]);
    assert!(run_in(empty.path(), StructureMode::Check).is_err());

    let no_root = passing_tree();
    std::fs::remove_file(no_root.path().join("Cargo.toml")).unwrap();
    assert!(run_in(no_root.path(), StructureMode::Check).is_err());

    let no_ui = passing_tree();
    std::fs::write(
        no_ui.path().join("Cargo.toml"),
        "[workspace]\nmembers = [\"xtask\"]\n",
    )
    .unwrap();
    std::fs::remove_file(no_ui.path().join("crates/polywright-ui/Cargo.toml")).unwrap();
    let err = run_in(no_ui.path(), StructureMode::Check).unwrap_err();
    assert!(err.to_string().contains(UI_MANIFEST), "{err}");
}

#[cfg(unix)]
#[test]
fn run_in_fails_on_an_unreadable_source_file() {
    let dir = passing_tree();
    // A dangling symlink with a `.rs` name is walked, then fails to read.
    std::os::unix::fs::symlink(
        dir.path().join("nowhere.rs"),
        dir.path().join("xtask/src/dangling.rs"),
    )
    .unwrap();
    let err = run_in(dir.path(), StructureMode::List).unwrap_err();
    assert!(err.to_string().contains("dangling.rs"), "{err}");
}

/// The rules have to hold on the real tree, or they are decorative.
#[test]
fn the_workspace_itself_passes_every_rule() {
    let root = workspace_root();
    let paths = walk(&root, SOURCE_DIRS).unwrap();
    assert!(paths.len() > 10, "only found {} files", paths.len());
    assert!(run_in(&root, StructureMode::Check).is_ok());
}
