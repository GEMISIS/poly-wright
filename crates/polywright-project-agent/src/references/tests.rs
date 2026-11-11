use super::*;

/// The root prefix the tests' projects write: no engine's, any scheme.
const PREFIX: &str = "asset://";

/// The roots of a project whose code writes [`PREFIX`].
fn roots() -> Roots {
    Roots::of(PREFIX)
}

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
fn only_strings_that_name_a_file_are_paths() {
    let registry = MimeRegistry::builtin();
    let named = |text| named_path(text, &registry, &roots());
    assert_eq!(named("asset://art/a.png"), Some(Named::Root("art/a.png")));
    assert_eq!(
        named("asset://scripts/x.src"),
        Some(Named::Root("scripts/x.src"))
    );
    assert_eq!(named("art/a.png"), Some(Named::Relative("art/a.png")));
    for not in [
        "",
        "asset://",
        "asset://art/",
        "asset://art/.hidden",
        "asset://settings",
        "a.png",
        "physics/2d/default_gravity",
        "image/png",
        "https://x.org/a.png",
        "/abs/a.png",
        "~/a.png",
        "Flies: %d/%d",
        "art/{id}.png",
        "user://save.json",
        // An export's archive is made by running it (live run 6).
        "exports/macos/Hop.zip",
    ] {
        assert_eq!(named(not), None, "{not}");
    }
    // With no prefix, only relative paths are the project's files.
    let none = Roots::default();
    assert_eq!(named_path("asset://art/a.png", &registry, &none), None);
    assert_eq!(
        named_path("art/a.png", &registry, &none),
        Some(Named::Relative("art/a.png"))
    );
    // A web root's prefix: a file, never a route.
    let web = Roots::of("/");
    assert_eq!(
        named_path("/img/a.png", &registry, &web),
        Some(Named::Root("img/a.png"))
    );
    assert_eq!(named_path("/api/users", &registry, &web), None);
}

