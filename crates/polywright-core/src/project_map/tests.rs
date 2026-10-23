use polywright_testkit::projects::{film_folder, game_folder, rust_workspace, write_files};

use super::*;

fn mapped(fill: fn(&Path)) -> (tempfile::TempDir, ProjectMap) {
    let dir = tempfile::tempdir().unwrap();
    fill(dir.path());
    let map = ProjectMap::scanned(&scan(dir.path()), &MimeRegistry::builtin());
    (dir, map)
}

fn domain_ids(map: &ProjectMap) -> Vec<&str> {
    map.domains
        .iter()
        .map(|found| found.domain.as_str())
        .collect()
}

fn tool_names(map: &ProjectMap) -> Vec<(&str, &str)> {
    map.tools
        .iter()
        .map(|tool| (tool.name.as_str(), tool.kind.as_str()))
        .collect()
}

#[test]
fn a_rust_workspace_is_software_with_its_crates_as_a_kind_found_in_place() {
    let (_dir, map) = mapped(rust_workspace);
    assert_eq!(domain_ids(&map), ["software"]);
    assert!(map.is_code());
    assert!(!map.is_empty());
    assert_eq!(map.domains[0].evidence[0], "Cargo.toml");
    assert_eq!(
        tool_names(&map),
        [
            ("git", "version control"),
            ("GitHub Actions", "ci"),
            ("Rust", "project file"),
        ]
    );
    let paths: Vec<&str> = map
        .structure
        .iter()
        .map(|area| area.path.as_str())
        .collect();
    assert_eq!(paths, [".", "crates"]);
    let crates = &map.structure[1];
    assert_eq!((crates.files, crates.folders), (6, 5));
    assert_eq!(crates.types[0].mime, "text/x-rust");
    let crate_kind = map.kinds.iter().find(|kind| kind.id == "crate").unwrap();
    assert_eq!(crate_kind.discover.as_deref(), Some("crates/*/Cargo.toml"));
    assert_eq!(crate_kind.count, 2);
    assert_eq!(
        crate_kind.parts,
        [CandidatePart {
            slot: "manifest".to_string(),
            glob: "Cargo.toml".to_string(),
            accepts: vec!["text/x-toml".to_string()],
        }]
    );
    let docs: Vec<&str> = map.docs.iter().map(|doc| doc.path.as_str()).collect();
    assert_eq!(docs, ["CONTRIBUTING.md", "README.md"]);
    let text = map.text();
    for phrase in [
        "Domains, strongest first: software (Cargo.toml;",
        "For software work, suggest panels for its parts",
        "- crates: 6 files, 5 folders [text/x-rust 4, text/x-toml 2",
        "- crate \"Crate\": discover \"crates/*/Cargo.toml\", 2 on disk; parts manifest = \
         \"Cargo.toml\" [text/x-toml]",
        "- git (version control, .git)",
        "Counted by PolyWright's scan; no file was read.",
    ] {
        assert!(text.contains(phrase), "{phrase}\n{text}");
    }
    assert!(!text.contains("leave out"));
}

#[test]
fn a_film_folder_is_film_with_its_footage_and_no_version_control() {
    let (_dir, map) = mapped(film_folder);
    assert_eq!(domain_ids(&map), ["film"]);
    assert!(!map.is_code());
    assert_eq!(tool_names(&map), [("Final Cut Pro", "project file")]);
    let footage = map.kinds.iter().find(|kind| kind.id == "footage").unwrap();
    assert_eq!(footage.discover.as_deref(), Some("footage/*"));
    assert_eq!(footage.count, 4);
    assert_eq!(footage.parts[0].slot, "clip");
    assert_eq!(footage.parts[0].glob, "{id}.*");
    assert_eq!(footage.parts[0].accepts, ["video/*"]);
    let text = map.text();
    assert!(text.contains("For film and video work, suggest panels for a footage library"));
    assert!(text.contains("For film and video work, leave out source control"));
}

