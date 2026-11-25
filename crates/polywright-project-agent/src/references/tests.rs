//! The project's code files, read for what they name.

use super::*;

/// A project of `files` (path and text) in a fresh folder.
fn project(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (path, text) in files {
        let path = dir.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    dir
}

#[test]
fn quoted_strings_are_read_in_either_quote() {
    assert_eq!(
        quoted(r#"load("a/b.png") + 'c/d.ogg' and "unclosed"#),
        ["a/b.png", "c/d.ogg"]
    );
    assert!(quoted("no strings").is_empty());
}

#[test]
fn a_file_too_large_or_not_text_is_not_read() {
    let big = format!("\"art/a.png\"{}", " ".repeat(MAX_READ as usize));
    let dir = project(&[("data/big.js", big.as_str()), ("data/small.js", "x")]);
    std::fs::write(dir.path().join("data/bytes.js"), [0xff, 0xfe, b'"']).unwrap();
    assert_eq!(small_text(&dir.path().join("data/big.js")), None);
    assert_eq!(small_text(&dir.path().join("data/bytes.js")), None);
    assert_eq!(
        small_text(&dir.path().join("data/small.js")).as_deref(),
        Some("x")
    );
    assert!(document("notes/readme.md"));
    assert!(!document("scripts/foo.gd"));
}

#[test]
fn a_vendored_package_is_not_read() {
    let dir = project(&[
        ("addons/gut/plugin.cfg", "[plugin]"),
        ("addons/gut/test.gd", "x"),
        ("node_modules/left-pad/package.json", "{}"),
        ("node_modules/left-pad/a.js", "x"),
        ("vendor/dep/.cargo-checksum.json", "{}"),
        ("vendor/dep/a.rs", "x"),
        ("scripts/foo.gd", "x"),
        // A folder of `addons` with no plugin file is the project's own.
        ("addons/mine/m.gd", "x"),
    ]);
    assert_eq!(
        code_files(dir.path()),
        ["addons/mine/m.gd", "scripts/foo.gd"]
    );
}

#[test]
fn scoped_and_nested_packages_are_vendored_at_any_depth() {
    let dir = project(&[
        ("node_modules/@scope/pkg/package.json", "{}"),
        (
            "node_modules/@scope/pkg/lib/a.js",
            "load(\"asset://art/s.png\")",
        ),
        ("vendor/acme/lib/composer.json", "{}"),
        ("vendor/acme/lib/src/a.php", "load(\"asset://art/c.png\")"),
        ("vendor/acme/other.txt", "x"),
        ("scripts/foo.gd", "load(\"asset://art/x.png\")\n"),
    ]);
    assert_eq!(
        code_files(dir.path()),
        ["scripts/foo.gd", "vendor/acme/other.txt"]
    );
}

#[test]
fn a_plugin_godot_enables_is_vendored_even_when_its_file_is_lost() {
    let dir = project(&[
        (
            "project.godot",
            "[application]\nenabled=PackedStringArray(\"res://x/y.cfg\")\n\n\
             [editor_plugins]\n\n\
             enabled=PackedStringArray(\"res://addons/gut/plugin.cfg\", \"bare.cfg\")\n",
        ),
        ("addons/gut/test.gd", "load(\"asset://art/g.png\")"),
        ("x/a.gd", "load(\"asset://art/a.png\")"),
    ]);
    let files = code_files(dir.path());
    assert!(files.contains(&"x/a.gd".to_owned()));
    assert!(!files.iter().any(|file| file.starts_with("addons/")));
}
