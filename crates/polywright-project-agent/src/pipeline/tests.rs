//! The panel designer's two runs, and its panels popping in, called on the
//! service directly.

use std::path::Path;

use chrono::Utc;
use polywright_backend::fake::FakeBackendCall;
use polywright_backend::{BackendError, StageTime};
use polywright_core::ActivityId;
use polywright_core::panel::PanelStorage;
use polywright_core::task::TaskDisposition;
use serde_json::{Value, json};

use super::*;
use crate::builder_briefs::*;
use crate::tasks::LiveTask;
use crate::tests::designer::{answer, built, put};
use crate::tests::support::{Rig, Unit};

#[test]
fn a_change_is_to_its_path_whatever_it_is() {
    for change in [
        FileChange::Added("a.md".to_string()),
        FileChange::Modified("a.md".to_string()),
        FileChange::Deleted("a.md".to_string()),
    ] {
        assert_eq!(changed_path(&change), "a.md");
    }
}

fn brief(id: &str, recipe: &str) -> PanelBrief {
    PanelBrief {
        id: id.to_string(),
        title: format!("The {id}"),
        brief: format!("Show the {id}."),
        facts: "A todo app.".to_string(),
        recipe: recipe.to_string(),
        jobs: Vec::new(),
    }
}

/// The whole brief the item `item` points its builder at, in the workspace
/// at `work`.
fn pointed_brief(work: &Path, item: &Value) -> String {
    let id = item["id"].as_str().unwrap();
    let path = format!("{BUILDER_BRIEFS_DIR}/{id}.md");
    let heading = format!("The {id} ({id})");
    assert_eq!(
        item["inputs"],
        json!({"task": format!("{heading}\n\n{}", brief_pointer(&path))}),
        "only a short pointer to copy"
    );
    std::fs::read_to_string(work.join(path)).unwrap()
}

#[test]
fn each_brief_is_written_whole_and_its_item_points_at_it() {
    let work = tempfile::tempdir().unwrap();
    let kinds = "- chapter (Chapter): story text; files go in story/{id}-{slot}.{ext}";
    let input = briefs_input(
        work.path(),
        &[
            brief("architecture", "check-runner, checklist check-runner"),
            brief("odd", ""),
        ],
        &BTreeMap::new(),
        kinds,
    );
    let items: Value = serde_json::from_str(&input).unwrap();
    assert_eq!(items[0]["id"], "architecture");
    let whole = pointed_brief(work.path(), &items[0]);
    assert!(
        whole.starts_with(&format!(
            "# Your brief\n\nThe architecture (architecture)\n\nShow the architecture.\n\n\
             # The project\n\nA todo app.\n\n# The project's kinds and agents\n\n{kinds}\n\n\
             # The recipe check-runner\n\nA starting point, not a template"
        )),
        "{whole}"
    );
    // Its recipes are in it, each once: how to make it, its params and what
    // it makes, never its whole document.
    for recipe in ["check-runner", "checklist"] {
        assert!(whole.contains(&recipe_brief(recipe)), "{recipe}: {whole}");
        assert!(!whole.contains(&recipe_guide(recipe)), "{recipe}: {whole}");
        let heading = format!("# The recipe {recipe}\n");
        assert_eq!(whole.matches(&heading).count(), 1, "{recipe}: {whole}");
    }
    assert!(whole.ends_with(&format!("\n{ALL_HERE}\n")), "{whole}");
    assert!(recipe_guide("check-runner").starts_with("check-runner: "));
    // A panel with no recipe, facts or kinds has none of their sections.
    let bare = PanelBrief {
        facts: " ".to_string(),
        ..brief("odd", "")
    };
    let input = briefs_input(work.path(), &[bare], &BTreeMap::new(), " ");
    let items: Value = serde_json::from_str(&input).unwrap();
    assert_eq!(
        pointed_brief(work.path(), &items[0]),
        format!("# Your brief\n\nThe odd (odd)\n\nShow the odd.\n\n{ALL_HERE}\n")
    );
    assert_eq!(recipe_guide("no-such-recipe"), "");
    assert_eq!(recipe_brief("no-such-recipe"), "");
    let brief = recipe_brief("log-tail");
    assert!(brief.starts_with("log-tail: "), "{brief}");
    assert!(brief.contains("\"recipe\": \"log-tail\""), "{brief}");
    assert!(
        brief.contains("\"path\":{\"description\":\"The log file followed.\""),
        "{brief}"
    );
    assert!(
        brief.contains("What it makes:\npanel log-tail \"Log\""),
        "{brief}"
    );
}

#[test]
fn a_brief_names_a_few_recipes_it_combines_and_no_more() {
    assert_eq!(
        recipe_ids("checklist, check-runner checklist,no-such-recipe  log-tail item-board"),
        vec!["checklist", "check-runner", "log-tail"]
    );
    assert_eq!(MAX_RECIPES, 3);
    assert!(recipe_ids("").is_empty());
    assert_eq!(recipe_pointer("no-such-recipe"), "");
    assert_eq!(
        recipe_pointer("checklist, log-tail"),
        "Your panel starts from `checklist` and `log-tail`: make it with \
         polywright__panel_from_recipe (its params are in the tool's answer when they don't \
         fit), then change what your brief needs with the polywright__panel_* tools. A recipe \
         is a starting point, not a template."
    );
}