#[test]
fn a_godot_folder_is_a_game_and_a_game_is_code() {
    let (_dir, map) = mapped(game_folder);
    assert_eq!(domain_ids(&map)[0], "game");
    assert!(map.is_code());
    assert_eq!(map.domains[0].evidence[0], "project.godot");
    assert!(tool_names(&map).contains(&("Godot", "project file")));
}

#[test]
fn a_shared_file_marks_items_in_a_top_folder_but_not_deep_in_code() {
    let dir = tempfile::tempdir().unwrap();
    write_files(
        dir.path(),
        &[
            ("levels/forest/level.json", "{}"),
            ("levels/forest/notes.md", ""),
            ("levels/cave/level.json", "{}"),
            ("levels/cave/README", ""),
            ("app/src/a/tests.rs", ""),
            ("app/src/b/tests.rs", ""),
        ],
    );
    let map = ProjectMap::scanned(&scan(dir.path()), &MimeRegistry::builtin());
    let kinds: Vec<(&str, Option<&str>)> = map
        .kinds
        .iter()
        .map(|kind| (kind.id.as_str(), kind.discover.as_deref()))
        .collect();
    assert_eq!(kinds, [("level", Some("levels/*/level.json"))]);
    assert_eq!(map.kinds[0].parts[0].slot, "level");
    assert_eq!(map.kinds[0].name, "Level");
}

#[test]
fn weak_signals_need_a_real_share_and_trail_strong_ones() {
    let dir = tempfile::tempdir().unwrap();
    write_files(
        dir.path(),
        &[
            ("chapters/one.md", "# One"),
            ("chapters/two.md", "# Two"),
            ("chapters/three.md", "# Three"),
            ("cover.png", "png"),
        ],
    );
    let map = ProjectMap::scanned(&scan(dir.path()), &MimeRegistry::builtin());
    assert_eq!(domain_ids(&map), ["writing"]);
    let chapter = map.kinds.iter().find(|kind| kind.id == "chapter").unwrap();
    assert_eq!(chapter.parts[0].slot, "text");
    assert_eq!(chapter.parts[0].accepts, ["text/markdown"]);
    assert_eq!(domains::profile("nope"), None);
    assert!(domains::marks(
        "ProjectSettings/ProjectVersion.txt",
        "ProjectSettings/ProjectVersion.txt"
    ));
    assert!(!domains::marks("*.md", ".md"));
}

#[test]
fn an_empty_folder_shows_no_domain_and_nothing_to_read() {
    let dir = tempfile::tempdir().unwrap();
    let map = ProjectMap::scanned(&scan(dir.path()), &MimeRegistry::builtin());
    assert!(map.is_empty());
    assert!(!map.is_code());
    assert!(map.text().contains("Domains: none the files show yet."));
}

#[test]
fn the_scan_leaves_out_what_git_ignores_and_build_output_without_hitting_its_cap() {
    let dir = tempfile::tempdir().unwrap();
    rust_workspace(dir.path());
    write_files(
        dir.path(),
        &[
            (".gitignore", "/target\nrenders/\n*.log\n"),
            ("renders/final.mov", "ignored by .gitignore"),
            ("crates/gears-core/debug.log", "ignored by pattern"),
        ],
    );
    // A big ignored target/, and a node_modules/ no ignore file names.
    let mut heavy: Vec<(String, &str)> = Vec::new();
    for n in 0..400 {
        heavy.push((format!("target/debug/deps/lib{n}.rlib"), ""));
        heavy.push((format!("node_modules/pkg{n}/index.js"), ""));
    }
    let heavy: Vec<(&str, &str)> = heavy.iter().map(|(p, c)| (p.as_str(), *c)).collect();
    write_files(dir.path(), &heavy);
    let found = scan_at_most(dir.path(), 50);
    assert!(!found.truncated, "the cap is never reached");
    assert_eq!(found.files.len(), 10);
    assert!(found.files.iter().all(|path| {
        !path.starts_with("target/")
            && !path.starts_with("node_modules/")
            && !path.starts_with("renders/")
            && !path.ends_with(".log")
    }));
    // The ignore file itself is hidden evidence, as git is.
    assert!(found.hidden.contains(&".gitignore".to_string()));
    let map = ProjectMap::scanned(&found, &MimeRegistry::builtin());
    let paths: Vec<&str> = map
        .structure
        .iter()
        .map(|area| area.path.as_str())
        .collect();
    assert_eq!(paths, [".", "crates"]);
    assert!(scan::OUTPUT_FOLDERS.contains(&"target"));
    assert!(scan::SKIPPED_FOLDERS.contains(&"node_modules"));
}

