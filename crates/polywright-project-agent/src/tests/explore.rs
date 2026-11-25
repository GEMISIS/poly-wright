//! The project explorer: a project with files is mapped before its
//! interview, the map reaches the creator, and its domains decide whether
//! version control comes up at all.

use polywright_context::testing::Seed;
use std::sync::atomic::Ordering;
use std::time::Duration;

use polywright_backend::fake::{FakeBackendCall, FakeTaskScript};
use polywright_backend::tools::{
    CHECK_ENVIRONMENT, PROPOSE_VERSION_CONTROL, ProposedKind, ProposedSlot, SUGGEST_PANEL,
    SuggestPanelArgs,
};
use polywright_backend::{
    BackendError, Interaction, InteractionAnswer, InteractionKind, TaskEvent,
};
use polywright_core::conversation::{ConversationKind, CreatorMode};
use polywright_core::kind::KindId;
use polywright_core::project_map::{self, PROJECT_MAP_FILE, ProjectMap};
use polywright_core::setup::BackendStatus;
use polywright_core::store::{FsStateStore, ItemStore};
use polywright_core::suggestion::{Found, MAX_SUGGESTIONS, Reading};
use polywright_core::task::{TaskResult, TaskStatus};
use polywright_core::{ActivityOutcome, Command, Event, MARKER_DIR, TaskId};
use polywright_testkit::projects::{film_folder, rust_workspace};
use serde_json::{Value, json};

use super::creator::start_creator;
use super::support::*;
use crate::evidence::NOT_CODE;
use crate::explore::{
    BASE_ITERATIONS, EXPLORE_FAILED, EXPLORE_TITLE, EXPLORING, ITERATIONS_PER_AREA, LOST,
    MAX_ITERATIONS, NOT_A_MAP, NOT_NEEDED, PROJECT_MAP, READ_ONLY, SCAN_FRESH, SUGGESTED,
    SUGGESTION_BLANK, TOO_LONG, explore_task, report, scale,
};

/// A graph for the explorer, enough to see it scaled.
fn explorer_graph() -> Value {
    json!({"stages": [{"name": "explore", "max_iterations": 24}, {"name": "map"}]})
}

/// What the explorer hands back for the Rust workspace.
fn workspace_report() -> Value {
    json!({
        "summary": "Gears, a Rust workspace of two crates.",
        "domains": [{"domain": "software", "evidence": ["Cargo.toml: a workspace"]}],
        "structure": [{"path": "crates", "holds": "The two crates."}],
        "workflows": [{"stage": "test", "command": "cargo test --workspace", "source": "CONTRIBUTING.md:1"}],
        "docs": [], "conventions": [], "tools": [],
        "kinds": [
            {"id": "crate", "name": "Crate", "description": "A crate.", "folder": "crates",
             "discover": "crates/*/Cargo.toml",
             "parts": [{"slot": "manifest", "glob": "Cargo.toml", "accepts": ["text/x-toml"]}]},
            {"id": "ghost", "name": "Ghost", "description": "Not there.", "folder": "ghosts",
             "discover": "ghosts/*/x.toml", "parts": []}
        ],
        "questions": ["Is gears-cli published?"]
    })
}

/// A finished explorer run with `summary` as its answer.
fn finished(summary: &str) -> TaskEvent {
    TaskEvent::Finished {
        task: TaskId::generate(),
        status: TaskStatus::Succeeded,
        result: Some(TaskResult {
            summary: summary.to_string(),
            ..TaskResult::default()
        }),
    }
}

/// A rig for a folder with no project state and no repository around it,
/// filled by `fill`, whose explorer runs `scripts`; with none, there is no
/// explorer, and the scan's map stands.
fn folder(fill: fn(&std::path::Path), scripts: Vec<FakeTaskScript>, steps: Vec<Step>) -> Rig {
    let explores = !scripts.is_empty();
    let mut rig = Rig::with(
        steps,
        scripts,
        BackendStatus::Ready {
            version: "lev 1.0".to_string(),
        },
    )
    .without_state();
    rig.vcs.repo.store(false, Ordering::SeqCst);
    fill(&rig.project.root);
    if explores {
        rig.catalog.project_explorer.graph = explorer_graph();
    }
    rig
}