#[test]
fn a_brief_that_can_t_be_written_goes_in_its_item_whole() {
    let work = tempfile::tempdir().unwrap();
    // A file where the briefs' folder goes.
    put(work.path(), BUILDER_BRIEFS_DIR, "");
    let bad = PanelBrief {
        id: "Bad Id".to_string(),
        ..brief("bad", "")
    };
    let elsewhere = tempfile::tempdir().unwrap();
    let named = briefs_input(elsewhere.path(), &[bad], &BTreeMap::new(), "");
    let named: Value = serde_json::from_str(&named).unwrap();
    assert_eq!(
        named[0]["inputs"]["task"],
        "The bad (Bad Id)\n\nShow the bad."
    );
    assert!(!elsewhere.path().join(BUILDER_BRIEFS_DIR).exists());
    let input = briefs_input(
        work.path(),
        &[brief("architecture", "check-runner"), brief("odd", "")],
        &BTreeMap::new(),
        "",
    );
    let items: Value = serde_json::from_str(&input).unwrap();
    assert_eq!(items[0]["id"], "architecture");
    assert_eq!(
        items[0]["inputs"]["task"],
        "The architecture (architecture)\n\nShow the architecture."
    );
    assert_eq!(items[0]["inputs"]["project"], "A todo app.");
    // Its recipes are named to read, never copied into the item.
    let guide = items[0]["inputs"]["recipes"].as_str().unwrap();
    assert_eq!(guide, recipe_pointer("check-runner"));
    assert!(!guide.contains("\"pipeui\""), "{guide}");
    // A panel with no recipe has no guide.
    assert_eq!(items[1]["inputs"]["recipes"], "");
}

#[test]
fn a_panel_s_file_is_named_where_it_is_kept() {
    assert_eq!(
        panel_file(PanelStorage::Committed, "roadmap"),
        ".polywright/panels/roadmap.json"
    );
    assert_eq!(
        panel_file(PanelStorage::Local, "roadmap"),
        ".polywright/local/panels/roadmap.json"
    );
}

#[test]
fn the_count_down_leaves_out_what_is_built_and_what_failed_for_good() {
    let mut building = Building::new(4, PanelStorage::Committed, Scope::default());
    assert_eq!((building.left(), building.failed()), (4, 0));
    building
        .built
        .push(("roadmap".to_string(), "Roadmap".to_string()));
    let refused = |ended: bool| Answer::Refused {
        content: "{}".to_string(),
        panel: None,
        id: "a panel".to_string(),
        why: "not a panel".to_string(),
        outside: false,
        ended,
    };
    // Still going, a refused answer may be fixed.
    building.workers.insert("run_a".to_string(), refused(false));
    assert_eq!((building.left(), building.failed()), (3, 0));
    building.workers.insert("run_a".to_string(), refused(true));
    building.workers.insert("run_b".to_string(), Answer::Built);
    assert_eq!((building.left(), building.failed()), (2, 1));
    // More failures than panels left count only what is left.
    building.planned = 1;
    assert_eq!((building.left(), building.failed()), (0, 0));
}

#[test]
fn news_adds_up() {
    let mut news = News::default();
    news.join(News {
        changed: true,
        landed: false,
    });
    news.join(News {
        changed: false,
        landed: true,
    });
    assert_eq!(
        news,
        News {
            changed: true,
            landed: true
        }
    );
}

// ── On the service ───────────────────────────────────────────────────────────

pub(crate) fn task() -> TaskId {
    TaskId("task_p".to_string())
}

pub(crate) fn record(workdir: &Path, run: Option<&str>) -> TaskRecord {
    TaskRecord {
        id: task(),
        conversation: None,
        specialist: PANEL_DESIGNER.to_string(),
        title: "Make a panel".to_string(),
        instructions: "One panel.".to_string(),
        constraints: Vec::new(),
        workdir: workdir.to_path_buf(),
        branch: Some("polywright/task_p".to_string()),
        base: Some("abc123".to_string()),
        created_at: Utc::now(),
        status: TaskStatus::Running { stage: None },
        run_id: run.map(str::to_string),
        result: None,
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
    }
}

/// Make `record`'s task live in `unit`'s service, as activity 7.
pub(crate) fn live(unit: &Unit, record: TaskRecord) {
    unit.service.state().tasks.insert(
        record.id.clone(),
        LiveTask {
            record,
            activity: ActivityId(7),
            caller: None,
            scout: None,
            filing: false,
            interactions: BTreeMap::new(),
            stopping: false,
            doing: Default::default(),
            accepts: None,
        },
    );
}

/// Track the task in `phase`.
pub(crate) fn track(unit: &Unit, phase: Phase, hold: bool) {
    unit.service.state().panel_tasks.insert(
        task(),
        PanelTask {
            phase,
            hold,
            asked: true,
        },
    );
}

/// Building `planned` panels, with room for four new ones beside the
/// existing `roadmap`.
fn building(planned: usize) -> Phase {
    let scope = Scope {
        new: 4,
        existing: ["roadmap".to_string()].into(),
        ..Scope::default()
    };
    Phase::Building(Box::new(Building::new(
        planned,
        PanelStorage::Committed,
        scope,
    )))
}

/// What the task's builder has built so far.
pub(crate) fn known(unit: &Unit) -> Building {
    match &unit.service.state().panel_tasks[&task()].phase {
        Phase::Building(building) => (**building).clone(),
        other => panic!("{other:?}"),
    }
}

/// A panel showing the file at `path`.
fn showing(path: &str) -> Value {
    json!({
        "pipeui": 1,
        "ui": {"kind": "markdown", "id": "doc"},
        "sources": {"file": {"kind": "file", "path": path}},
        "pipes": [{"from": "file.value", "to": "doc.value"}]
    })
}

/// The `PanelsBuilding` and `ActivityUpdated` events among `events`.
fn told(events: &[Event]) -> Vec<Event> {
    events
        .iter()
        .filter(|event| {
            matches!(
                event,
                Event::PanelsBuilding { .. } | Event::ActivityUpdated { .. }
            )
        })
        .cloned()
        .collect()
}

fn worker_reads(unit: &Unit) -> usize {
    let calls = unit.rig.backend.calls();
    calls
        .iter()
        .filter(|call| matches!(call, FakeBackendCall::WorkerOutputs(_)))
        .count()
}