#[test]
fn the_scan_skips_build_output_and_hidden_files_and_stops_where_it_must() {
    let dir = tempfile::tempdir().unwrap();
    let deep = format!("{}/deep.txt", ["d"; scan::MAX_SCAN_DEPTH + 2].join("/"));
    write_files(
        dir.path(),
        &[
            ("node_modules/left-pad/index.js", ""),
            (".polywright/project.toml", ""),
            (".gitlab-ci.yml", ""),
            (".circleci/config.yml", ""),
            ("src/.hidden", ""),
            ("a.txt", ""),
            ("noext", ""),
            (&deep, ""),
        ],
    );
    let found = scan(dir.path());
    assert_eq!(found.files, ["a.txt", "noext"]);
    assert_eq!(
        found.hidden,
        [".circleci", ".circleci/config.yml", ".gitlab-ci.yml"]
    );
    assert!(!found.truncated);
    assert_eq!(found.folders, 1 + scan::MAX_SCAN_DEPTH);
    let cut = scan_at_most(dir.path(), 1);
    assert_eq!(cut.files, ["a.txt"]);
    assert!(cut.truncated);
    let map = ProjectMap::scanned(&cut, &MimeRegistry::builtin());
    // It walks depth first, so the folders above the cut were counted.
    let stopped = format!("(1 files in {} folders, and stopped there)", cut.folders);
    assert_eq!(cut.folders, scan::MAX_SCAN_DEPTH);
    assert!(map.text().contains(&stopped));
    assert_eq!(
        tool_names(&ProjectMap::scanned(&found, &MimeRegistry::builtin())),
        [("GitLab CI", "ci"), ("CircleCI", "ci")]
    );
    assert_eq!(map.structure[0].types[0].mime, "text/plain");
    let types = &ProjectMap::scanned(&found, &MimeRegistry::builtin()).structure[0].types;
    assert!(types.iter().any(|count| count.mime == "(no extension)"));
}

