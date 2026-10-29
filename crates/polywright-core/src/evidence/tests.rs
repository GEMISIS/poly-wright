//! What the evidence finds, in a made-up home with made-up projects.

use std::fs;

use super::*;

/// A home with a projects folder, a `bin` folder for `PATH`, and the
/// project being set up.
struct World {
    _dir: tempfile::TempDir,
    root: PathBuf,
    home: PathBuf,
    projects: PathBuf,
    bin: PathBuf,
}

fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let projects = home.join("Projects");
    let bin = home.join("bin");
    let root = projects.join("web-demo");
    for path in [&projects, &bin, &root] {
        fs::create_dir_all(path).unwrap();
    }
    World {
        _dir: dir,
        root,
        home,
        projects,
        bin,
    }
}

impl World {
    fn surroundings(&self) -> Surroundings {
        Surroundings {
            home: Some(self.home.clone()),
            projects: self.projects.clone(),
            path: vec![self.home.join("missing"), self.bin.clone()],
            apps: vec![self.home.join("Applications")],
        }
    }

    fn project(&self, name: &str, markers: &[&str], files: &[&str]) -> PathBuf {
        let dir = self.projects.join(name);
        fs::create_dir_all(&dir).unwrap();
        for marker in markers {
            fs::create_dir_all(dir.join(marker)).unwrap();
        }
        for file in files {
            fs::write(dir.join(file), "").unwrap();
        }
        dir
    }

    fn gather(&self) -> Evidence {
        gather(&self.root, &self.surroundings())
    }
}

/// The version control found under the test's own folder, ignoring
/// whatever the machine has above it.
fn here_within(evidence: &Evidence, world: &World) -> Vec<(VcsKind, PathBuf)> {
    evidence
        .here
        .iter()
        .filter(|(_, dir)| dir.starts_with(world._dir.path()))
        .cloned()
        .collect()
}

#[test]
fn every_kind_has_a_name_and_a_marker() {
    let named: Vec<(&str, &str)> = VcsKind::ALL
        .iter()
        .map(|kind| (kind.name(), kind.marker()))
        .collect();
    assert_eq!(
        named,
        [
            ("git", ".git"),
            ("Jujutsu", ".jj"),
            ("Mercurial", ".hg"),
            ("Subversion", ".svn")
        ]
    );
}

#[test]
fn an_empty_world_has_nothing_to_say() {
    let world = world();
    let evidence = world.gather();
    assert!(here_within(&evidence, &world).is_empty());
    assert!(evidence.others.is_empty());
    assert!(!evidence.git_identity);
    assert!(evidence.tools.is_empty());
    let lines = evidence.version_control_lines(&world.projects);
    assert_eq!(
        lines[1],
        format!(
            "You have no other projects in {} yet.",
            world.projects.display()
        )
    );
    assert_eq!(lines[2], "Git has no global name or email set.");
    assert_eq!(lines[3], "git isn’t installed.");
    let report = evidence.report(&world.projects);
    assert!(report.contains("other projects in"), "{report}");
    assert!(report.contains(": 0\n"), "{report}");
    assert!(
        report.contains("Installed tools: none of the common ones"),
        "{report}"
    );
    assert!(!report.contains("Across them"), "{report}");
}

#[test]
fn version_control_around_the_folder_is_found_innermost_first() {
    let world = world();
    fs::create_dir_all(world.home.join(".hg")).unwrap();
    fs::create_dir_all(world.root.join(".git")).unwrap();
    fs::create_dir_all(world.root.join(".jj")).unwrap();
    let evidence = world.gather();
    assert_eq!(
        here_within(&evidence, &world),
        [
            (VcsKind::Git, world.root.clone()),
            (VcsKind::Jujutsu, world.root.clone()),
            (VcsKind::Mercurial, world.home.clone()),
        ]
    );
    let (kind, dir) = evidence.repository().unwrap();
    assert_eq!((*kind, dir), (VcsKind::Git, &world.root));
    assert_eq!(
        evidence.version_control_lines(&world.projects)[0],
        format!(
            "This folder is inside a git repository ({}).",
            world.root.display()
        )
    );
}

#[test]
fn a_folder_outside_any_repository_says_so() {
    let evidence = Evidence::default();
    assert_eq!(evidence.repository(), None);
    assert_eq!(
        evidence.version_control_lines(Path::new("/p"))[0],
        "This folder isn’t in a repository, and neither are the folders around it."
    );
}