#[test]
fn panels_land_as_they_are_built_and_their_builders_stop() {
    let unit = Rig::new(Vec::new()).with_lander().unit();
    let lander = unit.rig.fs_lander.clone().unwrap();
    let workspace = lander.open(&task()).unwrap();
    let dir = &workspace.dir;
    put(dir, "docs/architecture.md", "# Parts\n");
    put(dir, ".polywright/panels/architecture/data.json", "{}");
    put(dir, "src/stray.ts", "stray");
    live(&unit, record(dir, Some("run_build")));
    track(&unit, building(3), false);
    let broken = WorkerOutput {
        run_id: "run_x".to_string(),
        content: "not a panel".to_string(),
        running: true,
        ..built("x", "X")
    };
    let backend = &unit.rig.backend.inner;
    backend.set_worker_outputs(Ok(vec![
        answer(
            "architecture",
            "Architecture",
            showing("docs/architecture.md"),
            true,
        ),
        WorkerOutput {
            stage: "summary".to_string(),
            ..built("summary", "Summary")
        },
        broken.clone(),
        // An existing panel this run may not change.
        built("roadmap", "Roadmap v2"),
    ]));
    unit.service.pop_in(&task());
    let root = &unit.rig.project.root;
    for landed in [
        ".polywright/panels/architecture.json",
        ".polywright/panels/architecture/data.json",
        "docs/architecture.md",
    ] {
        assert!(root.join(landed).exists(), "{landed}");
    }
    assert!(
        !root.join("src/stray.ts").exists(),
        "only the panel's own files"
    );
    assert_eq!(
        stops(&unit),
        0,
        "a builder whose panel is in ends on its own"
    );
    let now = known(&unit);
    assert_eq!(
        now.accepted.keys().collect::<Vec<_>>(),
        ["run_architecture"]
    );
    let architecture = ("architecture".to_string(), "Architecture".to_string());
    assert_eq!(now.built, std::slice::from_ref(&architecture));
    assert_eq!(now.landed, std::slice::from_ref(&architecture));
    assert!(matches!(
        &now.workers["run_x"],
        Answer::Refused {
            ended: false,
            outside: false,
            ..
        }
    ));
    assert!(matches!(
        &now.workers["run_roadmap"],
        Answer::Refused {
            ended: true,
            outside: true,
            ..
        }
    ));
    let events = unit.events();
    assert!(events.iter().any(|e| matches!(e, Event::Workspace(_))));
    assert_eq!(
        told(&events),
        [
            Event::PanelsBuilding {
                task: task(),
                planned: 3,
                built: 1,
                landed: vec![architecture.clone()],
                failed: 1,
                asked: true,
            },
            Event::ActivityUpdated {
                id: ActivityId(7),
                detail: countdown(1, 3),
            },
        ]
    );

    // The broken answer's builder ends without fixing it: it is given up on,
    // and nothing is left to build. Its sibling, still going within its
    // grace, is left alone.
    backend.set_worker_outputs(Ok(vec![
        answer(
            "architecture",
            "Architecture",
            showing("docs/architecture.md"),
            true,
        ),
        WorkerOutput {
            running: false,
            ..broken
        },
        built("roadmap", "Roadmap v2"),
    ]));
    unit.service.pop_in(&task());
    let events = unit.events();
    assert!(!events.iter().any(|e| matches!(e, Event::Workspace(_))));
    assert_eq!(
        told(&events),
        [
            Event::PanelsBuilding {
                task: task(),
                planned: 3,
                built: 1,
                landed: vec![architecture],
                failed: 2,
                asked: true,
            },
            Event::ActivityUpdated {
                id: ActivityId(7),
                detail: CHECKING.to_string(),
            },
        ]
    );
    assert_eq!(stops(&unit), 0);
    // Past its grace and still going, it is stopped, once; and nothing is
    // said, for nothing changed.
    set_grace(&unit, Duration::ZERO);
    unit.service.pop_in(&task());
    assert!(told(&unit.events()).is_empty());
    assert!(
        unit.rig
            .backend
            .calls()
            .contains(&FakeBackendCall::CancelRun("run_architecture".to_string()))
    );
    unit.service.pop_in(&task());
    assert_eq!(stops(&unit), 1);
    assert!(known(&unit).accepted.is_empty());
}

/// How many workers were stopped.
fn stops(unit: &Unit) -> usize {
    let calls = unit.rig.backend.calls();
    calls
        .iter()
        .filter(|call| matches!(call, FakeBackendCall::CancelRun(_)))
        .count()
}