#[test]
fn the_explorer_s_report_says_what_things_mean_and_the_disk_what_is_there() {
    let (dir, scanned) = mapped(rust_workspace);
    let kind = |id: &str, folder: &str, discover: Option<&str>| CandidateKind {
        id: id.to_string(),
        name: id.to_string(),
        folder: folder.to_string(),
        discover: discover.map(str::to_string),
        parts: vec![CandidatePart {
            slot: "source".to_string(),
            glob: "src/**/*.rs".to_string(),
            accepts: vec!["text/*".to_string()],
        }],
        count: 99,
        ..CandidateKind::default()
    };
    let report = ProjectMap {
        summary: "Gears turns things.".to_string(),
        domains: vec![
            DomainFinding {
                domain: "software".to_string(),
                evidence: vec!["a Rust workspace".to_string()],
            },
            DomainFinding {
                domain: "writing".to_string(),
                evidence: Vec::new(),
            },
        ],
        structure: vec![Area {
            path: "crates/".to_string(),
            holds: "The crates.".to_string(),
            ..Area::default()
        }],
        workflows: vec![WorkflowCommand {
            stage: "test".to_string(),
            command: "cargo test --workspace".to_string(),
            source: "CONTRIBUTING.md:1".to_string(),
        }],
        docs: vec![DocNote {
            path: "README.md".to_string(),
            about: "What Gears is.".to_string(),
        }],
        conventions: vec!["One crate per concern.".to_string()],
        tools: vec![
            ExistingTool {
                name: "GIT".to_string(),
                ..ExistingTool::default()
            },
            ExistingTool {
                name: "cargo".to_string(),
                kind: "build".to_string(),
                evidence: "Cargo.toml".to_string(),
            },
        ],
        kinds: vec![
            kind("crate", "crates", Some("crates/*/Cargo.toml")),
            kind("Bad Kind", "crates", None),
            kind("plugin", "plugins", Some("plugins/*/Cargo.toml")),
            kind("unsafe", "crates", Some("../*/Cargo.toml")),
            kind("layout", "crates", None),
            kind("missing", "nowhere", None),
            kind("blank", " ", None),
        ],
        questions: vec!["Who uses it?".to_string()],
        ..ProjectMap::default()
    };
    let map = scanned.clone().explored(report, dir.path());
    assert!(map.explored);
    assert_eq!(map.summary, "Gears turns things.");
    assert_eq!(domain_ids(&map), ["software", "writing"]);
    assert_eq!(map.domains[0].evidence, ["a Rust workspace"]);
    assert_eq!(map.structure, {
        let mut areas = scanned.structure.clone();
        areas[1].holds = "The crates.".to_string();
        areas
    });
    assert_eq!(map.docs[0].about, "What Gears is.");
    assert_eq!(map.docs[1].path, "CONTRIBUTING.md");
    let tools: Vec<&str> = map.tools.iter().map(|tool| tool.name.as_str()).collect();
    assert_eq!(tools, ["git", "GitHub Actions", "Rust", "cargo"]);
    let kinds: Vec<(&str, usize)> = map.kinds.iter().map(|k| (k.id.as_str(), k.count)).collect();
    assert_eq!(kinds, [("crate", 2), ("layout", 2)]);
    assert_eq!(map.totals, scanned.totals);
    let text = map.text();
    for phrase in [
        "What it is: Gears turns things.",
        "software (a Rust workspace), writing",
        "For writing work, suggest panels",
        "- crates: 6 files, 5 folders [",
        "]: The crates.",
        "- test: `cargo test --workspace` (CONTRIBUTING.md:1)",
        "- README.md: What Gears is.",
        "- CONTRIBUTING.md\n",
        "Conventions:\n- One crate per concern.",
        "- layout \"layout\": folder \"crates\", 2 on disk;",
        "Open questions:\n- Who uses it?",
        "Read by PolyWright's explorer.",
    ] {
        assert!(text.contains(phrase), "{phrase}\n{text}");
    }
    // Code and writing together: nothing tells the agents to leave out
    // source control or builds.
    assert!(!text.contains("leave out"), "{text}");
}

#[test]
fn build_output_is_left_out_only_where_a_build_puts_it_and_core_kinds_are_no_candidates() {
    let dir = tempfile::tempdir().unwrap();
    write_files(
        dir.path(),
        &[
            ("build/app.o", ""),
            ("dist/app.js", ""),
            ("web/package.json", "{}"),
            ("web/dist/bundle.js", ""),
            ("src/build/mod.rs", ""),
            ("src/coverage.rs", ""),
            ("tasks/one.md", "# One"),
            ("tasks/two.md", "# Two"),
            ("tasks/three.md", "# Three"),
        ],
    );
    let found = scan(dir.path());
    assert_eq!(
        found.files,
        [
            "src/build/mod.rs",
            "src/coverage.rs",
            "tasks/one.md",
            "tasks/three.md",
            "tasks/two.md",
            "web/package.json",
        ]
    );
    let map = ProjectMap::scanned(&found, &MimeRegistry::builtin());
    assert!(
        map.kinds.iter().all(|kind| kind.id != "task"),
        "{:?}",
        map.kinds
    );
}

