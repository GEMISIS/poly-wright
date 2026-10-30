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

/// The reviewer's bypass: a one-line test item used to open a "block" that
/// ran to the next column-zero `}`, so the code after it went uncounted.
#[test]
fn a_one_line_test_item_on_the_attribute_line_ends_there() {
    let src = "#[cfg(test)] impl Marker for Fake {}\nfn a() {\n    x();\n}\n";
    assert_eq!(production_lines(src), 3);
}

#[test]
fn a_one_line_test_item_under_its_attribute_ends_there() {
    let src = "#[cfg(test)]\nimpl Marker for Fake {}\nfn a() {\n    x();\n}\n";
    assert_eq!(production_lines(src), 3);
    let fn_body = "#[cfg(test)]\nfn helper() -> u8 { 1 }\nfn a() {\n    x();\n}\n";
    assert_eq!(production_lines(fn_body), 3);
}

/// The 2,005-line file that used to count as 0 now counts, and fails the cap.
#[test]
fn a_long_file_behind_a_one_line_test_item_is_over_the_cap() {
    for header in [
        "#[cfg(test)] impl Marker for Fake {}\n",
        "#[cfg(test)]\nimpl Marker for Fake {}\n",
    ] {
        let mut src = header.to_owned();
        src.push_str("fn big() {\n");
        src.push_str(&"    let _ = 1;\n".repeat(2_005 - 2 - header.lines().count()));
        src.push_str("}\n");
        assert_eq!(src.lines().count(), 2_005, "{header:?}");
        let lines = production_lines(&src);
        assert_eq!(lines, 2_005 - header.lines().count(), "{header:?}");
        assert!(measured("big.rs", lines).is_over());
    }
}

#[test]
fn a_test_module_opened_on_the_attribute_line_runs_to_its_close() {
    let src = "one\n#[cfg(test)] mod tests {\n    fn a() {}\n}\ntwo\n";
    assert_eq!(production_lines(src), 2);
}

/// The line [`ItemScan`] alone ends an item on, without the column-zero
/// backstop.
fn scan_end(src: &str) -> Option<usize> {
    let mut scan = ItemScan::default();
    src.lines().position(|line| scan.ends_item(line))
}

#[test]
fn the_scan_alone_finds_where_each_item_form_ends() {
    assert_eq!(scan_end("#[cfg(test)] impl Marker for Fake {}\n"), Some(0));
    assert_eq!(
        scan_end("#[cfg(test)]\n#[rustfmt::skip]\nmod tests;\n"),
        Some(2)
    );
    assert_eq!(scan_end("#[cfg(test)]\nstruct T(\n    u8,\n);\n"), Some(3));
    assert_eq!(
        scan_end("#[cfg(test)]\nmod tests {\n    fn a() {}\n}\n"),
        Some(3)
    );
    // A string holding a column-zero `}` is read through to the real close.
    assert_eq!(
        scan_end("#[cfg(test)]\nmod tests {\n    const S: &str = \"\n}\n\";\n}\n"),
        Some(5)
    );
    assert_eq!(scan_end("#[cfg(test)]\n"), None);
}

#[test]
fn delimiters_inside_literals_and_comments_do_not_end_a_test_item() {
    let src = concat!(
        "#[cfg(test)]\n",
        "mod tests {\n",
        "    const S: &str = \"} { ; \\\" }\";\n",
        "    const C: char = '}';\n",
        "    const Q: char = '\\'';\n",
        "    const B: u8 = b'{';\n",
        "    const U: char = '\\u{7d}';\n",
        "    const R: &str = r#\"\"} ;\"#;\n",
        "    const BR: &[u8] = br\"}\";\n",
        "    // } ;\n",
        "    /* } /* nested } */ ; */\n",
        "    fn life<'a>(x: &'a str) -> &'a str { x }\n",
        "    fn label() { 'outer: loop { break 'outer; } }\n",
        "    const ML: &str = \"\n",
        "    } ; still in the string\n",
        "\";\n",
        "    /* a block comment\n",
        "    } ; across lines */\n",
        "    const RAW: &str = r##\"\n",
        "    \"# } ; still raw\n",
        "\"##;\n",
        "}\n",
        "fn after() {}\n",
    );
    assert_eq!(production_lines(src), 1);
    // The scan itself, not the column-zero backstop, ends the module.
    assert_eq!(scan_end(src), Some(src.lines().count() - 2));
}