#[test]
fn the_other_projects_are_read_for_their_version_control_and_tools() {
    let world = world();
    world.project("api", &[".git"], &["Cargo.toml", "Makefile"]);
    world.project("site", &[".git"], &["package.json", "pnpm-lock.yaml"]);
    world.project("notes", &[], &[]);
    world.project("old", &[".svn", ".hg"], &["requirements.txt"]);
    world.project(".hidden", &[".git"], &[]);
    fs::write(world.projects.join("loose-file.txt"), "").unwrap();
    let configured = world.project("planned", &[".jj"], &["package.json"]);
    fs::create_dir_all(configured.join(MARKER_DIR)).unwrap();
    fs::write(
        configured.join(MARKER_DIR).join(MANIFEST_FILE),
        "schema = 1\nname = \"planned\"\nstack = [\"javascript\", \"Svelte\"]\n",
    )
    .unwrap();
    let evidence = world.gather();
    let names: Vec<&str> = evidence
        .others
        .iter()
        .map(|other| other.name.as_str())
        .collect();
    assert_eq!(names, ["api", "notes", "old", "planned", "site"]);
    let api = &evidence.others[0];
    assert_eq!(api.vcs, [VcsKind::Git]);
    assert_eq!(api.tools, ["Rust"]);
    let old = &evidence.others[2];
    assert_eq!(old.vcs, [VcsKind::Mercurial, VcsKind::Subversion]);
    let planned = &evidence.others[3];
    assert_eq!(
        planned.tools,
        ["javascript", "Svelte"],
        "the configuration's tools, with package.json already said"
    );
    assert_eq!(evidence.others[4].tools, ["JavaScript", "pnpm"]);
    assert_eq!(evidence.others_using(VcsKind::Git), 2);
    assert_eq!(
        evidence.tool_counts()[0],
        ("JavaScript".to_string(), 1),
        "ties by name"
    );
    let lines = evidence.version_control_lines(&world.projects);
    assert_eq!(lines[1], "2 of your 5 other projects use git.");
    assert_eq!(
        &lines[2..5],
        [
            "1 of them use Jujutsu.",
            "1 of them use Mercurial.",
            "1 of them use Subversion."
        ]
    );
    let report = evidence.report(&world.projects);
    assert!(report.contains("- api: git; Rust\n"), "{report}");
    assert!(
        report.contains("- notes: no version control; tools unknown\n"),
        "{report}"
    );
    assert!(report.contains("Across them: "), "{report}");
}

#[test]
fn every_or_no_other_project_using_git_reads_plainly() {
    let some = |vcs: Vec<VcsKind>| OtherProject {
        name: "x".to_string(),
        vcs,
        tools: Vec::new(),
    };
    let all = Evidence {
        others: vec![some(vec![VcsKind::Git]), some(vec![VcsKind::Git])],
        ..Evidence::default()
    };
    assert_eq!(
        all.version_control_lines(Path::new("/p"))[1],
        "All 2 of your other projects use git."
    );
    let none = Evidence {
        others: vec![some(Vec::new())],
        ..Evidence::default()
    };
    assert_eq!(
        none.version_control_lines(Path::new("/p"))[1],
        "None of your 1 other projects use git."
    );
}

#[test]
fn the_most_used_tools_come_first() {
    let with = |tools: &[&str]| OtherProject {
        name: "x".to_string(),
        vcs: Vec::new(),
        tools: tools.iter().map(|word| word.to_string()).collect(),
    };
    let evidence = Evidence {
        others: vec![with(&["Rust"]), with(&["Go", "Rust"]), with(&["Go"])],
        ..Evidence::default()
    };
    assert_eq!(
        evidence.tool_counts(),
        [("Go".to_string(), 2), ("Rust".to_string(), 2)]
    );
    let more = Evidence {
        others: vec![with(&["Rust"]), with(&["Go", "Rust"])],
        ..Evidence::default()
    };
    assert_eq!(more.tool_counts()[0], ("Rust".to_string(), 2));
}

#[test]
fn too_many_projects_are_cut_to_the_first_few() {
    let world = world();
    for index in 0..MAX_OTHER_PROJECTS + 2 {
        world.project(&format!("p{index:03}"), &[], &[]);
    }
    assert_eq!(world.gather().others.len(), MAX_OTHER_PROJECTS);
}