#[test]
fn a_marker_keeps_its_domain_however_many_media_files_there_are() {
    let dir = tempfile::tempdir().unwrap();
    game_folder(dir.path());
    let sprites: Vec<String> = (0..400).map(|n| format!("art/sprites/s{n}.png")).collect();
    let files: Vec<(&str, &str)> = sprites.iter().map(|p| (p.as_str(), "png")).collect();
    write_files(dir.path(), &files);
    let map = ProjectMap::scanned(&scan(dir.path()), &MimeRegistry::builtin());
    // The art is the larger share, but the project file says it's a game.
    assert_eq!(domain_ids(&map), ["game", "visual_art"]);
    assert!(map.is_code());
    assert!(!map.text().contains("leave out"));
}

#[test]
fn a_map_is_kept_only_once_the_project_has_its_folder() {
    let (dir, map) = mapped(film_folder);
    assert!(!save(dir.path(), &map).unwrap());
    assert_eq!(load(dir.path()), None);
    std::fs::create_dir(dir.path().join(MARKER_DIR)).unwrap();
    assert!(save(dir.path(), &map).unwrap());
    assert_eq!(load(dir.path()), Some(map));
    std::fs::write(
        dir.path().join(MARKER_DIR).join(PROJECT_MAP_FILE),
        "not json",
    )
    .unwrap();
    assert_eq!(load(dir.path()), None);
    // A file where the local folder should be fails the write.
    let blocked = tempfile::tempdir().unwrap();
    std::fs::create_dir(blocked.path().join(MARKER_DIR)).unwrap();
    std::fs::write(blocked.path().join(MARKER_DIR).join("local"), "").unwrap();
    assert!(save(blocked.path(), &ProjectMap::default()).is_err());
}

#[test]
fn kind_ids_are_singular_and_names_are_capitalised() {
    assert_eq!(kind_id("crates").as_deref(), Some("crate"));
    assert_eq!(kind_id("Levels").as_deref(), Some("level"));
    assert_eq!(kind_id("glass").as_deref(), Some("glass"));
    assert_eq!(kind_id("bus").as_deref(), Some("bus"));
    assert_eq!(kind_id("2024").as_deref(), None);
    assert_eq!(kind_name("level_pack"), "Level pack");
    assert_eq!(kind_name(""), "");
}

fn kinds_of(files: &[(&str, &str)]) -> Vec<(String, Option<String>, usize)> {
    let dir = tempfile::tempdir().unwrap();
    write_files(dir.path(), files);
    let map = ProjectMap::scanned(&scan(dir.path()), &MimeRegistry::builtin());
    map.kinds
        .into_iter()
        .map(|kind| (kind.id, kind.discover, kind.count))
        .collect()
}

#[test]
fn a_folder_of_items_is_told_by_the_file_most_of_them_share() {
    let kinds = kinds_of(&[
        // Three shared files in one folder: of those in as many items, the
        // manifest wins.
        ("pkgs/x/index.txt", ""),
        ("pkgs/y/index.txt", ""),
        ("pkgs/x/notes.txt", ""),
        ("pkgs/y/notes.txt", ""),
        ("pkgs/x/package.json", "{}"),
        ("pkgs/y/package.json", "{}"),
        // Two manifests in as many items each: the first stays.
        ("mods/a/Cargo.toml", ""),
        ("mods/b/Cargo.toml", ""),
        ("mods/a/package.json", "{}"),
        ("mods/b/package.json", "{}"),
        // A shared file in more items than the rest.
        ("apps/a/index.txt", ""),
        ("apps/b/index.txt", ""),
        ("apps/c/index.txt", ""),
        ("apps/a/notes.txt", ""),
        ("apps/b/notes.txt", ""),
        // A folder whose name cannot name a kind, and one too deep to be one.
        ("2024/a/Cargo.toml", ""),
        ("2024/b/Cargo.toml", ""),
        ("a/b/c/d/Cargo.toml", ""),
        ("a/b/c/e/Cargo.toml", ""),
    ]);
    let found: Vec<(&str, Option<&str>, usize)> = kinds
        .iter()
        .map(|(id, discover, count)| (id.as_str(), discover.as_deref(), *count))
        .collect();
    assert_eq!(
        found,
        [
            ("app", Some("apps/*/index.txt"), 3),
            ("mod", Some("mods/*/Cargo.toml"), 2),
            ("pkg", Some("pkgs/*/package.json"), 2),
        ]
    );
}