#[test]
fn an_existing_project_is_explored_before_its_interview_and_the_creator_reads_the_map() {
    let asks = Interaction {
        id: "ask-1".to_string(),
        kind: InteractionKind::FreeText,
        prompt: "Which folder?".to_string(),
        options: Vec::new(),
        tool: None,
        answer_options: Vec::new(),
        call: None,
    };
    let script = FakeTaskScript::Events(vec![
        TaskEvent::NeedsInput {
            task: TaskId::generate(),
            interaction: asks,
        },
        TaskEvent::Status {
            task: TaskId::generate(),
            status: TaskStatus::Running { stage: None },
        },
        finished(&workspace_report().to_string()),
    ]);
    let rig = folder(rust_workspace, vec![script], vec![reply("I read it.")]);
    std::fs::create_dir(rig.project.root.join(MARKER_DIR)).unwrap();
    let mut h = rig.start();
    start_creator(&mut h, CreatorMode::ExistingProject);
    let first = &h.requests(1)[0];
    let map = block(first, PROJECT_MAP);
    for phrase in [
        "What it is: Gears, a Rust workspace of two crates.",
        "Domains, strongest first: software (Cargo.toml: a workspace)",
        "- crates: 6 files, 5 folders [text/x-rust 4, text/x-toml 2]: The two crates.",
        "- test: `cargo test --workspace` (CONTRIBUTING.md:1)",
        "- crate \"Crate\": discover \"crates/*/Cargo.toml\", 2 on disk;",
        "- git (version control, .git)",
        "Open questions:\n- Is gears-cli published?",
        "Read by PolyWright's explorer.",
    ] {
        assert!(map.contains(phrase), "{phrase}\n{map}");
    }
    assert!(!map.contains("ghost"), "a kind not on disk is dropped");

    // The explorer ran in the project itself, read-only, scaled to its
    // areas, with the scan and the user's setup in hand.
    let started = h.rig.backend.started();
    assert_eq!(started.len(), 1);
    let run = &started[0];
    assert_eq!(run.title, EXPLORE_TITLE);
    assert_eq!(run.workdir, h.rig.project.root);
    assert!(!run.unattended);
    assert!(
        run.instructions
            .contains("Visit every one of its 3 top-level areas")
    );
    assert!(run.instructions.contains("- crates (6 files)"));
    let names: Vec<&str> = run.context.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["prescan", "environment", "project", "autonomy"]);
    assert!(run.context[0].1.contains("Counted by PolyWright's scan"));
    assert!(run.context[1].1.contains("Installed tools"));
    assert_eq!(
        run.graph["stages"][0]["max_iterations"],
        json!(BASE_ITERATIONS + 3 * ITERATIONS_PER_AREA)
    );
    // What it asked was refused: it only reads.
    assert!(h.rig.backend.calls().contains(&FakeBackendCall::Answer {
        task: run.task.clone(),
        interaction: "ask-1".to_string(),
        answer: InteractionAnswer::Deny {
            feedback: Some(READ_ONLY.to_string()),
        },
    }));
    let all = h.all();
    assert!(all.iter().any(|event| matches!(
        event,
        Event::ActivityStarted { label, .. } if label == EXPLORING
    )));
    assert!(all.iter().any(|event| matches!(
        event,
        Event::ActivityFinished {
            outcome: ActivityOutcome::Succeeded,
            ..
        }
    )));
    // The project has its folder, so the map is kept with it.
    let kept = project_map::load(&h.rig.project.root).unwrap();
    assert!(kept.explored);
    assert!(
        h.rig
            .project
            .root
            .join(MARKER_DIR)
            .join(PROJECT_MAP_FILE)
            .is_file()
    );
}

