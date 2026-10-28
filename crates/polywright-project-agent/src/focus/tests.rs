//! Focus in words, the floor under what agents change, and what a finished
//! task says about its focus.

use std::path::PathBuf;

use chrono::Utc;
use polywright_backend::SpecialistDefinition;
use polywright_backend::tools::DispatchArgs;
use polywright_core::kind::{KindCatalog, KindRef};
use polywright_core::landing::{FileChange as Landed, Lander};
use polywright_core::project_map::Area;
use polywright_core::settings::UserSettings;
use polywright_core::store::StateStore;
use polywright_core::task::{ChangedFile, FileChange, TaskDisposition, TaskLanding, TaskStatus};
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use polywright_core::{ConversationId, TaskId};
use serde_json::json;

use super::*;
use crate::tests::kinds::*;
use crate::tests::support::*;

const ALL: [AutonomyLevel; 3] = [
    AutonomyLevel::GuideMe,
    AutonomyLevel::Balanced,
    AutonomyLevel::Autonomous,
];

#[test]
fn the_focus_says_the_agent_s_words_and_the_task_s_then_the_contract() {
    let text = focus_text(
        Some(" the UI, not other parts of the system "),
        Some("the save dialog"),
        false,
        AutonomyLevel::Balanced,
    );
    assert!(
        text.starts_with(
            "Your focus: the UI, not other parts of the system\nThis task's focus: the save \
             dialog\n\nHow to work with it:\n- Your work centres on the focus. It describes the \
             work, not a fence"
        ),
        "{text}"
    );
    for line in [
        "make them properly",
        "Balanced: before a large change outside the focus",
        "End your report with a \"Beyond the focus\" section",
        "Never write in .polywright/ or .git/, or outside the project folder",
        "The project map says where things live",
    ] {
        assert!(text.contains(line), "{line} in {text}");
    }
    // No focus at all still gets the contract; blank words are none.
    let none = focus_text(None, Some("  "), false, AutonomyLevel::GuideMe);
    assert!(none.starts_with(NO_FOCUS), "{none}");
    assert!(
        none.contains("Guide me: before changing anything outside the focus, ask the user"),
        "{none}"
    );
    let free = focus_text(None, Some("docs"), false, AutonomyLevel::Autonomous);
    assert!(free.starts_with("This task's focus: docs\n"), "{free}");
    assert!(
        free.contains("without asking, and report each one"),
        "{free}"
    );
}

#[test]
fn a_reader_s_focus_asks_for_no_report_of_changes() {
    for autonomy in ALL {
        let text = focus_text(Some("the build"), None, true, autonomy);
        assert!(text.ends_with("say where your answer goes beyond the focus."));
        assert!(!text.contains(BEYOND_FOCUS), "{text}");
        assert!(!text.contains("Never write"), "{text}");
    }
}

#[test]
fn the_floor_is_polywright_s_state_and_git_in_any_case() {
    for path in [
        ".polywright/agents/coder.toml",
        ".PolyWright/kinds/shot.yaml",
        ".git/config",
        "vendor/lib/.GIT/hooks/pre-commit",
        // Windows reads a name without its trailing dots and spaces.
        ".polywright./project.toml",
        ".git /config",
    ] {
        assert!(below_floor(path), "{path}");
    }
    for path in [
        "src/main.rs",
        "docs/.polywright/notes.md",
        ".github/ci.yml",
        ".gitignore",
    ] {
        assert!(!below_floor(path), "{path}");
    }
}

#[test]
fn only_a_panel_s_own_folder_is_a_panel_asset() {
    for path in [
        ".polywright/panels/roadmap/data.json",
        ".polywright/local/panels/board/web/index.html",
        ".PolyWright/Panels/roadmap/data.json",
    ] {
        assert!(panel_asset(path), "{path}");
    }
    for path in [
        ".polywright/panels/roadmap.yaml",
        ".polywright/agents/coder.toml",
        ".polywright/project.toml",
        ".polywright/kinds/shot.toml",
        ".polywright/items/shot/a.toml",
        ".polywright/models.toml",
        ".polywright/local/pipeui/state.json",
        ".polywright/panels/roadmap/.git/config",
        "src/panels/roadmap/data.json",
    ] {
        assert!(!panel_asset(path), "{path}");
    }
}

