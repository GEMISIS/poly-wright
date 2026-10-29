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
fn only_strings_that_name_a_file_are_paths() {
    let registry = MimeRegistry::builtin();
    let named = |text| named_path(text, &registry);
    assert_eq!(named("res://art/a.png"), Some(Named::Root("art/a.png")));
    assert_eq!(
        named("res://scripts/x.gd"),
        Some(Named::Root("scripts/x.gd"))
    );
    assert_eq!(named("art/a.png"), Some(Named::Relative("art/a.png")));
    for not in [
        "",
        "res://",
        "res://art/",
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
}

#[test]
fn files_the_code_names_that_aren_t_there_are_found_with_the_file_most_like_them() {
    let dir = project(&[
        (
            "scripts/player.gd",
            "# Frames come from \"art/characters/old.png\" once it lands\n\
             const SHEET := \"res://art/characters/frog-hero.png\"\n\
             const MAIN := \"res://scripts/main.gd\"\n",
        ),
        (
            "scripts/main.gd",
            "var ok = 'levels/one.json'\nvar near = '../levels/one.json'\n",
        ),
        (
            "levels/one.json",
            "{\"music\": \"res://audio/loop.ogg\", \"tiles\": \"res://art/tiles/pond.png\"}",
        ),
        ("art/characters/frog-hero-sprite.png", "png"),
        ("art/characters/frog-hero-sprite-key.png", "png"),
        ("audio/loop-audio.mp3", "mp3"),
        ("README.md", "See \"art/missing.png\"."),
        (".polywright/items/x.yaml", "path: \"art/nothing.png\""),
    ]);
    let found = missing(dir.path());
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
                "res://audio/loop.ogg",
                Some("audio/loop-audio.mp3")
            ),
            ("levels/one.json", 1, "res://art/tiles/pond.png", None),
            ("scripts/player.gd", 1, "art/characters/old.png", None),
            (
                "scripts/player.gd",
                2,
                "res://art/characters/frog-hero.png",
                Some("art/characters/frog-hero-sprite.png")
            ),
        ]
    );
    assert_eq!(
        found[3].words(),
        "scripts/player.gd:2 names res://art/characters/frog-hero.png, which isn't in the \
         project: art/characters/frog-hero-sprite.png is the file like it that is; ask the \
         coder to load that one."
    );
    assert_eq!(
        found[1].words(),
        "levels/one.json:1 names res://art/tiles/pond.png, which isn't in the project, and \
         nothing like it is: have its agent make it, or ask the coder to stop loading it."
    );
}

#[test]
fn a_file_in_a_folder_the_project_never_lands_is_not_missing() {
    // Live run 14: twelve gaps were the `.import` files Godot writes
    // beside each asset, naming their imported copies in its cache,
    // `res://.godot/imported/`, which the project's `.gitignore` leaves out
    // and landing never copies; each came with a "closest file" of another
    // type (data/character/frog-hero.json).
    let import = "[remap]\npath=\"res://.godot/imported/frog-hero-sprite.png-1a2b.ctex\"\n\
                  dest_files=[\"res://.godot/imported/frog-hero-sprite.png-1a2b.ctex\"]\n";
    let music = "path=\"res://.godot/imported/level-1-music.mp3-3c4d.mp3str\"\n";
    let dir = project(&[
        (".gitignore", "/.godot/\nbuild/\n"),
        ("art/characters/frog-hero-sprite.png", "png"),
        ("art/characters/frog-hero-sprite.png.import", import),
        ("levels/level-1-music.mp3.import", music),
        ("data/character/frog-hero.json", "{}"),
        (
            "target/CACHEDIR.TAG",
            "Signature: 8a477f597d28d172789f06886806bc55\n",
        ),
        (
            "scripts/level.gd",
            "const A := \"res://target/debug/sheet.png\"\nconst B := \"build/out.png\"\n\
             const C := \"../build/up.png\"\nconst E := \"./build/x.png\"\nconst D := \"res://art/characters/frog.ctex\"\n",
        ),
    ]);
    let found = missing(dir.path());
    let named: Vec<(&str, Option<&str>)> = found
        .iter()
        .map(|missing| (missing.named.as_str(), missing.closest.as_deref()))
        .collect();
    // Only a file the project would keep is missing, and nothing of
    // another type is like it.
    assert_eq!(named, [("res://art/characters/frog.ctex", None)]);
}

#[test]
fn a_file_too_large_or_not_text_is_not_read() {
    let big = format!("\"art/a.png\"{}", " ".repeat(MAX_READ as usize));
    let dir = project(&[("data/big.js", big.as_str())]);
    std::fs::write(dir.path().join("data/bytes.js"), [0xff, 0xfe, b'"']).unwrap();
    assert!(missing(dir.path()).is_empty());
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