#[test]
fn a_film_project_never_hears_about_version_control() {
    let rig = folder(
        film_folder,
        Vec::new(),
        vec![
            calls(vec![
                call("env", CHECK_ENVIRONMENT, json!({})),
                call("vc", PROPOSE_VERSION_CONTROL, json!({"reason": "History."})),
            ]),
            reply("No version control, then."),
        ],
    );
    let mut h = rig.start();
    h.send(Command::LoadSetup);
    let report = h.setup();
    assert!(!report.git_repo);
    assert!(
        !report.show_version_control,
        "a film edit lists no version control"
    );
    start_creator(&mut h, CreatorMode::ExistingProject);
    let requests = h.requests(2);
    let map = block(&requests[0], PROJECT_MAP);
    assert!(map.contains("Domains, strongest first: film"));
    assert!(map.contains("For film and video work, leave out source control"));
    assert!(map.contains("- Final Cut Pro (project file, Short Film.fcpxml)"));
    // No explorer here: the scan's map stands.
    assert!(map.contains("Counted by PolyWright's scan"));
    assert_eq!(result_of(&requests[1], "vc"), (NOT_CODE.to_string(), true));
}

#[test]
fn a_code_project_lists_version_control_without_a_repository() {
    let rig = folder(rust_workspace, Vec::new(), Vec::new());
    let mut h = rig.start();
    h.send(Command::LoadSetup);
    let report = h.setup();
    assert!(!report.git_repo);
    assert!(report.show_version_control);
}

#[test]
fn an_explorer_that_fails_leaves_the_scan_s_map() {
    let refused = FakeTaskScript::Refuse(BackendError::Rejected("bad graph".to_string()));
    let rig = folder(film_folder, vec![refused], vec![reply("I read it.")]);
    let mut h = rig.start();
    start_creator(&mut h, CreatorMode::ExistingProject);
    let first = &h.requests(1)[0];
    assert!(block(first, PROJECT_MAP).contains("Counted by PolyWright's scan"));
    let failed = h.all().into_iter().find_map(|event| match event {
        Event::ActivityFinished {
            outcome: ActivityOutcome::Failed { message },
            ..
        } => Some(message),
        _ => None,
    });
    let failed = failed.unwrap();
    assert!(failed.starts_with(EXPLORE_FAILED), "{failed}");
    assert!(failed.contains("bad graph"), "{failed}");
}

#[test]
fn an_explorer_needs_the_task_runner() {
    let mut rig = Rig::with(
        vec![reply("I read it.")],
        Vec::new(),
        BackendStatus::NotInstalled {
            hint: "install Leviath".to_string(),
        },
    )
    .without_state();
    rust_workspace(&rig.project.root);
    rig.catalog.project_explorer.graph = explorer_graph();
    let mut h = rig.start();
    start_creator(&mut h, CreatorMode::ExistingProject);
    let first = &h.requests(1)[0];
    assert!(block(first, PROJECT_MAP).contains("software"));
    assert!(h.rig.backend.started().is_empty());
}

#[test]
fn a_new_project_s_folder_with_files_is_mapped_while_the_interview_goes_on() {
    let rig = folder(film_folder, Vec::new(), vec![reply("A film, then.")]);
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "Help me finish this short.");
    let first = &h.requests(1)[0];
    assert!(block(first, PROJECT_MAP).contains("Domains, strongest first: film"));
}

#[test]
fn the_explorer_s_answer_must_be_a_map_from_a_run_that_succeeded() {
    let map = report(
        &TaskStatus::Succeeded,
        Some(TaskResult {
            summary: " {\"summary\": \"A film.\"} ".to_string(),
            ..TaskResult::default()
        }),
    )
    .unwrap();
    assert_eq!(map.summary, "A film.");
    assert_eq!(
        report(&TaskStatus::Succeeded, None),
        Err(NOT_A_MAP.to_string())
    );
    let failed = TaskStatus::Failed {
        message: "Meta is down".to_string(),
    };
    let problem = report(&failed, None).unwrap_err();
    assert!(problem.starts_with("it "), "{problem}");
    assert!(!TOO_LONG.is_empty());
}