#[test]
fn a_path_through_a_link_or_up_and_out_escapes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("src/ui")).unwrap();
    let outside = tempfile::tempdir().unwrap();
    link(outside.path(), &root.join("out"));
    // A link that stays inside the project is fine.
    link(&root.join("src"), &root.join("source"));
    assert!(!escapes(root, "src/ui/app.rs"));
    assert!(!escapes(root, "source/ui/app.rs"));
    assert!(!escapes(root, "README.md"));
    assert!(!escapes(root, "new/folder/file.rs"), "not there yet");
    for path in [
        "out/x.rs",
        "out/deeper/x.rs",
        "../x.rs",
        "src/../../x",
        "/etc/passwd",
        "a//b",
        "./a",
    ] {
        assert!(escapes(root, path), "{path}");
    }
    // A workspace that can't be resolved fails closed.
    assert!(escapes(&root.join("gone"), "src/ui/app.rs"));
}

/// A symbolic link at `at` to the folder `to`.
fn link(to: &std::path::Path, at: &std::path::Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(to, at).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_dir(to, at).unwrap();
}

fn map(areas: &[&str]) -> ProjectMap {
    ProjectMap {
        structure: areas
            .iter()
            .map(|path| Area {
                path: path.to_string(),
                ..Area::default()
            })
            .collect(),
        ..ProjectMap::default()
    }
}

#[test]
fn areas_follow_the_map_one_folder_deep() {
    let map = map(&[".", "crates/", "docs", "web/app"]);
    let paths = [
        "crates/polywright-ui/src/lib.rs",
        "crates/polywright-ui/Cargo.toml",
        "crates/polywright-core/src/task.rs",
        "crates/README.md",
        "docs/guide.md",
        "web/app/src/main.ts",
        "scripts/build.sh",
        "Cargo.toml",
        "README.md",
    ];
    assert_eq!(
        areas(&paths, &map),
        [
            "crates/polywright-ui",
            "crates/polywright-core",
            "crates",
            "docs",
            "web/app/src",
            "scripts",
            TOP_LEVEL
        ]
    );
    assert!(areas(&[], &map).is_empty());
}

