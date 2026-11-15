//! The project a live run landed (run 15's hop game, kept as
//! `polywright_testkit::projects::hop_run15`), held to what the code now
//! requires of a project: every part to its contract, every panel to the
//! catalog and the project's model, and its record of setting up read
//! back through the store and carried on from.

use std::sync::Arc;

use leviath_core::mime::MimeRegistry;
use panel_spec::Catalog;
use polywright_context::item::{ItemKey, PartRef};
use polywright_context::kind::KindCatalog;
use polywright_context::{FsItems, ItemStore, Store};
use polywright_core::creation::{CreationRecord, GAP_PANELS_TASK, JOBS_TASK, PANELS_TASK};
use polywright_core::item::projected::WithCore;
use polywright_core::jobs::JobsDerived;
use polywright_core::store::{FsStateStore, StateStore};
use polywright_core::task::{TaskResult, TaskStatus};
use polywright_core::worker::{CreationProgress, CreationStep, StepState};
use polywright_testkit::projects::hop_run15;

use super::resume::{reopen, resumable, task};
use super::support::*;
use crate::data_parts::problems_of;
use crate::known_agents::KnownAgents;
use crate::panels::PANEL_DESIGNER;

/// The landed project's kinds, as the store reads them, in one catalog.
fn catalog(items: &FsItems) -> KindCatalog {
    let (catalog, problems) = KindCatalog::with_project(items.load_kinds().unwrap());
    assert_eq!(problems, Vec::new());
    catalog
}

/// Every file the run's items recorded is there as recorded (the store
/// checks a part's digest and size against its file), and holds to its
/// part's contract by the one check: the hop sprite's index places six
/// hop frames on a sheet six cells wide, as the hero kind asks.
#[test]
fn every_part_of_every_landed_item_is_as_recorded_and_holds_to_its_contract() {
    let root = hop_run15();
    let items = FsItems::new(&root);
    let catalog = catalog(&items);
    let load = |key: &ItemKey| items.load_item(key).ok().flatten();
    let registry = MimeRegistry::builtin();
    let mut parts = 0;
    for record in items.load_all_items().unwrap() {
        for part in &record.parts {
            let bytes = std::fs::read(root.join(part.path.as_str()))
                .unwrap_or_else(|error| panic!("{}: {error}", part.path));
            let detected = PartRef::detect(&part.slot, part.path.clone(), bytes, &registry);
            assert_eq!(detected, *part, "{} as recorded", part.path);
            parts += 1;
        }
        let problems = problems_of(&root, &catalog, &record, None, &load);
        assert_eq!(problems, Vec::<String>::new(), "{}", record.key());
    }
    assert!(parts >= 8, "{parts} parts");
    let hero = items
        .load_item(&ItemKey::parse("hero/hop-the-frog").unwrap())
        .unwrap()
        .unwrap();
    let sheet = hero
        .parts
        .iter()
        .find(|part| part.path.as_str().ends_with("sprite.png"))
        .unwrap();
    assert_eq!((sheet.blob.width, sheet.blob.height), (Some(192), Some(64)));
}

/// Every panel the run's designer wrote checks against the catalog and
/// the project's own model, with the agents its buttons name.
#[test]
fn every_landed_panel_checks_against_the_catalog_and_the_project_s_model() {
    let root = hop_run15();
    let state = FsStateStore::new(&root);
    let agents: Vec<String> = state
        .load_specialists()
        .unwrap()
        .into_iter()
        .map(|agent| agent.id)
        .collect();
    assert_eq!(agents.len(), 5);
    let state: Arc<dyn StateStore> = Arc::new(state);
    let store = Store::new(Arc::new(WithCore::new(state, MimeRegistry::builtin())));
    let model = KnownAgents::new(&store, agents);
    let dir = root.join(".polywright/panels");
    let mut checked = Vec::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let text = std::fs::read_to_string(&path).unwrap();
        let spec = panel_spec::yaml::parse_panel(&text).unwrap();
        let errors = panel_spec::validate::validate(&spec, &Catalog::builtin(), &model);
        // The run's designer put "Fix level map" on this panel twice, in
        // its header and on the level's form: the one thing the check
        // finds here, and what it was added to refuse.
        let said: Vec<&str> = errors.iter().map(|error| error.message.as_str()).collect();
        let twin = "this panel has two buttons that do the same thing: \"Fix level map\" and \
                    \"Fix level map\" are the same ctl.invoke with the same settings";
        match spec.panel_id.as_str() {
            "build-and-playtest" => assert_eq!(said, [twin], "{}", path.display()),
            _ => assert_eq!(errors, Vec::new(), "{}", path.display()),
        }
        checked.push(spec.panel_id);
    }
    checked.sort();
    assert_eq!(
        checked,
        [
            "beetle-enemy",
            "build-and-playtest",
            "frog-hero",
            "level-maps",
            "level-music-and-sound",
            "tileset-look",
        ]
    );
}