#[test]
fn the_explorer_s_budget_grows_with_the_project_up_to_a_cap() {
    let map = |areas: usize| ProjectMap {
        structure: (0..areas)
            .map(|n| polywright_core::project_map::Area {
                path: format!("area-{n}"),
                files: n,
                ..Default::default()
            })
            .collect(),
        ..ProjectMap::default()
    };
    let mut graph = explorer_graph();
    scale(&mut graph, &map(1));
    assert_eq!(
        graph["stages"][0]["max_iterations"],
        json!(BASE_ITERATIONS + ITERATIONS_PER_AREA)
    );
    assert_eq!(graph["stages"][1].get("max_iterations"), None);
    scale(&mut graph, &map(200));
    assert_eq!(graph["stages"][0]["max_iterations"], json!(MAX_ITERATIONS));
    let task = explore_task(&map(2));
    assert!(task.contains("Visit every one of its 2 top-level areas"));
    assert!(task.contains("- area-1 (1 files)"));
}

#[test]
fn an_adopted_kind_from_the_proposal_reads_its_crates_in_place() {
    let dir = tempfile::tempdir().unwrap();
    rust_workspace(dir.path());
    std::fs::create_dir(dir.path().join(MARKER_DIR)).unwrap();
    let slot = |name: &str, accepts: &str, glob: Option<&str>| ProposedSlot {
        name: name.to_string(),
        accepts: accepts.to_string(),
        many: true,
        description: String::new(),
        contract: "code@1".to_string(),
        spec: serde_json::Map::new(),
        glob: glob.map(str::to_string),
    };
    let proposed = ProposedKind {
        id: "crate".to_string(),
        name: "Crate".to_string(),
        description: "A crate of the workspace.".to_string(),
        extends: None,
        fields: Vec::new(),
        parts: vec![
            slot("manifest", "text/x-toml", Some(" Cargo.toml ")),
            slot("source", "text/*", Some("src/**/*.rs")),
            slot("notes", "text/markdown", Some("  ")),
            slot("art", "image/*", None),
        ],
        refs: Vec::new(),
        folder: None,
        discover: Some(" crates/*/Cargo.toml ".to_string()),
    };
    let (defs, problems) = crate::starting::kind_defs(std::slice::from_ref(&proposed));
    assert_eq!(problems, Vec::<String>::new());
    let layout = defs[0].layout.clone().unwrap();
    assert_eq!(layout.folder, "crates");
    assert_eq!(layout.discover.as_deref(), Some("crates/*/Cargo.toml"));
    let globs: Vec<(&str, &str)> = layout
        .parts
        .iter()
        .map(|(slot, glob)| (slot.as_str(), glob.as_str()))
        .collect();
    assert_eq!(
        globs,
        [("manifest", "Cargo.toml"), ("source", "src/**/*.rs")]
    );
    let store = FsStateStore::new(dir.path());
    store.save_kind(&defs[0]).unwrap();
    let crates = store.load_items(&KindId::new("crate").unwrap()).unwrap();
    let ids: Vec<&str> = crates.iter().map(|item| item.id.0.as_str()).collect();
    assert_eq!(ids, ["gears-cli", "gears-core"]);
    assert_eq!(crates[1].parts.len(), 3);

    // A folder given wins; a pattern at the root is kept under the kind's id.
    let given = ProposedKind {
        folder: Some("crates/".to_string()),
        ..proposed.clone()
    };
    assert_eq!(
        crate::starting::kind_defs(&[given]).0[0]
            .layout
            .as_ref()
            .unwrap()
            .folder,
        "crates"
    );
    let rooted = ProposedKind {
        id: "edit".to_string(),
        discover: Some("*.fcpxml".to_string()),
        parts: Vec::new(),
        ..proposed.clone()
    };
    assert_eq!(
        crate::starting::kind_defs(&[rooted]).0[0]
            .layout
            .as_ref()
            .unwrap()
            .folder,
        "edit"
    );
    let plain = ProposedKind {
        discover: Some(" ".to_string()),
        folder: Some("art".to_string()),
        ..proposed
    };
    let plain = crate::starting::kind_defs(&[plain]).0;
    assert_eq!(plain[0].layout.as_ref().unwrap().discover, None);
}