#[test]
fn a_semicolon_inside_brackets_does_not_end_a_test_item() {
    let src = "#[cfg(test)]\nstatic X: [u8; 2] = [0; 2];\nfn after() {}\n";
    assert_eq!(production_lines(src), 1);
    let use_list = "#[cfg(test)]\nuse a::{\n    b,\n    c,\n};\nfn after() {}\n";
    assert_eq!(production_lines(use_list), 1);
    let literal = "#[cfg(test)]\nconst C: S = S {\n    a: 1,\n};\nfn after() {}\n";
    assert_eq!(production_lines(literal), 1);
    let signature = "#[cfg(test)]\nfn helper(\n    a: u8,\n) -> u8 {\n    a\n}\nfn after() {}\n";
    assert_eq!(production_lines(signature), 1);
}

#[test]
fn doc_comments_between_stacked_attributes_belong_to_the_test_item() {
    let src =
        "#[cfg(test)]\n/// Docs.\n#[derive(Debug)]\nstruct Fake {\n    a: u8,\n}\nfn after() {}\n";
    assert_eq!(production_lines(src), 1);
}

/// A column-zero `}` inside a multi-line string still ends the item: the
/// backstop for a literal the scan misreads, which can only over-count.
#[test]
fn a_column_zero_closer_ends_a_test_item_early_rather_than_late() {
    let src = "#[cfg(test)]\nmod tests {\n    const S: &str = \"\n}\n\";\n}\nfn after() {}\n";
    assert_eq!(production_lines(src), 3);
}

#[test]
fn the_scan_tells_raw_strings_from_identifiers() {
    // `r#type` is a raw identifier and `for` merely ends in `r`.
    let src = "#[cfg(test)]\nfn f() { let r#type = 1; for _ in 0..r#type {} }\nfn after() {}\n";
    assert_eq!(production_lines(src), 1);
    assert_eq!(raw_string_hashes(&['#', '#', '"'], 0), Some(2));
    assert_eq!(raw_string_hashes(&['#', 't'], 0), None);
    assert_eq!(raw_string_hashes(&[], 3), None);
}