/// Give the task's builders `grace` after their panel is accepted.
fn set_grace(unit: &Unit, grace: Duration) {
    let mut state = unit.service.state();
    match &mut state.panel_tasks.get_mut(&task()).unwrap().phase {
        Phase::Building(building) => building.grace = grace,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_builder_whose_panel_was_accepted_is_left_to_end_on_its_own() {
    let unit = Rig::new(Vec::new()).unit();
    let dir = tempfile::tempdir().unwrap();
    live(&unit, record(dir.path(), Some("run_build")));
    track(&unit, building(1), false);
    set_grace(&unit, Duration::ZERO);
    let backend = &unit.rig.backend.inner;
    backend.set_worker_outputs(Ok(vec![answer("one", "One", showing("docs/one.md"), true)]));
    unit.service.pop_in(&task());
    assert_eq!(known(&unit).accepted.len(), 1);
    // It ends before anything stops it: it is not stopped, nor watched.
    backend.set_worker_outputs(Ok(vec![answer(
        "one",
        "One",
        showing("docs/one.md"),
        false,
    )]));
    unit.service.pop_in(&task());
    unit.service.pop_in(&task());
    assert!(known(&unit).accepted.is_empty());
    assert_eq!(stops(&unit), 0);
    assert_eq!(known(&unit).built.len(), 1);
}

#[test]
fn a_panel_is_checked_against_its_assets_as_they_will_land() {
    let unit = Rig::new(Vec::new()).with_lander().unit();
    let lander = unit.rig.fs_lander.clone().unwrap();
    // The project ignores `build/`, and the panel is called build.
    let root = unit.rig.project.root.clone();
    put(&root, ".gitignore", "build/\n");
    let workspace = lander.open(&task()).unwrap();
    let dir = &workspace.dir;
    let asset = ".polywright/panels/build/transforms/exit-to-status.js";
    put(dir, asset, "export function run() {}");
    live(&unit, record(dir, Some("run_build")));
    track(&unit, building(1), false);
    let scripted = json!({
        "pipeui": 1,
        "ui": {"kind": "text", "id": "out"},
        "transforms": {"t": {"kind": "js", "src": "transforms/exit-to-status.js"}},
    });
    unit.rig
        .backend
        .inner
        .set_worker_outputs(Ok(vec![answer("build", "Build", scripted, false)]));
    unit.service.pop_in(&task());
    assert_eq!(known(&unit).landed.len(), 1, "{:?}", known(&unit).workers);
    assert!(root.join(".polywright/panels/build.json").exists());
    assert!(root.join(asset).exists(), "its asset lands with it");
}

#[test]
fn assets_that_would_not_land_are_read_from_the_project() {
    let work = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let storage = PanelStorage::Committed;
    put(work.path(), ".polywright/panels/p/landing.js", "work");
    put(work.path(), ".polywright/panels/p/kept-out.js", "work");
    put(work.path(), ".polywright/panels/p/same.js", "same");
    put(project.path(), ".polywright/panels/p/same.js", "same");
    let landing = BTreeSet::from([
        ".polywright/panels/p/landing.js".to_string(),
        ".polywright/local/panels/p/elsewhere.js".to_string(),
    ]);
    let assets = LandingAssets::new(work.path(), project.path(), storage, "p", Some(&landing));
    assert_eq!(
        assets.landing,
        Some(BTreeSet::from(["landing.js".to_string()]))
    );
    let read = |path: &str| assets.read("p", path).map(|read| read.map(|b| b.to_vec()));
    assert_eq!(read("landing.js"), Ok(Some(b"work".to_vec())));
    assert_eq!(read("same.js"), Ok(Some(b"same".to_vec())));
    assert_eq!(read("none.js"), Ok(None));
    let refused = read("kept-out.js").unwrap_err();
    assert!(refused.to_string().contains("would not land"), "{refused}");
    // A file of a type PolyWright doesn't read, on either side, says so.
    put(project.path(), ".polywright/panels/p/theirs.bin", "x");
    put(work.path(), ".polywright/panels/p/mine.bin", "x");
    for path in ["theirs.bin", "mine.bin"] {
        let denied = read(path).unwrap_err();
        assert!(denied.to_string().contains("not a panel asset"), "{denied}");
    }
    // Not knowing what lands, it reads the workspace.
    let unknown = LandingAssets::new(work.path(), project.path(), storage, "p", None);
    assert!(matches!(unknown.read("p", "kept-out.js"), Ok(Some(_))));
}

#[test]
fn a_panel_that_cannot_land_stays_in_the_workspace() {
    let unit = Rig::new(Vec::new()).with_lander().unit();
    let lander = unit.rig.fs_lander.clone().unwrap();
    let workspace = lander.open(&task()).unwrap();
    live(&unit, record(&workspace.dir, Some("run_build")));
    track(&unit, building(4), false);
    let backend = &unit.rig.backend.inner;
    // Its file does not merge: the project made one of its own meanwhile.
    let root = unit.rig.project.root.clone();
    let mine = "{\"made\": \"by the user\"}\n";
    std::fs::create_dir_all(root.join(".polywright/panels")).unwrap();
    std::fs::write(root.join(".polywright/panels/one.json"), mine).unwrap();
    backend.set_worker_outputs(Ok(vec![built("one", "One")]));
    unit.service.pop_in(&task());
    // Its changes cannot be read.
    lander.fail.set("changes");
    backend.set_worker_outputs(Ok(vec![built("two", "Two")]));
    unit.service.pop_in(&task());
    lander.fail.clear("changes");
    // It cannot land; and its builder, still going, cannot be stopped.
    lander.fail.set("land");
    backend
        .set_worker_outputs(Ok(vec![answer(
            "three",
            "Three",
            showing("docs/x.md"),
            true,
        )]))
        .on_cancel_run(Err(BackendError::Transport("offline".to_string())));
    unit.service.pop_in(&task());
    set_grace(&unit, Duration::ZERO);
    unit.service.pop_in(&task());
    assert_eq!(stops(&unit), 1);
    let now = known(&unit);
    let ids: Vec<&str> = now.built.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(ids, ["one", "two", "three"]);
    assert!(now.landed.is_empty());
    assert_eq!(
        std::fs::read_to_string(root.join(".polywright/panels/one.json")).unwrap(),
        mine
    );
    assert!(workspace.dir.join(".polywright/panels/one.json").exists());
    let events = unit.events();
    assert!(!events.iter().any(|e| matches!(e, Event::Workspace(_))));
}

#[test]
fn nothing_is_read_for_a_task_that_is_not_building() {
    let unit = Rig::new(Vec::new()).unit();
    let dir = tempfile::tempdir().unwrap();
    // Unknown.
    unit.service.pop_in(&task());
    // Planned, not building.
    live(&unit, record(dir.path(), Some("run_build")));
    track(&unit, Phase::Planned(vec![brief("tests", "")]), false);
    unit.service.pop_in(&task());
    // Building, before Leviath names its run.
    track(&unit, building(1), false);
    unit.service
        .state()
        .tasks
        .get_mut(&task())
        .unwrap()
        .record
        .run_id = None;
    unit.service.pop_in(&task());
    assert_eq!(worker_reads(&unit), 0);
    // Building, but no longer live.
    unit.service.state().tasks.clear();
    unit.service.pop_in(&task());
    assert_eq!(worker_reads(&unit), 0);
}

#[test]
fn a_failed_read_is_kept_until_one_works() {
    let unit = Rig::new(Vec::new()).unit();
    let dir = tempfile::tempdir().unwrap();
    live(&unit, record(dir.path(), Some("run_build")));
    track(&unit, building(1), false);
    let backend = &unit.rig.backend.inner;
    backend.set_worker_outputs(Err(BackendError::Unavailable("lev is down".to_string())));
    unit.service.pop_in(&task());
    assert_eq!(
        known(&unit).unread.as_deref(),
        Some("the backend is unavailable: lev is down")
    );
    backend.set_worker_outputs(Ok(Vec::new()));
    unit.service.pop_in(&task());
    assert_eq!(known(&unit).unread, None);
    assert!(told(&unit.events()).is_empty());
}

#[test]
fn the_builder_is_read_until_it_is_done() {
    let unit = Rig::new(Vec::new()).unit();
    unit.service
        .builders_poll_ms
        .store(5, std::sync::atomic::Ordering::SeqCst);
    let dir = tempfile::tempdir().unwrap();
    live(&unit, record(dir.path(), Some("run_build")));
    track(&unit, building(1), false);
    unit.rig
        .backend
        .inner
        .set_worker_outputs(Ok(vec![built("tests", "Tests")]));
    unit.service.poll_builders(&task());
    let service = Arc::clone(&unit.service);
    polywright_testkit::wait_until("the panel", &mut || {
        let state = service.state();
        matches!(&state.panel_tasks[&task()].phase, Phase::Building(building) if building.built.len() == 1)
    });
    // Done building: the reads stop.
    track(&unit, Phase::Planning, false);
    // A read under way finishes; every read after it sees the phase, and
    // reads nothing.
    drop(unit.service.popping.lock().unwrap());
    let reads = worker_reads(&unit);
    unit.service.pop_in(&task());
    assert_eq!(worker_reads(&unit), reads);
    // The poller stops on its own: give it room to read again, which it
    // must not.
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(worker_reads(&unit), reads);
}

#[test]
fn a_builder_starts_in_a_fresh_copy_or_says_why_it_cannot() {
    let unit = Rig::new(Vec::new()).with_lander().unit();
    let lander = unit.rig.fs_lander.clone().unwrap();
    let old = lander.open(&task()).unwrap();
    live(&unit, record(&old.dir, Some("run_plan")));
    let plan = || Phase::Planned(vec![brief("tests", "")]);
    // Held, or still planning: not yet.
    track(&unit, plan(), true);
    assert_eq!(unit.service.prepare_builder(&task()), Ok(None));
    track(&unit, Phase::Planning, false);
    assert_eq!(unit.service.prepare_builder(&task()), Ok(None));
    // The planner's workspace goes, even when it cannot be removed, and a
    // new one is made.
    track(&unit, plan(), false);
    lander.fail.set("close");
    let request = unit.service.prepare_builder(&task()).unwrap().unwrap();
    assert_eq!(request.instructions, BUILD_TASK);
    assert_eq!(request.metadata["polywright.conversation"], "");
    assert_eq!(request.workdir, lander.find(&task()).unwrap().dir);
    assert!(lander.calls().contains(&"close task_p".to_string()));
    assert!(!request.context.iter().any(|(name, _)| name == "media"));
    lander.fail.clear("close");
    // A project whose kinds keep media tells its builders who makes it.
    let sprite: polywright_core::kind::KindDef = toml::from_str(
        "id = \"sprite\"\nname = \"Sprite\"\n[[parts]]\nname = \"frames\"\naccepts = [\"image/*\"]\n",
    )
    .unwrap();
    polywright_core::store::ItemStore::save_kind(&unit.rig.store.inner, &sprite).unwrap();
    track(&unit, plan(), false);
    let request = unit.service.prepare_builder(&task()).unwrap().unwrap();
    assert!(request.workdir.exists());
    assert!(request.context.iter().any(|(name, _)| name == "media"));
    // Its check weighs each panel against its brief, left in its copy.
    let left = request.workdir.join(crate::panel_check::BRIEFS_DIR);
    let left = std::fs::read_to_string(left.join("tests.md")).unwrap();
    assert_eq!(left, "Show the tests.");
    // Its builders can check their panels, in its copy, without asking.
    let server = &request.graph["mcp_servers"][0];
    let name = server["name"].as_str().unwrap();
    assert_eq!(name, crate::panel_check::SERVER);
    let tool = crate::panel_check::tool_name(name);
    assert_eq!(request.allow, crate::panel_check::check_tools(name));
    assert_eq!(server["args"][2], request.workdir.display().to_string());
    assert_eq!(request.graph["tool_permissions"][&tool], "allow");
    // A copy that cannot be made says why.
    track(&unit, plan(), false);
    lander.fail.set("open");
    let problem = unit.service.prepare_builder(&task()).unwrap_err();
    assert!(problem.contains("a test failure"), "{problem}");
    // A task that is gone: not at all.
    unit.service.state().tasks.clear();
    assert_eq!(unit.service.prepare_builder(&task()), Ok(None));
}

#[test]
fn a_cancelled_builder_is_not_read_again() {
    let unit = Rig::new(Vec::new()).unit();
    let dir = tempfile::tempdir().unwrap();
    live(&unit, record(dir.path(), Some("run_build")));
    track(&unit, building(1), false);
    unit.service
        .builder_finished(&task(), &TaskStatus::Cancelled);
    assert_eq!(worker_reads(&unit), 0);
    unit.service
        .builder_finished(&task(), &TaskStatus::Succeeded);
    assert_eq!(worker_reads(&unit), 1);
}

#[test]
fn each_stage_s_time_is_logged() {
    let unit = Rig::new(Vec::new()).unit();
    let dir = tempfile::tempdir().unwrap();
    // No run, nothing to read.
    live(&unit, record(dir.path(), None));
    unit.service.log_stage_times(&task());
    unit.events();
    live(&unit, record(dir.path(), Some("run_build")));
    let time = |wall_ms| StageTime {
        stage: "check".to_string(),
        wall_ms,
        model_ms: 30_000,
        calls: 3,
    };
    unit.rig
        .backend
        .inner
        .on_stage_times(Ok(vec![time(Some(43_000)), time(None)]))
        .on_stage_times(Err(BackendError::Unavailable("lev is down".to_string())));
    unit.service.log_stage_times(&task());
    unit.events();
    unit.service.log_stage_times(&task());
    unit.events();
    let reads = unit
        .rig
        .backend
        .calls()
        .into_iter()
        .filter(|call| *call == FakeBackendCall::StageTimes("run_build".to_string()))
        .count();
    assert_eq!(reads, 2);
    assert_eq!(secs(1_500), 1.5);
}

#[test]
fn a_fence_that_cannot_check_or_put_back_the_workspace_says_why() {
    let unit = Rig::new(Vec::new()).with_lander().unit();
    let lander = unit.rig.fs_lander.clone().unwrap();
    let workspace = lander.open(&task()).unwrap();
    put(&workspace.dir, "src/stray.ts", "stray");
    let record = record(&workspace.dir, Some("run_build"));
    lander.fail.set("changes");
    let mut gathered = Gathered::default();
    unit.service.fence(&record, &mut gathered);
    assert_eq!(
        gathered.unfenced.as_deref(),
        Some("couldn't changes workspace: a test failure")
    );
    lander.fail.clear("changes");
    lander.fail.set("revert");
    let mut gathered = Gathered::default();
    unit.service.fence(&record, &mut gathered);
    assert_eq!(
        gathered.unfenced.as_deref(),
        Some("couldn't revert workspace: a test failure")
    );
    lander.fail.clear("revert");
    let mut gathered = Gathered::default();
    unit.service.fence(&record, &mut gathered);
    assert_eq!(gathered.kept_out, ["src/stray.ts"]);
    assert!(!workspace.dir.join("src/stray.ts").exists());
}

// ── The builder's verdict ────────────────────────────────────────────────────

/// Building two panels: a new one, and the existing `roadmap`, which the
/// task names.
fn replacing() -> Phase {
    let scope = Scope {
        panels: ["roadmap".to_string()].into(),
        new: 1,
        existing: ["roadmap".to_string()].into(),
    };
    Phase::Building(Box::new(Building::new(2, PanelStorage::Committed, scope)))
}

#[test]
fn what_the_builder_s_check_rejects_never_lands() {
    let unit = Rig::new(Vec::new()).with_lander().unit();
    let lander = unit.rig.fs_lander.clone().unwrap();
    let root = unit.rig.project.root.clone();
    let old = "{\"pipeui\": 1, \"id\": \"roadmap\", \"title\": \"Roadmap\"}\n";
    put(&root, ".polywright/panels/roadmap.json", old);
    let workspace = lander.open(&task()).unwrap();
    let dir = workspace.dir.clone();
    put(&dir, ".polywright/panels/fresh/data.json", "{}");
    let record = record(&dir, Some("run_build"));
    live(&unit, record.clone());
    track(&unit, replacing(), false);
    let backend = &unit.rig.backend.inner;
    backend.set_worker_outputs(Ok(vec![
        built("fresh", "Fresh"),
        built("roadmap", "Roadmap v2"),
    ]));
    unit.service.pop_in(&task());
    // The new panel pops in; the replacement waits for the verdict.
    assert!(root.join(".polywright/panels/fresh.json").exists());
    assert!(root.join(".polywright/panels/fresh/data.json").exists());
    let roadmap = root.join(".polywright/panels/roadmap.json");
    assert_eq!(std::fs::read_to_string(&roadmap).unwrap(), old);
    let now = known(&unit);
    assert_eq!(now.built.len(), 2);
    assert_eq!(now.landed, [("fresh".to_string(), "Fresh".to_string())]);
    // The check rejected the new one.
    backend
        .on_run_region(Ok(Some("- fresh: shows the wrong file".to_string())))
        .on_run_region(Ok(None));
    let mut gathered = unit.service.gather_panels(&record, None).unwrap();
    assert_eq!(
        gathered.added,
        [("roadmap".to_string(), "Roadmap v2".to_string())]
    );
    assert_eq!(
        gathered.rejected,
        [("fresh".to_string(), "shows the wrong file".to_string())]
    );
    assert_eq!(gathered.taken_out, ["fresh"]);
    assert!(
        !root.join(".polywright/panels/fresh.json").exists(),
        "taken out"
    );
    assert!(!root.join(".polywright/panels/fresh/data.json").exists());
    assert!(
        unit.rig
            .backend
            .calls()
            .contains(&FakeBackendCall::RunRegion {
                run_id: "run_build".to_string(),
                region: crate::verdict::REPAIRS_REGION.to_string(),
            })
    );
    // The rest lands with the task: the replacement, and nothing of the
    // rejected panel.
    lander.land(&workspace, None).unwrap();
    assert!(
        std::fs::read_to_string(&roadmap)
            .unwrap()
            .contains("Roadmap v2")
    );
    assert!(!root.join(".polywright/panels/fresh.json").exists());
    let mut result = polywright_core::task::TaskResult::default();
    gathered.report(&mut result);
    assert!(
        result.summary.starts_with("Added Roadmap v2."),
        "{}",
        result.summary
    );
    assert!(
        result.summary.contains(
            "- fresh: the builder's check rejected it, so it was taken out again: shows the \
             wrong file"
        ),
        "{}",
        result.summary
    );
    gathered.taken_out.clear();
    gathered.report(&mut result);
    assert!(
        result
            .summary
            .contains("- fresh: the builder's check rejected it: shows the wrong file"),
        "{}",
        result.summary
    );
}

#[test]
fn a_rejected_panel_that_cannot_be_taken_out_says_so() {
    let unit = Rig::new(Vec::new()).with_lander().unit();
    let lander = unit.rig.fs_lander.clone().unwrap();
    // It shows a project file it changed: that one stays.
    put(&unit.rig.project.root, "docs/fresh.md", "old");
    let workspace = lander.open(&task()).unwrap();
    put(&workspace.dir, "docs/fresh.md", "new");
    let record = record(&workspace.dir, Some("run_build"));
    live(&unit, record.clone());
    track(&unit, building(1), false);
    let backend = &unit.rig.backend.inner;
    let shown = answer("fresh", "Fresh", showing("docs/fresh.md"), false);
    backend.set_worker_outputs(Ok(vec![shown]));
    unit.service.pop_in(&task());
    lander.fail.set("resolve");
    let ids = ["fresh".to_string()];
    assert!(
        unit.service
            .take_out(&record, PanelStorage::Committed, &ids)
            .is_empty()
    );
    lander.fail.clear("resolve");
    assert_eq!(
        unit.service
            .take_out(&record, PanelStorage::Committed, &ids),
        ids
    );
    let root = &unit.rig.project.root;
    assert!(!root.join(".polywright/panels/fresh.json").exists());
    assert_eq!(
        std::fs::read_to_string(root.join("docs/fresh.md")).unwrap(),
        "new"
    );
    assert!(
        unit.service
            .take_out(&record, PanelStorage::Committed, &[])
            .is_empty()
    );
    let other = TaskRecord {
        id: TaskId("task_gone".to_string()),
        ..record
    };
    assert!(
        unit.service
            .take_out(&other, PanelStorage::Committed, &ids)
            .is_empty()
    );
}

#[test]
fn the_verdict_falls_back_on_the_summary_and_counts_what_was_built_again() {
    let unit = Rig::new(Vec::new()).unit();
    let dir = tempfile::tempdir().unwrap();
    let record = record(dir.path(), Some("run_build"));
    let built = vec![
        ("board".to_string(), "Board".to_string()),
        ("chart".to_string(), "Chart".to_string()),
    ];
    let none = BTreeSet::new();
    let designed = polywright_core::task::TaskResult {
        summary: json!({
            "panels": [],
            "failed": [{"id": "chart", "why": "empty"}],
            "notes": ""
        })
        .to_string(),
        ..Default::default()
    };
    // Nothing built: nothing is read.
    assert!(unit.service.verdict(&record, &[], &none, None).is_empty());
    assert!(unit.rig.backend.calls().is_empty());
    // Sent back and built again: it stands.
    unit.rig
        .backend
        .inner
        .on_run_region(Ok(None))
        .on_run_region(Ok(Some("board: wrong\nchart: wrong".to_string())));
    let again = BTreeSet::from(["board".to_string()]);
    assert_eq!(
        unit.service.verdict(&record, &built, &again, None),
        [("chart".to_string(), "wrong".to_string())]
    );
    // The region can't be read: the summary's list stands in.
    let unit = Rig::new(Vec::new()).unit();
    unit.rig
        .backend
        .inner
        .on_run_region(Err(BackendError::Transport("offline".to_string())));
    assert_eq!(
        unit.service
            .verdict(&record, &built, &none, Some(&designed)),
        [("chart".to_string(), "empty".to_string())]
    );
    // No run to read: the same.
    let unrun = TaskRecord {
        run_id: None,
        ..record.clone()
    };
    assert_eq!(
        unit.service
            .verdict(&unrun, &built, &none, Some(&designed))
            .len(),
        1
    );
}

#[test]
fn refusals_are_told_to_the_check_and_a_panel_built_again_is_repaired() {
    let unit = Rig::new(Vec::new()).unit();
    let dir = tempfile::tempdir().unwrap();
    live(&unit, record(dir.path(), Some("run_build")));
    track(&unit, building(2), false);
    let refused = answer("board", "Board", json!({"pipeui": 1}), false);
    let backend = &unit.rig.backend.inner;
    backend.set_worker_outputs(Ok(vec![refused.clone()]));
    unit.service.pop_in(&task());
    let list = dir
        .path()
        .join(crate::verdict::CHECK_DIR)
        .join(crate::verdict::REFUSED_FILE);
    let told = std::fs::read_to_string(&list).unwrap();
    assert!(told.contains("## board"), "{told}");
    assert_eq!(known(&unit).refusals().len(), 1);
    // The repair round builds it again, from another worker.
    let repaired = WorkerOutput {
        run_id: "run_repair".to_string(),
        ..built("board", "Board")
    };
    backend.set_worker_outputs(Ok(vec![refused, repaired]));
    unit.service.pop_in(&task());
    let now = known(&unit);
    assert!(now.repaired.contains("board"));
    assert!(now.refusals().is_empty());
    let none = std::fs::read_to_string(&list).unwrap();
    assert!(
        none.contains("None:"),
        "nothing is refused any more: {none}"
    );
    // A workspace that can't be told is passed over.
    let mut refusing = Building::new(1, PanelStorage::Committed, Scope::default());
    refusing.workers.insert(
        "run_x".to_string(),
        Answer::Refused {
            content: "{}".to_string(),
            panel: None,
            id: "board".to_string(),
            why: "broken".to_string(),
            outside: false,
            ended: true,
        },
    );
    let file = dir.path().join("a-file");
    std::fs::write(&file, "").unwrap();
    unit.service.tell_check(&record(&file, None), &refusing);
    assert!(!file.join(crate::verdict::CHECK_DIR).exists());
}

// ── Rebuilding a panel the project has ──────────────────────────────────────

#[test]
fn a_builder_rebuilding_a_panel_is_given_it_as_it_is_now() {
    let state = PanelState {
        storage: PanelStorage::Committed,
        panel: "{\"pipeui\": 1, \"id\": \"roadmap\"}\n".to_string(),
        assets: BTreeMap::from([("transforms/t.js".to_string(), b"run()".to_vec())]),
    };
    let current = BTreeMap::from([("roadmap".to_string(), state.clone())]);
    let work = tempfile::tempdir().unwrap();
    let input = briefs_input(
        work.path(),
        &[brief("roadmap", ""), brief("fresh", "")],
        &current,
        "",
    );
    let items: Value = serde_json::from_str(&input).unwrap();
    let task = pointed_brief(work.path(), &items[0]);
    assert!(
        task.starts_with("# Your brief\n\nThe roadmap (roadmap)\n\nShow the roadmap.\n\n"),
        "{task}"
    );
    assert!(task.contains(BUILD_ON), "{task}");
    assert!(
        task.contains(&format!("at version {}", state.hash())),
        "{task}"
    );
    assert!(task.contains("\"id\": \"roadmap\""), "{task}");
    assert!(task.contains("transforms/t.js"), "{task}");
    assert!(!task.contains("propose_panel"), "a builder submits: {task}");
    let fresh = pointed_brief(work.path(), &items[1]);
    assert!(
        fresh.starts_with("# Your brief\n\nThe fresh (fresh)\n\nShow the fresh.\n\n# The project"),
        "{fresh}"
    );
}

#[test]
fn a_builder_named_on_an_existing_panel_starts_from_its_version() {
    let unit = Rig::new(Vec::new()).with_lander().unit();
    let lander = unit.rig.fs_lander.clone().unwrap();
    let root = unit.rig.project.root.clone();
    put(
        &root,
        ".polywright/panels/roadmap.json",
        "{\"pipeui\": 1, \"id\": \"roadmap\", \"title\": \"Roadmap\"}\n",
    );
    let old = lander.open(&task()).unwrap();
    let named = TaskRecord {
        instructions: "Change the roadmap panel.".to_string(),
        ..record(&old.dir, Some("run_plan"))
    };
    live(&unit, named);
    track(&unit, Phase::Planned(vec![brief("roadmap", "")]), false);
    let request = unit.service.prepare_builder(&task()).unwrap().unwrap();
    let base = unit.service.panel_hash("roadmap").unwrap();
    let path = format!("{BUILDER_BRIEFS_DIR}/roadmap.md");
    let whole = std::fs::read_to_string(request.workdir.join(path)).unwrap();
    assert!(whole.contains(&format!("at version {base}")), "{whole}");
    assert_eq!(
        known(&unit).bases,
        BTreeMap::from([("roadmap".to_string(), base)])
    );
}

#[test]
fn a_rebuild_lands_only_on_the_version_it_built_on() {
    let unit = Rig::new(Vec::new()).unit();
    let root = unit.rig.project.root.clone();
    for id in ["roadmap", "board"] {
        put(
            &root,
            &format!(".polywright/panels/{id}.json"),
            &format!("{{\"pipeui\": 1, \"id\": \"{id}\", \"title\": \"{id}\"}}\n"),
        );
    }
    let board = unit.service.panel_hash("board").unwrap();
    let roadmap = unit.service.panel_hash("roadmap").unwrap();
    let named = |id: &str| (id.to_string(), id.to_string());
    let mut gathered = Gathered {
        added: vec![
            named("roadmap"),
            named("chart"),
            named("board"),
            named("gone"),
        ],
        bases: BTreeMap::from([
            ("roadmap".to_string(), "00000000".to_string()),
            ("board".to_string(), board),
            ("chart".to_string(), "11111111".to_string()),
            ("gone".to_string(), "22222222".to_string()),
        ]),
        ..Gathered::default()
    };
    let already = vec![("chart".to_string(), "broken".to_string())];
    let moved = unit.service.moved_on(&gathered, &already);
    let ids: Vec<&str> = moved.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(ids, ["roadmap", "gone"]);
    assert!(
        moved[0]
            .1
            .contains(&format!("from version 00000000 to {roadmap}")),
        "{}",
        moved[0].1
    );
    gathered.bases.clear();
    assert!(unit.service.moved_on(&gathered, &[]).is_empty());
}

#[test]
fn a_builder_s_panel_comes_from_its_file_and_is_read_again_once_fixed() {
    let unit = Rig::new(Vec::new()).with_lander().unit();
    let lander = unit.rig.fs_lander.clone().unwrap();
    let workspace = lander.open(&task()).unwrap();
    let dir = &workspace.dir;
    live(&unit, record(dir, Some("run_build")));
    track(&unit, building(1), false);
    let document = json!({"pipeui": 1, "ui": {"kind": "text", "text": "Cards"}}).to_string();
    // A quote left open, which only a model mends (and none answers here):
    // refused, saying where.
    let file = ".polywright/panels/board.json";
    let broken = r#"{"pipeui": 1, "ui": {"kind": "text", "text": "Cards, "x": 1}}"#.to_string();
    put(dir, file, &broken);
    let named = WorkerOutput {
        run_id: "run_board".to_string(),
        stage: PANEL_BUILDER_STAGE.to_string(),
        content: json!({"id": "board", "title": "Board", "description": "Cards"}).to_string(),
        running: true,
    };
    let backend = &unit.rig.backend.inner;
    backend.set_worker_outputs(Ok(vec![named]));
    unit.service.pop_in(&task());
    let refused = known(&unit).refusals();
    assert_eq!(refused.len(), 1);
    assert!(refused[0].1.contains("isn't JSON"), "{refused:?}");
    assert_eq!(refused[0].2, broken, "its file, as it was");
    let copy = dir.join(crate::verdict::CHECK_DIR).join("board.json");
    assert_eq!(std::fs::read_to_string(copy).unwrap(), broken);
    // The same answer and file again: nothing new.
    assert!(!told(&unit.events()).is_empty());
    unit.service.pop_in(&task());
    assert!(told(&unit.events()).is_empty());
    // Fixed, the same answer is read again, and the panel lands.
    put(dir, file, &document);
    unit.service.pop_in(&task());
    let now = known(&unit);
    assert_eq!(now.built, [("board".to_string(), "Board".to_string())]);
    let landed = std::fs::read_to_string(unit.rig.project.root.join(file)).unwrap();
    let landed: Value = serde_json::from_str(&landed).unwrap();
    assert_eq!(
        (landed["title"].as_str(), landed["description"].as_str()),
        (Some("Board"), Some("Cards"))
    );
}