#[test]
fn a_missing_projects_folder_or_project_reads_as_none() {
    let world = world();
    world.project("api", &[".git"], &[]);
    let missing = world.projects.join("nowhere");
    let evidence = gather(
        &missing,
        &Surroundings {
            projects: missing.join("also-missing"),
            ..world.surroundings()
        },
    );
    assert!(evidence.others.is_empty());
    let from_elsewhere = gather(&missing, &world.surroundings());
    assert_eq!(from_elsewhere.others.len(), 2, "api and web-demo");
}

#[test]
fn the_global_git_identity_is_read_from_either_file() {
    let world = world();
    assert!(!world.gather().git_identity);
    fs::write(world.home.join(".gitconfig"), "[core]\n\teditor = vim\n").unwrap();
    assert!(!world.gather().git_identity);
    let xdg = world.home.join(".config/git");
    fs::create_dir_all(&xdg).unwrap();
    fs::write(xdg.join("config"), "[user]\n\temail = me@example.com\n").unwrap();
    assert!(world.gather().git_identity);
    let nobody = Surroundings {
        home: None,
        ..world.surroundings()
    };
    assert!(!gather(&world.root, &nobody).git_identity);
}

#[test]
fn only_a_user_section_with_a_name_or_email_counts() {
    assert!(names_a_user("[user]\n  name = Ada\n"));
    assert!(names_a_user("[ user ]\nemail=ada@example.com"));
    assert!(!names_a_user("[user]\n  signingkey = ABC\n"));
    assert!(!names_a_user("[user]\n  name\n"));
    assert!(!names_a_user("[alias]\n  name = st\n[user]\n"));
    assert!(!names_a_user("name = Ada\n"));
    assert!(!names_a_user(""));
}

#[test]
fn projects_of_any_kind_give_their_tools_away() {
    let world = world();
    world.project("novel", &["Draft.scriv"], &["SUMMARY.md", "act-1.FOUNTAIN"]);
    world.project("album", &["Songs.logicx"], &["mix.als", "notes.txt"]);
    world.project(
        "study",
        &["data"],
        &["study.Rproj", "DESCRIPTION", "fit.ipynb"],
    );
    fs::write(world.projects.join("study/data/trial.csv"), "").unwrap();
    world.project(
        "game",
        &["ProjectSettings"],
        &["project.godot", "hero.blend"],
    );
    fs::write(
        world
            .projects
            .join("game/ProjectSettings/ProjectVersion.txt"),
        "",
    )
    .unwrap();
    // A bare extension names nothing.
    world.project("odd", &[], &[".tex", "readme.texts"]);
    let evidence = world.gather();
    let tools = |name: &str| {
        let other = evidence.others.iter().find(|other| other.name == name);
        other.unwrap().tools.clone()
    };
    assert_eq!(tools("novel"), ["Markdown book", "Scrivener", "Fountain"]);
    assert_eq!(tools("album"), ["Logic Pro", "Ableton Live"]);
    assert_eq!(tools("study"), ["Jupyter", "R", "CSV data"]);
    assert_eq!(tools("game"), ["Blender", "Godot", "Unity"]);
    assert!(tools("odd").is_empty());
}

#[test]
fn installed_tools_are_found_along_path() {
    let world = world();
    for name in ["git", "cargo.exe", "pnpm.cmd"] {
        installed_program(&world.bin.join(name));
    }
    fs::create_dir_all(world.bin.join("node")).unwrap();
    let evidence = world.gather();
    assert_eq!(evidence.tools, ["git", "cargo", "pnpm"]);
    assert_eq!(
        evidence.version_control_lines(&world.projects)[3],
        "git is installed."
    );
    let report = evidence.report(&world.projects);
    assert!(
        report.contains("Installed tools: git, cargo, pnpm\n"),
        "{report}"
    );
}

/// Write a program at `path`, one the system can run.
fn installed_program(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, "").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

#[test]
fn a_tool_installed_as_an_app_is_installed() {
    // Live run 12: Godot in /Applications, on no PATH, read as "not found".
    let world = world();
    installed_program(
        &world
            .home
            .join("Applications/Godot.app/Contents/MacOS/Godot"),
    );
    let report = world.gather().report(&world.projects);
    assert!(report.contains("Installed tools: godot\n"), "{report}");
}

#[test]
fn a_git_identity_reads_as_known() {
    let evidence = Evidence {
        git_identity: true,
        ..Evidence::default()
    };
    assert_eq!(
        evidence.version_control_lines(Path::new("/p"))[2],
        "Git knows who you are: a global name or email is set."
    );
}