#[test]
fn files_the_code_names_that_aren_t_there_are_found_with_the_file_most_like_them() {
    let dir = project(&[
        (
            "scripts/player.src",
            "# Frames come from \"art/characters/old.png\" once it lands\n\
             const SHEET = \"asset://art/characters/frog-hero.png\"\n\
             const MAIN = \"asset://scripts/main.src\"\n",
        ),
        (
            "scripts/main.src",
            "var ok = 'levels/one.json'\nvar near = '../levels/one.json'\n",
        ),
        (
            "levels/one.json",
            "{\"music\": \"asset://audio/loop.ogg\", \"tiles\": \"asset://art/tiles/pond.png\"}",
        ),
        ("art/characters/frog-hero-sprite.png", "png"),
        ("art/characters/frog-hero-sprite-key.png", "png"),
        ("audio/loop-audio.mp3", "mp3"),
        ("README.md", "See \"art/missing.png\"."),
        (".polywright/items/x.yaml", "path: \"art/nothing.png\""),
    ]);
    let found = missing(dir.path(), &roots());
    let said: Vec<(&str, usize, &str, Option<&str>)> = found
        .iter()
        .map(|missing| {
            (
                missing.file.as_str(),
                missing.line,
                missing.named.as_str(),
                missing.closest.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        said,
        [
            (
                "levels/one.json",
                1,
                "asset://audio/loop.ogg",
                Some("audio/loop-audio.mp3")
            ),
            ("levels/one.json", 1, "asset://art/tiles/pond.png", None),
            ("scripts/player.src", 1, "art/characters/old.png", None),
            (
                "scripts/player.src",
                2,
                "asset://art/characters/frog-hero.png",
                Some("art/characters/frog-hero-sprite.png")
            ),
        ]
    );
    assert_eq!(
        found[3].words(),
        "scripts/player.src:2 names asset://art/characters/frog-hero.png, which isn't in the \
         project: art/characters/frog-hero-sprite.png is the file like it that is; ask the \
         coder to load that one."
    );
    assert_eq!(
        found[1].words(),
        "levels/one.json:1 names asset://art/tiles/pond.png, which isn't in the project, and \
         nothing like it is: have its agent make it, or ask the coder to stop loading it."
    );
}

#[test]
fn a_file_in_a_folder_the_project_never_lands_is_not_missing() {
    // Live run 14: twelve gaps were the sidecar files an engine writes
    // beside each asset, naming their imported copies in its cache folder,
    // which the project's `.gitignore` leaves out and landing never copies;
    // each came with a "closest file" of another type
    // (data/character/frog-hero.json).
    let sidecar = "[remap]\npath=\"asset://.cache/imported/frog-hero-sprite.png-1a2b.bin\"\n\
                   dest_files=[\"asset://.cache/imported/frog-hero-sprite.png-1a2b.bin\"]\n";
    let music = "path=\"asset://.cache/imported/level-1-music.mp3-3c4d.bin\"\n";
    let dir = project(&[
        (".gitignore", "/.cache/\nbuild/\n"),
        ("art/characters/frog-hero-sprite.png", "png"),
        ("art/characters/frog-hero-sprite.png.meta", sidecar),
        ("levels/level-1-music.mp3.meta", music),
        ("data/character/frog-hero.json", "{}"),
        (
            "target/CACHEDIR.TAG",
            "Signature: 8a477f597d28d172789f06886806bc55\n",
        ),
        (
            "scripts/level.src",
            "const A = \"asset://target/debug/sheet.png\"\nconst B = \"build/out.png\"\n\
             const C = \"../build/up.png\"\nconst E = \"./build/x.png\"\nconst D = \"asset://art/characters/frog.zzimg\"\n",
        ),
    ]);
    let found = missing(dir.path(), &roots());
    let named: Vec<(&str, Option<&str>)> = found
        .iter()
        .map(|missing| (missing.named.as_str(), missing.closest.as_deref()))
        .collect();
    // Only a file the project would keep is missing, and nothing of
    // another type is like it.
    assert_eq!(named, [("asset://art/characters/frog.zzimg", None)]);
}

#[test]
fn a_file_too_large_or_not_text_is_not_read() {
    let big = format!("\"art/a.png\"{}", " ".repeat(MAX_READ as usize));
    let dir = project(&[("data/big.js", big.as_str())]);
    std::fs::write(dir.path().join("data/bytes.js"), [0xff, 0xfe, b'"']).unwrap();
    assert!(missing(dir.path(), &roots()).is_empty());
}

#[test]
fn the_closest_file_prefers_its_folder_then_its_type_then_the_shortest() {
    let registry = MimeRegistry::builtin();
    let files: Vec<String> = [
        "b/hero-x.png",
        "a/hero-long.png",
        "a/hero.ogg",
        "a/hero-x.png",
        "a/hero.json",
        "a/heroine.jpg",
        "a/x.ctex",
    ]
    .into_iter()
    .map(str::to_string)
    .collect();
    let closest = |wanted| closest(wanted, &files, &registry);
    assert_eq!(closest("a/hero.png").as_deref(), Some("a/hero-x.png"));
    assert_eq!(closest("c/hero.ogg").as_deref(), Some("a/hero.ogg"));
    // Only a file of its type is like it: a picture, never data.
    assert_eq!(closest("c/hero.mp3").as_deref(), Some("a/hero.ogg"));
    assert_eq!(closest("c/hero.yaml"), None);
    assert_eq!(closest("c/hero-x.ctex"), None);
    assert_eq!(closest("c/y.ctex"), None);
    // And only a name its own words begin, or that begins with its
    // words: a hero is no heroine.
    assert_eq!(
        closest("b/heroine-walk.jpg").as_deref(),
        Some("a/heroine.jpg")
    );
    assert_eq!(closest("b/her.png"), None);
    assert_eq!(closest("a/other.png"), None);
    assert_eq!(closest("a/--.png"), None);
    assert_eq!(closest("a/hero"), None);
    assert_eq!(closest(""), None);
}

#[test]
fn a_vendored_package_is_neither_read_nor_offered() {
    let dir = project(&[
        ("addons/gut/plugin.cfg", "[plugin]"),
        (
            "addons/gut/test.gd",
            "load(\"asset://some_dir/file_does_not.exist.png\")\n",
        ),
        ("addons/gut/x.png", ""),
        ("node_modules/left-pad/package.json", "{}"),
        ("node_modules/left-pad/a.js", "load(\"asset://art/lp.png\")"),
        ("vendor/dep/.cargo-checksum.json", "{}"),
        ("vendor/dep/a.rs", "load(\"asset://art/dep.png\")"),
        ("scripts/foo.gd", "load(\"asset://art/x.png\")\n"),
        // A folder of `addons` with no plugin file is the project's own.
        ("addons/mine/m.gd", "load(\"asset://art/m.png\")\n"),
    ]);
    let found = missing(dir.path(), &roots());
    let from: Vec<&str> = found.iter().map(|gap| gap.file.as_str()).collect();
    assert_eq!(from, ["addons/mine/m.gd", "scripts/foo.gd"]);
    assert!(found.iter().all(|gap| gap.closest.is_none()));
    let files = code_files(dir.path());
    assert!(files.iter().all(|file| !file.starts_with("addons/gut/")));
}

#[test]
fn a_vendored_file_is_never_the_file_like_a_missing_one() {
    let dir = project(&[
        ("addons/gut/plugin.cfg", "[plugin]"),
        ("addons/gut/hero.png", ""),
        ("scripts/foo.gd", "load(\"asset://art/hero.png\")\n"),
    ]);
    let found = missing(dir.path(), &roots());
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].closest, None);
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