/// The run's record of setting up, as the store reads it.
fn landed_record() -> CreationRecord {
    FsStateStore::new(&hop_run15())
        .load_creation()
        .unwrap()
        .expect("the run's record is there")
}

/// The run's record of setting up and its jobs read back through the
/// store's own schemas: setting up finished, through its jobs, every step
/// done, and the eight jobs the deriver found.
#[test]
fn the_landed_project_s_setup_record_and_jobs_read_back() {
    let record = landed_record();
    assert!(record.finished);
    assert!(record.jobs_first);
    assert!(!record.under_way());
    assert_eq!(record.name, "Hop");
    assert_eq!(record.steps.len(), 10);
    for progress in &record.steps {
        assert_eq!(progress.state, StepState::Done, "{:?}", progress.step);
    }
    assert!(record.task(JOBS_TASK).is_some());
    let jobs = FsStateStore::new(&hop_run15())
        .load_jobs()
        .unwrap()
        .expect("the run's jobs are there");
    assert_eq!(jobs.jobs.len(), 8);
    assert!(jobs.jobs.iter().all(|job| !job.kinds.is_empty()));
}

/// The run's record, rewound to its jobs step (the steps after it and
/// their tasks forgotten) with the job deriver's task ended while
/// PolyWright was away and the run's own jobs as its result, resumes as a
/// jobs-first setup does: the jobs are kept and the panel designer starts
/// with them.
#[test]
fn the_landed_project_s_record_resumes_from_its_jobs_step_with_its_jobs() {
    let mut record = landed_record();
    let jobs = FsStateStore::new(&hop_run15())
        .load_jobs()
        .unwrap()
        .unwrap();
    let at = record
        .steps
        .iter()
        .position(|progress| progress.step == CreationStep::Jobs)
        .unwrap();
    record.steps.truncate(at);
    record.progressed(CreationProgress {
        step: CreationStep::Jobs,
        state: StepState::Running,
        detail: None,
        retries: Vec::new(),
    });
    record.tasks.remove(PANELS_TASK);
    record.tasks.remove(GAP_PANELS_TASK);
    record.panels.clear();
    record.finished = false;
    assert!(record.under_way());
    let deriver = record.task(JOBS_TASK).unwrap().clone();
    let mut ended = task(
        &deriver.0,
        "job-deriver",
        TaskStatus::Succeeded,
        Some("run-j"),
    );
    ended.conversation = Some(record.interview.clone());
    let derived = JobsDerived {
        jobs: jobs.jobs.clone(),
        notes: jobs.notes.clone(),
    };
    ended.result = Some(TaskResult {
        summary: serde_json::to_string(&derived).unwrap(),
        ..TaskResult::default()
    });
    let mut rig = resumable(&record, &[ended], Vec::new());
    rig.catalog = jobs_catalog();
    rig.catalog.specialists.push(super::designer::designer());
    let mut h = rig.start();
    let (_, steps) = reopen(&mut h);
    assert_eq!(steps.len(), at + 1);
    // Its panels had not started: they wait for the user to continue.
    super::resume::continue_paused(&mut h);
    let designer = h.task_started();
    let request = h.rig.backend.started_task(&designer);
    assert_eq!(request.specialist, PANEL_DESIGNER);
    assert!(request.context.iter().any(|(name, _)| name == "jobs"));
    let kept = h.rig.store.inner.load_jobs().unwrap().unwrap();
    assert_eq!(kept.jobs.len(), 8);
    h.stop();
}
