//! Small projects on disk, of different kinds, for the tests that read a
//! project the way PolyWright's explorer and item store do: a Rust
//! workspace, a film edit, and a game.

use std::path::Path;

/// Write each `(path, contents)` under `root`, making the folders.
pub fn write_files(root: &Path, files: &[(&str, &str)]) {
    for (path, contents) in files {
        let path = root.join(path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("the fixture's folder is made");
        }
        std::fs::write(&path, contents).expect("the fixture's file is written");
    }
}

/// A Rust workspace with two crates in `crates/`, a README, CI and a git
/// folder.
pub fn rust_workspace(root: &Path) {
    write_files(
        root,
        &[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"crates/*\"]\nresolver = \"3\"\n",
            ),
            ("Cargo.lock", "version = 4\n"),
            ("README.md", "# Gears\n\nA small Rust workspace.\n"),
            ("CONTRIBUTING.md", "Run `cargo test --workspace`.\n"),
            (".github/workflows/ci.yml", "name: CI\non: [push]\n"),
            (".git/HEAD", "ref: refs/heads/main\n"),
            (
                "crates/gears-core/Cargo.toml",
                "[package]\nname = \"gears-core\"\n",
            ),
            ("crates/gears-core/src/lib.rs", "pub fn turn() {}\n"),
            ("crates/gears-core/src/wheel.rs", "pub struct Wheel;\n"),
            (
                "crates/gears-core/tests/turns.rs",
                "#[test]\nfn turns() {}\n",
            ),
            (
                "crates/gears-cli/Cargo.toml",
                "[package]\nname = \"gears-cli\"\n",
            ),
            ("crates/gears-cli/src/main.rs", "fn main() {}\n"),
        ],
    );
}

/// A film edit: a Final Cut Pro project, footage, sound and notes, with no
/// version control.
pub fn film_folder(root: &Path) {
    write_files(
        root,
        &[
            (
                "Short Film.fcpxml",
                "<?xml version=\"1.0\"?>\n<fcpxml version=\"1.11\"/>\n",
            ),
            ("footage/A001_C001.mov", "not really a movie"),
            ("footage/A001_C002.mov", "not really a movie"),
            ("footage/A002_C001.mp4", "not really a movie"),
            ("footage/B001_C001.mov", "not really a movie"),
            ("sound/room-tone.wav", "RIFF"),
            ("exports/rough-cut-v1.mp4", "not really a movie"),
            (
                "notes/shot-list.md",
                "# Shot list\n\n1. Wide of the harbour.\n",
            ),
        ],
    );
}

/// A small Godot game: its project file, scenes, scripts and sprites.
pub fn game_folder(root: &Path) {
    write_files(
        root,
        &[
            (
                "project.godot",
                "config_version=5\n[application]\nconfig/name=\"Hop\"\n",
            ),
            ("scenes/main.tscn", "[gd_scene format=3]\n"),
            ("scenes/level_1.tscn", "[gd_scene format=3]\n"),
            ("scripts/player.gd", "extends CharacterBody2D\n"),
            ("scripts/enemy.gd", "extends CharacterBody2D\n"),
            ("art/hero.png", "\u{89}PNG"),
            ("art/tiles.png", "\u{89}PNG"),
            ("README.md", "# Hop\n\nA platformer.\n"),
        ],
    );
}