#[test]
fn a_graph_that_takes_the_project_map_is_given_the_kept_one() {
    let rig = folder(film_folder, Vec::new(), Vec::new());
    let unit = rig.unit();
    let kept = ProjectMap {
        summary: "A short film.".to_string(),
        explored: true,
        ..ProjectMap::default()
    };
    unit.service.keep_project_map(kept.clone());
    // No `.polywright/` yet: kept for this session only.
    assert_eq!(project_map::load(&unit.rig.project.root), None);
    let mut definition = unit.rig.catalog.provider_scout.clone();
    definition.graph = json!({"inputs": [{"name": "task"}, {"name": PROJECT_MAP}]});
    let mut launch = crate::tasks::Launch {
        args: serde_json::from_value(json!({
            "specialist": "agent-creator", "title": "Design", "task": "Design it"
        }))
        .unwrap(),
        definition,
        conversation: polywright_core::ConversationId("conv_1".to_string()),
        caller: None,
        scout: None,
        context: Vec::new(),
        allow: Vec::new(),
        filing: false,
        resolving: None,
    };
    unit.service.project_map_input(&mut launch);
    assert_eq!(launch.context, [(PROJECT_MAP.to_string(), kept.text())]);
    let mut coder = launch.clone();
    coder.definition = unit.rig.catalog.specialists[0].clone();
    coder.context.clear();
    unit.service.project_map_input(&mut coder);
    assert!(coder.context.is_empty());
    // A map that can't be kept is warned about, and still used.
    std::fs::create_dir(unit.rig.project.root.join(MARKER_DIR)).unwrap();
    std::fs::write(
        unit.rig.project.root.join(MARKER_DIR).join("local"),
        "a file",
    )
    .unwrap();
    unit.service.keep_project_map(ProjectMap::default());
    assert_eq!(unit.service.project_map(), ProjectMap::default());
    assert!(unit.events().iter().any(|event| matches!(
        event,
        Event::Notice { text, .. } if text.starts_with("Couldn't keep the project's map")
    )));
}

/// A run of the explorer that reports once and never finishes.
fn stalled() -> FakeTaskScript {
    FakeTaskScript::Events(vec![TaskEvent::Status {
        task: TaskId::generate(),
        status: TaskStatus::Running { stage: None },
    }])
}

/// What the explorer's activity failed with, among `events`.
fn failure(events: &[Event]) -> String {
    events
        .iter()
        .find_map(|event| match event {
            Event::ActivityFinished {
                outcome: ActivityOutcome::Failed { message },
                ..
            } => Some(message.clone()),
            _ => None,
        })
        .unwrap()
}

#[test]
fn an_explorer_has_one_deadline_and_is_stopped_at_it() {
    let rig = folder(rust_workspace, vec![stalled()], Vec::new());
    let unit = rig.unit();
    let creator = unit
        .service
        .new_conversation(ConversationKind::Creator(CreatorMode::NewProject));
    unit.service.state().explore_wait = Some(Duration::from_millis(50));
    unit.service.explore(creator, false);
    let events = unit.events();
    assert!(failure(&events).ends_with(TOO_LONG), "{events:?}");
    assert!(
        unit.rig
            .backend
            .calls()
            .iter()
            .any(|call| matches!(call, FakeBackendCall::Cancel(_)))
    );
    // The scan's map stands.
    assert!(!unit.service.project_map().explored);
}

#[test]
fn an_explorer_whose_interview_closed_is_stopped() {
    let rig = folder(rust_workspace, vec![stalled()], Vec::new());
    let unit = rig.unit();
    let creator = unit
        .service
        .new_conversation(ConversationKind::Creator(CreatorMode::NewProject));
    unit.service.state().current = None;
    unit.service.explore(creator, false);
    let events = unit.events();
    assert!(failure(&events).ends_with(NOT_NEEDED), "{events:?}");
}

