use polywright_testkit::TempProject;

use super::*;

/// One pixel of PNG.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0,
    0x1f, 0x00, 0x05, 0x00, 0x01, 0xff, 0x89, 0x99, 0x3d, 0x1d, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

/// A Godot project: a script, a scene, a picture, a file git ignores, a
/// hidden one and one in Godot's own folder.
fn project() -> TempProject {
    let temp = TempProject::new();
    let files: [(&str, &[u8]); 7] = [
        ("scripts/player.gd", b"extends CharacterBody2D\n"),
        ("scenes/player.tscn", b"[gd_scene format=3]\n"),
        ("art/hero.png", PNG),
        (".gitignore", b"exports/\n"),
        ("exports/game.pck", b"built"),
        (".env", b"SECRET=1"),
        (".godot/imported/hero.ctex", b"cache"),
    ];
    for (path, bytes) in files {
        let file = temp.path().join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, bytes).unwrap();
    }
    temp
}

fn keys(records: &[ItemRecord]) -> Vec<String> {
    records.iter().map(|r| r.key().to_string()).collect()
}

#[test]
fn the_files_git_keeps_are_listed_as_file_items_typed_by_what_they_hold() {
    let temp = project();
    // A name that can't be a project path is left out.
    std::fs::write(temp.path().join("c:d.txt"), b"odd").unwrap();
    let files = Files::default();
    let registry = MimeRegistry::builtin();
    let listed = files.list(temp.path(), &registry);
    assert_eq!(
        keys(&listed),
        [
            "file/art/hero.png",
            "file/scenes/player.tscn",
            "file/scripts/player.gd"
        ]
    );
    let mime = |record: &ItemRecord| record.parts[0].blob.mime_type.to_string();
    assert_eq!(mime(&listed[0]), "image/png");
    assert!(
        mime(&listed[2]).starts_with("text/"),
        "{}",
        mime(&listed[2])
    );
    assert_eq!(listed[2].fields["name"], "player.gd");
    assert_eq!(listed[2].fields["path"], "scripts/player.gd");
    assert_eq!(listed[2].parts[0].path.as_str(), "scripts/player.gd");
    // A listing carries no text: a view loads the one file it shows.
    assert!(!listed[2].fields.contains_key("text"));
    // A change is seen: described again by its new stamp.
    let before = listed[2].parts[0].blob.sha256.clone();
    std::fs::write(
        temp.path().join("scripts/player.gd"),
        b"extends Node2D\n# more\n",
    )
    .unwrap();
    let again = files.list(temp.path(), &registry);
    assert_ne!(again[2].parts[0].blob.sha256, before);
    // A file gone is gone from the listing and its description dropped.
    std::fs::remove_file(temp.path().join("art/hero.png")).unwrap();
    assert_eq!(files.list(temp.path(), &registry).len(), 2);
}

#[test]
fn one_file_loads_with_its_text_and_only_if_git_keeps_it() {
    let temp = project();
    let files = Files::default();
    let registry = MimeRegistry::builtin();
    let script = files
        .load(temp.path(), &registry, "scripts/player.gd")
        .unwrap();
    assert_eq!(script.fields["text"], "extends CharacterBody2D\n");
    assert!(!script.fields.contains_key("truncated"));
    // A picture has no text.
    let picture = files.load(temp.path(), &registry, "art/hero.png").unwrap();
    assert!(!picture.fields.contains_key("text"));
    // Ignored, hidden, a tool's, not there, a folder, or not a path.
    for path in [
        "exports/game.pck",
        ".env",
        ".godot/imported/hero.ctex",
        "scripts/gone.gd",
        "scripts",
        "../outside",
        "",
    ] {
        assert!(files.load(temp.path(), &registry, path).is_none(), "{path}");
        assert!(!kept(temp.path(), path), "{path}");
    }
    assert!(kept(temp.path(), "scripts/player.gd"));
}

#[test]
fn a_long_text_is_cut_and_a_huge_file_has_no_part() {
    let temp = project();
    let files = Files::default();
    let registry = MimeRegistry::builtin();
    // Past what a field carries, cut at a character, and said so.
    let long = format!("{}é tail", "a".repeat(MAX_TEXT_BYTES - 1));
    std::fs::write(temp.path().join("long.txt"), &long).unwrap();
    let loaded = files.load(temp.path(), &registry, "long.txt").unwrap();
    let text = loaded.fields["text"].as_str().unwrap();
    assert_eq!(text.len(), MAX_TEXT_BYTES - 1);
    assert_eq!(loaded.fields["truncated"], true);
    // Past what the editor opens: its start, cut too.
    let larger = "line of text\n".repeat((project_file::MAX_EDIT_BYTES as usize) / 13 + 10);
    std::fs::write(temp.path().join("large.txt"), &larger).unwrap();
    let loaded = files.load(temp.path(), &registry, "large.txt").unwrap();
    assert_eq!(loaded.fields["truncated"], true);
    assert!(loaded.fields["text"].as_str().unwrap().len() <= MAX_TEXT_BYTES);
    // Past what is described: listed by its size, with no part.
    let huge = vec![0u8; (MAX_PART_BYTES + 1) as usize];
    std::fs::write(temp.path().join("huge.bin"), huge).unwrap();
    let loaded = files.load(temp.path(), &registry, "huge.bin").unwrap();
    assert!(loaded.parts.is_empty());
    assert_eq!(loaded.fields["size"], MAX_PART_BYTES + 1);
    assert!(!loaded.fields.contains_key("text"));
}