#[test]
fn the_beyond_the_focus_section_is_read_from_the_report() {
    let report = "Fixed the dialog.\n\n## Files\n- src/ui/dialog.rs\n\n## Beyond the focus\n\
                  - crates/core/src/save.rs: the save path was wrong there.\n\n## Caveats\nNone.";
    assert_eq!(
        beyond_focus(report).as_deref(),
        Some("- crates/core/src/save.rs: the save path was wrong there.")
    );
    let inline = "Done.\n**Beyond the focus:** the docs, which named the old flag.\n\
                  **Caveats:** none.";
    assert_eq!(
        beyond_focus(inline).as_deref(),
        Some("the docs, which named the old flag.")
    );
    let bold =
        "Done.\n**Beyond the focus**\nThe build script.\nTests:\nall pass\n**Caveats**\nNone.";
    assert_eq!(
        beyond_focus(bold).as_deref(),
        Some("The build script.\nTests:\nall pass"),
        "a short label is not a heading"
    );
    let plain = "Done.\nbeyond the focus: the build script, which pinned the old path.\n\
                 It now reads the new one.\n### Caveats:\nNone.";
    assert_eq!(
        beyond_focus(plain).as_deref(),
        Some("the build script, which pinned the old path.\nIt now reads the new one.")
    );
    let headed = "# Beyond the focus:\n- one thing:\n  the reason\n";
    assert_eq!(
        beyond_focus(headed).as_deref(),
        Some("- one thing:\n  the reason")
    );
    // Nothing beyond the focus is no finding.
    for nothing in [
        "Done.\n## Beyond the focus\n\n## Caveats",
        "**Beyond the focus:** Nothing.",
        "Beyond the focus: None",
        "## Beyond the focus\nN/A\n",
    ] {
        assert_eq!(beyond_focus(nothing), None, "{nothing}");
    }
    // Prose that starts with the words, or a bold phrase, is not the
    // heading.
    for prose in [
        "Beyond the focusing lens, all is well.",
        "Beyond the focus of this task: I renamed a crate.",
        "## Beyond the focus of this task\nA crate.",
        "**Beyond the focus of this task** I renamed a crate.",
        "**unclosed bold",
        "Nothing to see.",
    ] {
        assert_eq!(beyond_focus(prose), None, "{prose}");
    }
    assert_eq!(
        beyond_focus(r#"{"summary": "x", "beyond_focus": " the docs "}"#).as_deref(),
        Some("the docs")
    );
    assert_eq!(
        beyond_focus(r#"{"beyond_the_focus": "the tests"}"#).as_deref(),
        Some("the tests")
    );
    assert_eq!(beyond_focus(r#"{"beyond_focus": "nothing"}"#), None);
    assert_eq!(beyond_focus(r#"{"summary": "x"}"#), None);
}

#[test]
fn a_focus_is_one_line_and_capped() {
    assert_eq!(
        one_line("  the UI,\n\n  not the\tbackend ").as_deref(),
        Some("the UI, not the backend")
    );
    assert_eq!(one_line(" \n "), None);
    let long = "word ".repeat(100);
    let cut = one_line(&long).unwrap();
    assert!(cut.ends_with("word..."), "{cut}");
    assert!(cut.chars().count() <= FOCUS_CAP + 3, "{cut}");
    let text = focus_text(Some(&long), Some(&long), false, AutonomyLevel::Balanced);
    let first = text.lines().next().unwrap();
    assert!(first.chars().count() <= FOCUS_CAP + 15, "{first}");
}

#[test]
fn a_description_s_first_sentence_skips_abbreviations() {
    assert_eq!(
        first_sentence("Draws a shot's frame"),
        "Draws a shot's frame"
    );
    assert_eq!(first_sentence("Draws frames. Never edits."), "Draws frames");
    assert_eq!(
        first_sentence("Tests tools, e.g. Cargo and npm. Reports failures."),
        "Tests tools, e.g. Cargo and npm"
    );
    assert_eq!(
        first_sentence("Reviews work by J. Smith. Then reports."),
        "Reviews work by J. Smith"
    );
    assert_eq!(
        first_sentence("Fixes v1. then v2. Ships 3 builds."),
        "Fixes v1. then v2"
    );
    assert_eq!(first_sentence("Checks the build.  "), "Checks the build");
}

#[test]
fn an_old_agent_over_kinds_gets_a_focus_in_words() {
    let (catalog, _) = KindCatalog::with_project(story_kinds());
    let artist = artist();
    assert_eq!(
        repair::derived_focus(&artist, &catalog).as_deref(),
        Some(
            "Its work centres on the project's Character (Someone in the story). Originally made \
             for: Draws a shot's frame."
        )
    );
    let mut sheets = artist.clone();
    sheets.description = "Paints sheets, e.g. Mira's. Never draws shots.".to_string();
    sheets.consumes = vec![
        KindRef {
            kind: kind("character"),
            slot: Some("sheet".to_string()),
        },
        KindRef {
            kind: kind("location"),
            slot: None,
        },
        KindRef {
            kind: kind("prop"),
            slot: None,
        },
    ];
    assert_eq!(
        repair::derived_focus(&sheets, &catalog).as_deref(),
        Some(
            "Its work centres on the project's Character's sheet (Someone in the story), \
             Location, prop. Originally made for: Paints sheets, e.g. Mira's."
        )
    );
    sheets.description = "  ".to_string();
    assert_eq!(
        repair::derived_focus(&sheets, &catalog).as_deref(),
        Some(
            "Its work centres on the project's Character's sheet (Someone in the story), \
             Location, prop."
        )
    );
    // A long description is cut, on one line.
    sheets.description = "Paints\nsheets ".repeat(60);
    let long = repair::derived_focus(&sheets, &catalog).unwrap();
    assert!(long.ends_with("...") && !long.contains('\n'), "{long}");
    // An agent with a focus keeps its own, and one over no kinds gets none.
    let mut focused = artist.clone();
    focused.focus = Some("the storyboards".to_string());
    assert_eq!(repair::derived_focus(&focused, &catalog), None);
    let mut free = artist;
    free.consumes.clear();
    assert_eq!(repair::derived_focus(&free, &catalog), None);
}

fn launch(specialist: &str, graph: Value, focus: Option<&str>) -> Launch {
    Launch {
        args: DispatchArgs {
            specialist: specialist.to_string(),
            title: "Fix the dialog".to_string(),
            task: "Fix the save dialog.".to_string(),
            constraints: Vec::new(),
            acceptance: Vec::new(),
            live_view: false,
            items: Vec::new(),
            target: None,
            new_panels: Vec::new(),
            focus: focus.map(str::to_string),
            ambiguous: false,
            animation: None,
            slot: None,
        },
        definition: SpecialistDefinition {
            id: specialist.to_string(),
            name: specialist.to_string(),
            description: String::new(),
            read_only: false,
            graph,
        },
        conversation: ConversationId("c1".to_string()),
        caller: None,
        scout: None,
        context: Vec::new(),
        allow: Vec::new(),
        filing: false,
        resolving: None,
    }
}

fn takes_focus() -> Value {
    json!({"inputs": [{"name": "focus"}, {"name": "project_map"}]})
}

fn sent<'a>(launch: &'a Launch, name: &str) -> Option<&'a str> {
    launch
        .context
        .iter()
        .find(|(input, _)| input == name)
        .map(|(_, text)| text.as_str())
}

#[test]
fn a_launch_hears_its_focus_and_the_map_as_orientation() {
    let rig = Rig::new(Vec::new()).settings(UserSettings {
        autonomy: AutonomyLevel::GuideMe,
        ..UserSettings::default()
    });
    with_story(&rig);
    let mut focused = artist();
    focused.id = "ui-coder".to_string();
    focused.focus = Some("the UI, not other parts of the system".to_string());
    rig.store.inner.save_specialist(&focused).unwrap();
    rig.store.inner.save_specialist(&artist()).unwrap();
    let unit = rig.unit();
    let service = &unit.service;

    let mut own = launch("ui-coder", takes_focus(), Some("the save dialog"));
    service.focus_input(&mut own);
    service.project_map_input(&mut own);
    let focus = sent(&own, FOCUS).unwrap();
    assert!(
        focus.starts_with(
            "Your focus: the UI, not other parts of the system\nThis task's focus: the save dialog"
        ),
        "{focus}"
    );
    assert!(focus.contains("- Guide me:"), "{focus}");
    let map = sent(&own, crate::explore::PROJECT_MAP).unwrap();
    assert!(map.starts_with(&format!("{ORIENTATION}\n\n")), "{map}");

    // An agent saved before focus existed works by its kinds, in words.
    let mut old = launch("storyboard-artist", takes_focus(), None);
    service.focus_input(&mut old);
    assert!(
        sent(&old, FOCUS)
            .unwrap()
            .starts_with("Your focus: Its work centres on the project's Character"),
    );

    // A built-in with no focus of its own, and a graph that takes no focus:
    // the planner's map comes as it is.
    let mut coder = launch("coder", takes_focus(), None);
    service.focus_input(&mut coder);
    assert!(sent(&coder, FOCUS).unwrap().starts_with(NO_FOCUS));
    let mut planner = launch(
        "panel_planner",
        json!({"inputs": [{"name": "project_map"}]}),
        None,
    );
    service.focus_input(&mut planner);
    service.project_map_input(&mut planner);
    assert_eq!(sent(&planner, FOCUS), None);
    assert!(
        !sent(&planner, crate::explore::PROJECT_MAP)
            .unwrap()
            .starts_with(ORIENTATION)
    );
}

#[test]
fn an_old_agent_whose_kinds_cannot_be_read_still_launches_without_a_focus() {
    let rig = Rig::new(Vec::new());
    rig.store.inner.save_specialist(&artist()).unwrap();
    rig.store.fail.set("load_kinds");
    let unit = rig.unit();
    let mut old = launch("storyboard-artist", takes_focus(), None);
    unit.service.focus_input(&mut old);
    assert!(sent(&old, FOCUS).unwrap().starts_with(NO_FOCUS));
}

fn record(specialist: &str) -> TaskRecord {
    TaskRecord {
        id: TaskId("task_f".to_string()),
        conversation: None,
        specialist: specialist.to_string(),
        title: "Fix the dialog".to_string(),
        instructions: "Fix the save dialog.".to_string(),
        constraints: Vec::new(),
        workdir: PathBuf::new(),
        branch: None,
        base: None,
        created_at: Utc::now(),
        status: TaskStatus::Succeeded,
        run_id: None,
        result: None,
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
    }
}

/// A panel that shows each of `paths`.
fn showing(unit: &Unit, paths: &[&str]) {
    let sources: serde_json::Map<String, Value> = paths
        .iter()
        .enumerate()
        .map(|(n, path)| (format!("f{n}"), json!({"kind": "file", "path": path})))
        .collect();
    let mut workspace = WorkspaceManifest::default();
    workspace.views.push(ViewSpec {
        id: "roadmap".to_string(),
        title: "Roadmap".to_string(),
        description: String::new(),
        doc: json!({ "sources": sources }),
        accepted: true,
        storage: Default::default(),
        error: None,
    });
    unit.rig.store.inner.save_workspace(&workspace).unwrap();
}

#[test]
fn the_floor_puts_back_what_an_agent_wrote_in_polywright_s_state() {
    let unit = Rig::new(Vec::new()).unit();
    let lander = &unit.rig.lander;
    let mut task = record("coder");
    let mut result = TaskResult::default();
    // No workspace: nothing to hold.
    unit.service.hold_floor(&mut task, &mut result);
    assert_eq!(result, TaskResult::default());

    lander.open(&task.id).unwrap();
    lander.set_changes(
        &task.id,
        vec![Landed::Modified("src/ui/dialog.rs".to_string())],
    );
    unit.service.hold_floor(&mut task, &mut result);
    assert_eq!(result, TaskResult::default(), "nothing under the floor");

    // A panel's spec binds the model, not files: a file in a panel's own
    // folder is under the floor like the rest of PolyWright's state.
    showing(
        &unit,
        &[
            ".polywright/panels/roadmap/data.json",
            ".polywright/agents/helper.toml",
        ],
    );
    lander.set_changes(
        &task.id,
        vec![
            Landed::Modified("src/ui/dialog.rs".to_string()),
            Landed::Added(".polywright/agents/helper.toml".to_string()),
            Landed::Modified(".polywright/kinds/shot.toml".to_string()),
            Landed::Modified(".polywright/panels/roadmap/data.json".to_string()),
        ],
    );
    unit.service.hold_floor(&mut task, &mut result);
    let reverts: Vec<String> = lander
        .calls()
        .into_iter()
        .filter(|call| call.starts_with("revert"))
        .collect();
    assert_eq!(
        reverts,
        [
            "revert task_f .polywright/agents/helper.toml",
            "revert task_f .polywright/kinds/shot.toml",
            "revert task_f .polywright/panels/roadmap/data.json"
        ]
    );
    let note = format!(
        "{FLOOR_NOTE} .polywright/agents/helper.toml, .polywright/kinds/shot.toml, \
         .polywright/panels/roadmap/data.json."
    );
    assert_eq!(result.notes, std::slice::from_ref(&note));
    assert_eq!(task.landing, None, "the rest lands");
    // Checking again notes nothing twice.
    unit.service.hold_floor(&mut task, &mut result);
    assert_eq!(result.notes, [note]);
}

#[test]
fn a_floor_that_cannot_hold_lands_nothing_until_it_can() {
    let unit = Rig::new(Vec::new()).unit();
    let lander = &unit.rig.lander;
    let mut task = record("coder");
    lander.open(&task.id).unwrap();
    // What changed can't be listed: the result says so elsewhere.
    lander.fail("changes");
    let mut result = TaskResult::default();
    unit.service.hold_floor(&mut task, &mut result);
    assert_eq!((result.notes.len(), &task.landing), (0, &None));
    lander.clear("changes");

    // Each path is tried, and every one that couldn't be put back is said.
    lander.set_changes(
        &task.id,
        vec![
            Landed::Added(".git/hooks/pre-push".to_string()),
            Landed::Added(".polywright/project.toml".to_string()),
        ],
    );
    lander.fail("revert");
    unit.service.hold_floor(&mut task, &mut result);
    let why = format!(
        "{UNFLOORED}: .git/hooks/pre-push (couldn't revert a test path: a test failure); \
         .polywright/project.toml (couldn't revert a test path: a test failure)."
    );
    assert_eq!(result.notes, std::slice::from_ref(&why));
    let held = task.landing.clone().unwrap();
    assert_eq!((held.floor, held.unfenced), (Some(why.clone()), None));
    task.result = Some(result);
    unit.service.settle(&mut task);
    assert!(!lander.calls().iter().any(|call| call.starts_with("land")));
    assert_eq!(task.disposition, TaskDisposition::Pending);
    let landing = task.landing.clone().unwrap();
    assert_eq!(landing.problem.as_deref(), Some(crate::land::FLOOR_HELD));
    assert_eq!(landing.details.as_deref(), Some(why.as_str()));

    // Once the paths can be put back, landing it checks the floor again,
    // and it lands.
    lander.clear("revert");
    unit.service.land_task(&mut task);
    assert_eq!(task.landing.clone().unwrap().floor, None);
    assert_eq!(task.disposition, TaskDisposition::Landed);
    let notes = task.result.clone().unwrap().notes;
    assert!(
        notes.iter().any(|note| note.starts_with(FLOOR_NOTE)),
        "{notes:?}"
    );

    // A held task whose workspace is gone says so, as any other.
    let mut gone = record("coder");
    gone.id = TaskId("task_gone".to_string());
    gone.landing = Some(TaskLanding {
        floor: Some(why),
        ..TaskLanding::default()
    });
    unit.service.land_task(&mut gone);
    let landing = gone.landing.unwrap();
    assert_eq!(landing.problem.as_deref(), Some(crate::land::NO_WORKSPACE));

    // A change through a link out of the project holds it all back too.
    let mut escaped = record("coder");
    escaped.id = TaskId("task_e".to_string());
    let workspace = lander.open(&escaped.id).unwrap();
    let outside = tempfile::tempdir().unwrap();
    link(outside.path(), &workspace.dir.join("out"));
    lander.set_changes(&escaped.id, vec![Landed::Added("out/evil.sh".to_string())]);
    let mut result = TaskResult::default();
    unit.service.hold_floor(&mut escaped, &mut result);
    let why = format!("{ESCAPED} out/evil.sh.");
    assert_eq!(result.notes, std::slice::from_ref(&why));
    assert_eq!(escaped.landing.unwrap().floor, Some(why));
}

#[test]
fn the_designer_and_the_resolver_keep_their_own_fences() {
    let unit = Rig::new(Vec::new()).unit();
    let lander = &unit.rig.lander;
    for specialist in [PANEL_DESIGNER, CONFLICT_RESOLVER] {
        let mut task = record(specialist);
        lander.open(&task.id).unwrap();
        lander.set_changes(
            &task.id,
            vec![Landed::Added(".polywright/panels/a.yaml".to_string())],
        );
        let mut result = TaskResult::default();
        unit.service.hold_floor(&mut task, &mut result);
        assert_eq!(result, TaskResult::default(), "{specialist}");
    }
    let mut resolving = record("coder");
    resolving.resolves = Some(TaskId("task_x".to_string()));
    assert!(!floored(&resolving));
    assert!(floored(&record("coder")));
}

fn changed(path: &str) -> ChangedFile {
    ChangedFile {
        path: path.to_string(),
        change: FileChange::Modified,
    }
}

#[test]
fn a_finished_task_lists_its_areas_and_what_it_did_beyond_its_focus() {
    let unit = Rig::new(Vec::new()).unit();
    unit.service.state().project_map = Some(map(&["crates", "docs"]));
    let mut result = TaskResult {
        summary: "Fixed it.\n## Beyond the focus\nThe core's save path.".to_string(),
        changed_files: vec![
            changed("crates/ui/src/dialog.rs"),
            changed("crates/core/src/save.rs"),
            changed("crates/ui/src/lib.rs"),
        ],
        ..TaskResult::default()
    };
    read_beyond(&record("coder"), &mut result);
    unit.service.mark_areas(&record("coder"), &mut result);
    assert_eq!(result.areas, ["crates/ui", "crates/core"]);
    assert_eq!(
        result.beyond_focus.as_deref(),
        Some("The core's save path.")
    );

    // No files, no areas; the designer's result is its own.
    let mut quiet = TaskResult {
        summary: "Beyond the focus: the docs.".to_string(),
        ..TaskResult::default()
    };
    read_beyond(&record("coder"), &mut quiet);
    unit.service.mark_areas(&record("coder"), &mut quiet);
    assert_eq!(
        (quiet.areas.len(), quiet.beyond_focus.as_deref()),
        (0, Some("the docs."))
    );
    let mut designed = result.clone();
    designed.areas.clear();
    designed.beyond_focus = None;
    unit.service
        .mark_areas(&record(PANEL_DESIGNER), &mut designed);
    read_beyond(&record(PANEL_DESIGNER), &mut designed);
    assert_eq!((designed.areas.len(), designed.beyond_focus), (0, None));
}

#[test]
fn the_report_to_the_project_agent_names_the_areas_and_what_went_beyond() {
    let task = record("coder");
    let result = TaskResult {
        summary: "Fixed it.".to_string(),
        areas: vec!["crates/ui".to_string(), "crates/core".to_string()],
        beyond_focus: Some("The core's save path.".to_string()),
        ..TaskResult::default()
    };
    let report = crate::task_report::task_report(&task, &result);
    assert!(
        report.contains(
            "Areas touched: crates/ui, crates/core\nBeyond the focus: The core's save path.\n"
        ),
        "{report}"
    );
}

#[test]
fn a_design_keeps_the_creator_s_focus_or_the_one_it_was_asked_with() {
    use crate::designing::chosen_focus;
    assert_eq!(
        chosen_focus(Some(" the UI "), Some("the app")).as_deref(),
        Some("the UI")
    );
    assert_eq!(
        chosen_focus(Some("  "), Some("the app")).as_deref(),
        Some("the app")
    );
    assert_eq!(chosen_focus(None, None), None);
}

#[test]
fn a_panel_never_binds_polywright_s_configuration() {
    use polywright_core::panel::PanelFile;
    let panel = |path: &str| PanelFile {
        id: "roadmap".to_string(),
        title: "Roadmap".to_string(),
        description: String::new(),
        doc: json!({"sources": {"rows": {"kind": "file", "path": path}}}),
    };
    assert!(crate::panels::bindings_fit(panel(".polywright/panels/roadmap/data.json")).is_ok());
    assert!(crate::panels::bindings_fit(panel("docs/roadmap.md")).is_ok());
    for config in [
        ".polywright/agents/coder.toml",
        ".polywright/project.toml",
        ".git/HEAD",
    ] {
        let (id, why) = crate::panels::bindings_fit(panel(config)).unwrap_err();
        assert_eq!(id, "roadmap");
        assert!(
            why.contains(&format!("{config} is PolyWright's or git's own state")),
            "{why}"
        );
    }
}

#[test]
fn a_launch_whose_items_cannot_be_handed_leaves_no_copy_behind() {
    let unit = Rig::new(Vec::new()).unit();
    let mut bad = launch("coder", takes_focus(), None);
    bad.args.items = vec!["not an item".to_string()];
    let problem = unit.service.launch_task(bad).unwrap_err();
    assert!(problem.contains("kind/id"), "{problem}");
    let calls = unit.rig.lander.calls();
    assert!(
        calls.iter().any(|call| call.starts_with("open")),
        "{calls:?}"
    );
    assert!(
        calls.iter().any(|call| call.starts_with("close")),
        "{calls:?}"
    );
    assert!(unit.rig.lander.open_workspaces().is_empty());
}

#[test]
fn a_short_name_that_cannot_be_resolved_is_under_the_floor() {
    let dir = std::env::temp_dir().join("pw-short-name-missing-dir-xyz");
    assert!(short_name("POLYWR~1"));
    assert!(short_name("GIT~12"));
    assert!(!short_name("a~b"));
    assert!(!short_name("plain"));
    // Unresolvable (no such project folder): fail closed, on Windows only.
    assert!(below_floor_in(&dir, "POLYWR~1/project.toml", true));
    assert!(!below_floor_in(&dir, "POLYWR~1/project.toml", false));
    assert!(below_floor_in(&dir, ".git/config", false));
    assert!(!below_floor_in(&dir, "src/main.rs", true));
}

#[test]
fn a_short_name_resolves_to_its_long_form() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(tmp.path().join("docs")).unwrap();
    assert_eq!(
        long_form(tmp.path(), "docs/new~1/a.md").as_deref(),
        Some("docs/new~1/a.md")
    );
    assert_eq!(long_form(tmp.path(), "docs").as_deref(), Some("docs"));
    assert!(!below_floor_in(tmp.path(), "docs/x~1/a.md", true));
}

#[cfg(unix)]
#[test]
fn a_path_that_resolves_outside_the_project_cannot_be_resolved() {
    let tmp = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), tmp.path().join("out")).unwrap();
    assert_eq!(long_form(tmp.path(), "out/x~1"), None);
    assert!(below_floor_in(tmp.path(), "out/x~1", true));
}

#[cfg(windows)]
#[test]
fn a_real_windows_short_name_is_under_the_floor() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(tmp.path().join(".polywright")).unwrap();
    std::fs::write(tmp.path().join(".polywright").join("project.toml"), "").unwrap();
    // The first short name Windows gives `.polywright` is `POLYWR~1`.
    assert!(below_floor_in(tmp.path(), "POLYWR~1/project.toml", true));
}