#[test]
fn a_folder_that_says_nothing_yet_lists_version_control_and_scans_are_reused() {
    let rig = folder(|_| {}, Vec::new(), Vec::new());
    let unit = rig.unit();
    // The rig's two files say no kind of work.
    assert!(unit.service.scanned_map().domains.is_empty());
    assert!(unit.service.shows_version_control());
    // A fresh scan is reused; a stale one is walked again.
    film_folder(&unit.rig.project.root);
    assert!(unit.service.scanned_map().domains.is_empty());
    let stale = std::time::Instant::now()
        .checked_sub(SCAN_FRESH * 2)
        .unwrap();
    let kept = unit.service.state().scanned.take().unwrap().1;
    unit.service.state().scanned = Some((stale, kept));
    assert_eq!(unit.service.scanned_map().domains[0].domain, "film");
    assert!(!unit.service.shows_version_control());
}

#[test]
fn an_explorer_the_backend_loses_track_of_is_abandoned() {
    let rig = folder(rust_workspace, vec![stalled()], Vec::new());
    rig.backend.fail.set("lose");
    let unit = rig.unit();
    let creator = unit
        .service
        .new_conversation(ConversationKind::Creator(CreatorMode::NewProject));
    unit.service.explore(creator, false);
    let events = unit.events();
    assert!(failure(&events).ends_with(LOST), "{events:?}");
    // The scan's map stands.
    assert!(!unit.service.project_map().explored);
}

/// What a look through the project found, as the service says it next.
fn found(h: &mut Harness) -> Found {
    match h.next("what was found", &|e| matches!(e, Event::Found(_))) {
        Event::Found(found) => found,
        other => unreachable!("{other:?}"),
    }
}

#[test]
fn a_look_through_a_folder_says_what_it_found_without_a_model() {
    let rig = folder(film_folder, vec![stalled()], Vec::new());
    let mut h = rig.start();
    h.send(Command::LoadSuggestions);
    let found = found(&mut h);
    assert_eq!(found.headline, "This looks like a film and video project.");
    assert_eq!(found.suggestions[0].title, "Footage library");
    assert_eq!(found.reading, Reading::NotAsked);
    // Nothing read it: no run, no turn, and nothing written.
    assert!(h.rig.backend.started().is_empty());
    assert!(h.requests(0).is_empty());
    assert!(!h.rig.project.root.join(MARKER_DIR).exists());
}

#[test]
fn looking_deeper_reads_the_project_and_says_what_it_found_again() {
    let script = FakeTaskScript::Events(vec![finished(&workspace_report().to_string())]);
    let rig = folder(rust_workspace, vec![script], Vec::new());
    let mut h = rig.start();
    h.send(Command::LookDeeper);
    let first = found(&mut h);
    assert_eq!(first.reading, Reading::Reading);
    assert_eq!(first.headline, "This looks like a software project.");
    let read = found(&mut h);
    assert_eq!(read.reading, Reading::Read);
    assert_eq!(read.headline, "Gears, a Rust workspace of two crates.");
    assert_eq!(read.suggestions[0].title, "Crate");
    // Asked again, the map the explorer read still speaks.
    h.send(Command::LoadSuggestions);
    assert_eq!(found(&mut h), read);
}

#[test]
fn a_deeper_look_that_fails_leaves_what_the_scan_found() {
    let refused = FakeTaskScript::Refuse(BackendError::Rejected("bad graph".to_string()));
    let rig = folder(film_folder, vec![refused], Vec::new());
    let mut h = rig.start();
    // With a conversation open, the explorer's run is filed under it.
    h.open();
    h.send(Command::LookDeeper);
    assert_eq!(found(&mut h).reading, Reading::Reading);
    let after = found(&mut h);
    assert_eq!(after.reading, Reading::NotAsked);
    assert_eq!(after.headline, "This looks like a film and video project.");
}