#[test]
fn a_folder_of_one_kind_of_media_is_a_kind_whose_items_are_its_files() {
    let kinds = kinds_of(&[
        ("sounds/a.wav", ""),
        ("sounds/b.wav", ""),
        ("sounds/c.wav", ""),
        ("models/a.glb", ""),
        ("models/b.glb", ""),
        ("models/c.glb", ""),
        ("notes/a.md", ""),
        ("notes/b.md", ""),
        ("notes/c.md", ""),
        ("pics/a.png", ""),
        ("pics/b.png", ""),
        ("pics/c.png", ""),
        ("clips/a.mp4", ""),
        ("clips/b.mp4", ""),
        ("clips/c.mp4", ""),
        // The same name twice, as folders of items and as files: one kind.
        ("clips/x/meta.json", "{}"),
        ("clips/y/meta.json", "{}"),
    ]);
    let ids: Vec<(&str, Option<&str>)> = kinds
        .iter()
        .map(|(id, discover, _)| (id.as_str(), discover.as_deref()))
        .collect();
    assert_eq!(
        ids,
        [
            ("clip", Some("clips/*/meta.json")),
            ("model", Some("models/*")),
            ("note", Some("notes/*")),
            ("pic", Some("pics/*")),
            ("sound", Some("sounds/*")),
        ]
    );
}

#[test]
fn only_markdown_files_are_the_docs_of_a_docs_folder() {
    let dir = tempfile::tempdir().unwrap();
    write_files(
        dir.path(),
        &[
            ("docs/guide.md", "# Guide"),
            ("docs/logo.png", ""),
            ("README.md", "# Readme"),
        ],
    );
    let map = ProjectMap::scanned(&scan(dir.path()), &MimeRegistry::builtin());
    let docs: Vec<&str> = map.docs.iter().map(|doc| doc.path.as_str()).collect();
    assert_eq!(docs, ["README.md", "docs/guide.md"]);
}

#[test]
fn a_domain_the_explorer_missed_is_kept_from_the_scan() {
    let (dir, scanned) = mapped(rust_workspace);
    let report = ProjectMap {
        summary: "Gears turns things.".to_string(),
        ..ProjectMap::default()
    };
    let map = scanned.clone().explored(report, dir.path());
    assert_eq!(domain_ids(&map), domain_ids(&scanned));
    assert!(!map.domains.is_empty());
}

#[test]
fn a_marker_file_without_a_known_extension_still_names_its_domain() {
    let dir = tempfile::tempdir().unwrap();
    write_files(dir.path(), &[("logo.afdesign", "")]);
    let map = ProjectMap::scanned(&scan(dir.path()), &MimeRegistry::builtin());
    assert_eq!(domain_ids(&map), ["visual_art"]);
    assert_eq!(map.domains[0].evidence, ["logo.afdesign"]);
}

#[test]
fn only_the_files_of_a_continuous_integration_folder_are_evidence() {
    let dir = tempfile::tempdir().unwrap();
    write_files(
        dir.path(),
        &[(".circleci/config.yml", ""), (".circleci/orbs/one.yml", "")],
    );
    let found = scan(dir.path());
    assert_eq!(found.hidden, [".circleci", ".circleci/config.yml"]);
}

#[test]
fn every_domain_has_a_slice_and_a_kind_of_project_names_its_domain() {
    for domain in domains::DOMAINS {
        assert!(domain.slice.len() > 20, "{} has a slice", domain.id);
    }
    let id = |text: &str| domains::named(text).map(|domain| domain.id);
    assert_eq!(id("A 2D platformer game"), Some("game"));
    assert_eq!(id("short film"), Some("film"));
    assert_eq!(id("visual_art"), Some("visual_art"));
    assert_eq!(id("a fantasy novel, writing"), Some("writing"));
    assert_eq!(id("web software"), Some("software"));
    assert_eq!(id("a bakery's social media"), None);
    assert_eq!(id(""), None);
}