#[test]
fn char_literal_len_covers_every_form() {
    let chars = |s: &str| s.chars().collect::<Vec<char>>();
    assert_eq!(char_literal_len(&chars("x' rest"), 0), 2);
    assert_eq!(char_literal_len(&chars("\\'' rest"), 0), 3);
    assert_eq!(char_literal_len(&chars("\\u{7d}' rest"), 0), 7);
    assert_eq!(char_literal_len(&chars("a, 'b"), 0), 0);
    // An escape with no closing quote (not valid Rust) consumes nothing.
    assert_eq!(char_literal_len(&chars("\\"), 0), 0);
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

const ROOT_LINTS: &str = "[workspace.lints.rust]\nunsafe_code = \"forbid\"\nmissing_docs = \"warn\"\n\
                          [workspace.lints.clippy]\nstring_slice = \"deny\"\n";

#[test]
fn the_unsafe_exception_restates_every_lint_but_unsafe_code() {
    let restated = "[lints.rust]\nmissing_docs = \"warn\"\n[lints.clippy]\nstring_slice = \"deny\"\n\
                    undocumented_unsafe_blocks = \"deny\"\n";
    for exception in UNSAFE_EXCEPTIONS {
        let fine = named(exception, restated);
        assert!(lint_gaps(std::slice::from_ref(&fine)).unwrap().is_empty());
        assert!(
            unsafe_exception_gaps(ROOT_LINTS, &[fine])
                .unwrap()
                .is_empty()
        );
        let forbids = named(exception, "[lints.rust]\nunsafe_code = \"forbid\"\n");
        let gaps = unsafe_exception_gaps(ROOT_LINTS, &[forbids]).unwrap();
        assert!(gaps.iter().any(|g| g.contains("unsafe_code")), "{gaps:?}");
    }
    let forbids = named(
        UNSAFE_EXCEPTIONS[0],
        "[lints.rust]\nunsafe_code = \"forbid\"\nmissing_docs = \"warn\"\n[lints.clippy]\nstring_slice = \"deny\"\n",
    );
    let gaps = unsafe_exception_gaps(ROOT_LINTS, &[forbids]).unwrap();
    assert!(
        matches!(&gaps[..], [one] if one.contains("unsafe_code")),
        "{gaps:?}"
    );
    let loose = named(
        UNSAFE_EXCEPTIONS[0],
        "[lints.rust]\nmissing_docs = \"allow\"\n",
    );
    let gaps = unsafe_exception_gaps(ROOT_LINTS, &[loose]).unwrap();
    assert_eq!(gaps.len(), 2, "{gaps:?}");
    assert!(
        gaps.iter().any(|g| g.contains("rust.missing_docs")),
        "{gaps:?}"
    );
    assert!(
        gaps.iter().any(|g| g.contains("clippy.string_slice")),
        "{gaps:?}"
    );
    // Nothing to restate, and any other member is left to lint_gaps.
    assert!(
        unsafe_exception_gaps("", &[named(UNSAFE_EXCEPTIONS[0], "")])
            .unwrap()
            .is_empty()
    );
    assert!(
        unsafe_exception_gaps(ROOT_LINTS, &[member_with("crates/a", "")])
            .unwrap()
            .is_empty()
    );
    let broken = Member {
        path: "crates/pipeui-sys".to_owned(),
        name: UNSAFE_EXCEPTIONS[0].to_owned(),
        manifest: "[lints\n".to_owned(),
    };
    assert!(unsafe_exception_gaps(ROOT_LINTS, &[broken]).is_err());
}

// ── Default binaries ─────────────────────────────────────────────────────────

/// Two binaries, the way `crates/polywright` declares them.
const TWO_BINS: &str = "[[bin]]\nname = \"tool\"\npath = \"src/main.rs\"\n\n\
    [[bin]]\nname = \"tool-app\"\npath = \"src/bin/app.rs\"\n";

#[test]
fn several_binaries_need_a_default_run() {
    let one = "[[bin]]\nname = \"tool\"\npath = \"src/main.rs\"\n";
    // `member_with` opens [package]; this key lands in it, before the bins.
    let named = format!("default-run = \"tool\"\n\n{TWO_BINS}");
    let gaps = default_run_gaps(&[
        member_with("crates/none", ""),
        member_with("crates/one", one),
        member_with("crates/two", TWO_BINS),
        member_with("crates/named", &named),
    ])
    .unwrap();
    assert_eq!(gaps.len(), 1, "{gaps:?}");
    assert!(
        gaps[0].starts_with("crates/two/Cargo.toml declares 2 binaries"),
        "{gaps:?}"
    );
    assert!(gaps[0].contains("default-run"), "{gaps:?}");
}

#[test]
fn a_malformed_manifest_is_an_error_for_default_run_too() {
    let broken = Member {
        path: "crates/x".to_owned(),
        name: "x".to_owned(),
        manifest: "[[bin\n".to_owned(),
    };
    assert!(default_run_gaps(&[broken]).is_err());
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

// ── The generic crates' independence ─────────────────────────────────────────

/// A member named `name` with this manifest body.
fn named(name: &str, body: &str) -> Member {
    member(
        &format!("crates/{name}"),
        format!("[package]\nname = \"{name}\"\n{body}"),
    )
    .unwrap()
}

#[test]
fn generic_crates_may_depend_on_anything_but_polywright() {
    let members = [
        named(
            "panel-spec",
            "[dependencies]\nserde = \"1\"\n[dev-dependencies]\nserde_json = \"1\"\n",
        ),
        named(
            "panel-egui",
            "[dependencies]\npanel-spec = { workspace = true }\negui = \"0.37\"\n",
        ),
        named("media-frames", "[dependencies]\nobjc2 = \"0.6\"\n"),
        // PolyWright may depend on them, and on anything else.
        named(
            "polywright-ui",
            "[dependencies]\npanel-egui = { workspace = true }\negui = \"0.37\"\n",
        ),
    ];
    assert!(generic_violations(&members).unwrap().is_empty());
}

#[test]
fn a_polywright_dependency_in_any_generic_table_is_reported() {
    let web = named(
        "panel-web",
        "[dependencies]\npolywright-core = { workspace = true }\n\
         [dev-dependencies]\npolywright-testkit = { workspace = true }\n\
         [build-dependencies]\nhelper = { package = \"polywright-xtask\", version = \"1\" }\n\
         [target.'cfg(unix)'.dev-dependencies]\npolywright-diagram = \"0.1\"\n",
    );
    let found = generic_violations(&[web]).unwrap();
    assert_eq!(found.len(), 4, "{found:?}");
    assert!(
        found[0].starts_with("crates/panel-web/Cargo.toml has `polywright-core` in [dependencies]"),
        "{found:?}"
    );
    assert!(
        found[1].contains("`polywright-testkit` in [dev-dependencies]"),
        "{found:?}"
    );
    assert!(
        found[2].contains("`polywright-xtask` in [build-dependencies]"),
        "{found:?}"
    );
    assert!(
        found[3].contains("`polywright-diagram` in [target.'cfg(unix)'.dev-dependencies]"),
        "{found:?}"
    );
    assert!(found[0].contains("stay reusable"), "{found:?}");
}

#[test]
fn the_panel_spec_stays_ui_agnostic_and_sans_io() {
    let spec = named(
        "panel-spec",
        "[dependencies]\negui = \"0.37\"\nrt = { package = \"tokio\", version = \"1\" }\n\
         [target.'cfg(target_os = \"macos\")'.dependencies]\nwry = \"0.57\"\n\
         [dev-dependencies]\neframe = \"0.37\"\n",
    );
    let found = generic_violations(&[spec]).unwrap();
    assert_eq!(found.len(), 4, "{found:?}");
    for banned in SPEC_DENYLIST {
        assert!(
            found.iter().any(|m| m.contains(&format!("`{banned}`"))),
            "{banned}: {found:?}"
        );
    }
    assert!(found[0].contains("UI-agnostic and sans-IO"), "{found:?}");
    // The renderer crates may use them.
    let egui = named("panel-egui", "[dependencies]\negui = \"0.37\"\n");
    assert!(generic_violations(&[egui]).unwrap().is_empty());
}

#[test]
fn a_crate_named_like_a_generic_one_must_be_listed() {
    let found = generic_violations(&[named("panel-extra", ""), named("pipeui-core", "")]).unwrap();
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].starts_with("crates/panel-extra/Cargo.toml is named like"));
    assert!(found[1].contains("GENERIC_CRATES"), "{found:?}");
    // Its dependencies aren't held to the rules until it is listed.
    let unlisted = named("pipeui-old", "[dependencies]\npolywright-core = \"0.1\"\n");
    assert_eq!(generic_violations(&[unlisted]).unwrap().len(), 1);
}