#[test]
fn an_explorer_keeps_reading_while_the_other_conversation_is_shown() {
    let mut rig = Rig::with(
        Vec::new(),
        vec![stalled()],
        BackendStatus::Ready {
            version: "lev 1.0".to_string(),
        },
    );
    rust_workspace(&rig.project.root);
    rig.catalog.project_explorer.graph = explorer_graph();
    let unit = rig.unit();
    let creator = unit
        .service
        .new_conversation(ConversationKind::Creator(CreatorMode::NewProject));
    // The project is planned in the interview, and the Project Agent's
    // conversation is the one shown.
    unit.service.planning_started(&creator, None);
    unit.service
        .show_conversation(polywright_core::plan::Side::Project);
    assert_ne!(unit.service.state().current, Some(creator.clone()));
    unit.service.state().explore_wait = Some(Duration::from_millis(50));
    unit.service.explore(creator, false);
    // Only its deadline stops it.
    let events = unit.events();
    assert!(failure(&events).ends_with(TOO_LONG), "{events:?}");
}

/// A folder nothing is put in.
fn nothing(_: &std::path::Path) {}

#[test]
fn a_panel_the_project_agent_suggests_leads_what_was_found() {
    let suggest = |id: &str, title: &str, why: &str| {
        call(id, SUGGEST_PANEL, json!({"title": title, "why": why}))
    };
    let rig = folder(
        film_folder,
        Vec::new(),
        vec![
            calls(vec![
                suggest("s1", "Shot list", "Every shot and where it stands."),
                suggest("s2", "Shot list", "The shots again."),
                suggest("s3", " ", "No title."),
            ]),
            reply("Three ideas are on screen."),
        ],
    );
    let mut h = rig.start();
    let open = h.open();
    h.say(&open, "What would help?");
    let first = found(&mut h);
    let titles: Vec<&str> = first.suggestions.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(titles[..2], ["Shot list", "Footage library"]);
    let shot_list = &first.suggestions[0];
    assert_eq!(shot_list.id, "agent/shot-list");
    assert_eq!(
        shot_list.request,
        "Add a panel for this project: Shot list. Every shot and where it stands."
    );
    assert_eq!(first.headline, "This looks like a film and video project.");
    // Suggested again, it is said again and kept once.
    assert_eq!(found(&mut h), first);
    h.turn_finished();
    // Each call is answered at once: nothing opened, nothing asked.
    let second = &h.requests(2)[1];
    assert_eq!(result_of(second, "s1"), (SUGGESTED.to_string(), false));
    assert_eq!(result_of(second, "s2"), (SUGGESTED.to_string(), false));
    assert_eq!(
        result_of(second, "s3"),
        (SUGGESTION_BLANK.to_string(), true)
    );
    // Asked for again, what was found still leads with it.
    h.send(Command::LoadSuggestions);
    assert_eq!(found(&mut h), first);
    assert!(h.rig.backend.started().is_empty());
    assert_eq!(h.count(&|e| question_of(e).is_some()), 0);
    h.stop();
}

#[test]
fn an_empty_folder_still_shows_what_the_project_agent_suggests_newest_kept() {
    let unit = folder(nothing, Vec::new(), Vec::new()).unit();
    // Its map says nothing: there is nothing in it yet.
    unit.service.state().project_map = Some(ProjectMap::default());
    for n in 0..MAX_SUGGESTIONS + 2 {
        let args = SuggestPanelArgs {
            title: format!("Panel {n}"),
            why: "It would help.".to_string(),
        };
        assert_eq!(unit.service.suggest_panel(&args), Ok(SUGGESTED.to_string()));
    }
    let blank = SuggestPanelArgs {
        title: "Panel".to_string(),
        why: String::new(),
    };
    assert_eq!(
        unit.service.suggest_panel(&blank),
        Err(SUGGESTION_BLANK.to_string())
    );
    let events = unit.events();
    let Some(Event::Found(found)) = events.last() else {
        unreachable!("{events:?}")
    };
    // Nothing was found in the folder, and the suggestions are there.
    assert!(found.headline.is_empty() && found.facts.is_empty());
    let titles: Vec<&str> = found.suggestions.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(
        titles,
        ["Panel 2", "Panel 3", "Panel 4", "Panel 5", "Panel 6"]
    );
    assert_eq!(found.suggestions.len(), MAX_SUGGESTIONS);
}
