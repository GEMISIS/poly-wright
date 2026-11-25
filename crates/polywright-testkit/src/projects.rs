//! Small projects on disk, of different kinds, for the tests that read a
//! project the way PolyWright's explorer and item store do: a Rust
//! workspace, a film edit, and a game; and a real project a live run
//! landed ([`hop_run15`]).

use std::path::{Path, PathBuf};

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

/// Run 15's landed Hop project (2026-10), as PolyWright's setup left it:
/// its kinds, items, panels, agents and local creation state, with the
/// game files the agents wrote (the engine's project, scene and script
/// files are test data only; nothing reads them as that engine's).
/// Conversations, tasks, logs and previews are left out, and no key,
/// token or home path is in it (a test of this module checks). It holds
/// to what the code now requires of a project: the hero sprite the run
/// landed with four hop frames was re-landed with the six its kind asks,
/// through the animation writer, and its record of setting up and its
/// panels follow the current schemas and catalog. Read-only: a test that
/// writes copies it first.
pub fn hop_run15() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/hop-run15")
}

/// The projects whose saved agents are kept as fixtures
/// ([`saved_agents`]): a short film's and a small game's.
pub const SAVED_AGENT_PROJECTS: [&str; 2] = ["movie-live6", "magic-live2"];

/// The agents two live runs' creator designed and saved in the whole-graph
/// format (2026-11-24), copied as they were with their projects' kinds:
/// `<project>/agents/*.toml` and `<project>/kinds/*.yaml`, `project` one of
/// [`SAVED_AGENT_PROJECTS`]. Nothing else of those projects is kept.
/// Read-only: [`saved_agents_project`] lays one out as a project to work in.
pub fn saved_agents(project: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/saved-agents")
        .join(project)
}

/// Lay the saved agents and kinds of `project` ([`saved_agents`]) out
/// under `root` as a project's state: `.polywright/agents/` and
/// `.polywright/kinds/`, with a manifest.
pub fn saved_agents_project(project: &str, root: &Path) {
    let from = saved_agents(project);
    let state = root.join(".polywright");
    for dir in ["agents", "kinds"] {
        let into = state.join(dir);
        std::fs::create_dir_all(&into).expect("the project's folder is made");
        for entry in std::fs::read_dir(from.join(dir)).expect("the fixture's folder") {
            let path = entry.expect("an entry").path();
            let name = path.file_name().expect("a file");
            std::fs::copy(&path, into.join(name)).expect("the fixture's file is copied");
        }
    }
    let manifest = format!("schema = 1\nname = \"{project}\"\n");
    std::fs::write(state.join("project.toml"), manifest).expect("the manifest is written");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every file under `root`, walked.
    fn files(root: &Path) -> Vec<PathBuf> {
        let mut found = Vec::new();
        for entry in std::fs::read_dir(root).expect("the fixture's folder") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                found.extend(files(&path));
            } else {
                found.push(path);
            }
        }
        found
    }

    /// Whether `text` holds `sk-` at the start of a word (a key's prefix),
    /// not inside one (`task-`).
    fn has_key_prefix(text: &str) -> bool {
        text.match_indices("sk-").any(|(at, _)| {
            let before = at.checked_sub(1).and_then(|at| text.as_bytes().get(at));
            before.is_none_or(|before| !before.is_ascii_alphanumeric() && *before != b'_')
        })
    }

    #[test]
    fn the_landed_project_is_scrubbed() {
        let root = hop_run15();
        let files = files(&root);
        assert!(files.len() > 50, "{} files", files.len());
        for path in files {
            let text = String::from_utf8_lossy(&std::fs::read(&path).expect("read")).to_lowercase();
            let shown = path.display();
            assert!(!text.contains("/users/"), "{shown} holds a home path");
            assert!(!has_key_prefix(&text), "{shown} holds a key");
            for word in ["api_key", "apikey", "api-key", "bearer ", "secret"] {
                assert!(!text.contains(word), "{shown} holds {word:?}");
            }
        }
        for part in [
            ".polywright/panels/level-maps.yaml",
            "art/hero/hop-the-frog-sprite.png",
        ] {
            assert!(root.join(part).is_file(), "{part}");
        }
        for left_out in [
            ".polywright/conversations",
            ".polywright/tasks",
            ".polywright/local/log",
        ] {
            assert!(!root.join(left_out).exists(), "{left_out}");
        }
    }

    #[test]
    fn a_key_prefix_is_told_from_a_word_that_ends_in_one() {
        assert!(has_key_prefix("key: sk-abc"));
        assert!(has_key_prefix("sk-abc"));
        assert!(!has_key_prefix("task-1 desk-2"));
    }
}