#[test]
fn a_malformed_generic_manifest_is_an_error() {
    let broken = Member {
        path: "crates/panel-spec".to_owned(),
        name: "panel-spec".to_owned(),
        manifest: "[dependencies\n".to_owned(),
    };
    assert!(generic_violations(&[broken]).is_err());
}

// ── Reporting ────────────────────────────────────────────────────────────────

#[test]
fn problems_lists_every_rule_in_order() {
    let found = problems(
        &[
            measured("crates/x/src/long.rs", MAX_PRODUCTION_LINES + 1),
            measured("crates/x/src/short.rs", 10),
        ],
        "",
        &[
            member_with("crates/x", ""),
            named(
                "panel-spec",
                "[dependencies]\npolywright-core = \"0.1\"\n[lints]\nworkspace = true\n",
            ),
        ],
        "[dependencies]\nrodio = \"0.23\"\n",
    )
    .unwrap();
    assert_eq!(found.len(), 4, "{found:?}");
    assert!(
        found[0].starts_with("crates/x/src/long.rs holds 1201"),
        "{found:?}"
    );
    assert!(found[1].contains("[lints] workspace = true"), "{found:?}");
    assert!(found[2].contains("`rodio`"), "{found:?}");
    assert!(found[3].contains("`polywright-core`"), "{found:?}");
}

#[test]
fn problems_propagates_a_malformed_manifest() {
    let broken = Member {
        path: "crates/x".to_owned(),
        name: "x".to_owned(),
        manifest: "[lints\n".to_owned(),
    };
    assert!(problems(&[], "", &[broken], "").is_err());
    assert!(problems(&[], "", &[], "[dependencies\n").is_err());
    assert!(problems(&[], "[workspace\n", &[], "").is_err());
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

#[test]
fn ci_is_never_warned_about_the_hook() {
    let mock = crate::runner::mock::MockRunner::new();
    assert_eq!(hook_warning(&mock, Path::new("."), true), None);
    assert!(mock.calls.borrow().is_empty(), "git is not even asked");
}

#[test]
fn a_missing_or_unknowable_hook_is_a_warning_outside_ci() {
    let dir = tree(&[(crate::hooks::HOOK_SOURCE, "#!/bin/sh\n")]);
    let mock = crate::runner::mock::MockRunner::new()
        .with_captures(vec![Ok("hooks\n".to_owned()), Ok("hooks\n".to_owned())]);
    let missing = hook_warning(&mock, dir.path(), false).unwrap();
    assert!(
        missing.starts_with("[structure] warning: the pre-commit hook at "),
        "{missing}"
    );
    crate::hooks::install(&mock, dir.path()).unwrap();
    let unknowable = hook_warning(&mock, dir.path(), false).unwrap();
    assert!(unknowable.contains("could not check"), "{unknowable}");
}

/// The rules have to hold on the real tree, or they are decorative.
#[test]
fn the_workspace_itself_passes_every_rule() {
    let root = workspace_root();
    let paths = walk(&root, SOURCE_DIRS).unwrap();
    assert!(paths.len() > 10, "only found {} files", paths.len());
    assert!(run_in(&root, StructureMode::Check).is_ok());
}
