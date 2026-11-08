//! Setting up slice first, called directly: what each step does when
//! something it needs is missing or fails.

use polywright_context::testing::Seed;
use std::path::PathBuf;

use chrono::Utc;
use polywright_core::conversation::{ConversationKind, CreatorMode};
use polywright_core::creation::{CreationRecord, JOBS_TASK, SLICE_PART};
use polywright_core::jobs::{Jobs, Seen};
use polywright_core::project_map::{DomainFinding, ProjectMap, WorkflowCommand};
use polywright_core::store::{ItemStore, StateStore};
use polywright_core::task::{TaskDisposition, TaskRecord, TaskResult, TaskStatus};
use polywright_core::worker::{CreationProgress, CreationStep, StepState};
use polywright_core::{ConversationId, Event, TaskId};
use serde_json::json;

use super::kinds::{artist, with_story};
use super::routing::{acme, mine};
use super::support::*;
use crate::slice::NO_HOME;
use crate::slice_build::{Piece, Step, Work, media_part, pieces, step};
use polywright_backend::tools::SlicePlanned;

#[test]
fn setup_graphs_pass_the_pinned_leviath_validator() {
    use leviath_runtime::spec::graph::RunGraph;
    use leviath_runtime::spec::issues::SpecPath;

    let catalog = polywright_agents::catalog();
    let panel_designer = catalog
        .specialist(polywright_agents::PANEL_DESIGNER_ID)
        .expect("the panel designer is registered")
        .clone();
    let coder = catalog
        .specialist(polywright_agents::CODER_ID)
        .expect("the coder is registered")
        .clone();
    for definition in [
        catalog.slice_planner,
        catalog.job_deriver,
        catalog.agent_creator,
        panel_designer,
        coder,
    ] {
        let graph: RunGraph = serde_json::from_value(definition.graph)
            .expect("Leviath reads the declared setup graph");
        let checked = graph.validate(&SpecPath::root().field("graph"));
        assert!(checked.is_ok(), "{}: {checked:?}", definition.id);
    }
}

fn home() -> ConversationId {
    ConversationId("conv_home".to_string())
}

/// A record set up slice first in `mode`, with `done` over and the
/// Project Agent's conversation `home`.
fn record(mode: CreatorMode, done: &[CreationStep]) -> CreationRecord {
    let mut record = CreationRecord {
        mode,
        slice_first: true,
        agent: Some(home()),
        ..CreationRecord::default()
    };
    for step in done {
        record.progressed(CreationProgress {
            step: *step,
            state: StepState::Done,
            detail: None,
        });
    }
    record
}

/// `rig`'s service, setting up as `record` says, with its conversation
/// open.
fn unit(mut rig: Rig, record: Option<CreationRecord>) -> Unit {
    rig.catalog = slice_catalog();
    let unit = rig.unit();
    if let Some(record) = record {
        unit.service.begin_record(record);
    }
    let fresh = unit.service.fresh(&home(), ConversationKind::ProjectAgent);
    unit.service.state().conversations.insert(home(), fresh);
    unit
}

/// The news of each step among `events`, in order.
fn steps(events: &[Event]) -> Vec<(CreationStep, StepState)> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::CreationProgress(progress) => Some((progress.step, progress.state.clone())),
            _ => None,
        })
        .collect()
}

/// A task of setting up that ended with `status`, answering `summary`.
fn ended(id: &str, status: TaskStatus, summary: &str) -> TaskRecord {
    TaskRecord {
        id: TaskId(id.to_string()),
        conversation: Some(home()),
        specialist: "job-deriver".to_string(),
        title: "t".to_string(),
        instructions: String::new(),
        constraints: Vec::new(),
        workdir: PathBuf::new(),
        branch: None,
        base: None,
        created_at: Utc::now(),
        status,
        run_id: None,
        result: Some(TaskResult {
            summary: summary.to_string(),
            ..TaskResult::default()
        }),
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
    }
}

#[test]
fn nothing_is_carried_on_without_a_slice_first_record_under_way() {
    let unit = unit(Rig::new(Vec::new()), None);
    unit.service.advance_setup();
    let task = ended("x", TaskStatus::Succeeded, "");
    unit.service.setup_task_ended(&task);
    unit.service.setup_part_ended(JOBS_TASK, &task);
    let mut legacy = record(CreatorMode::NewProject, &[]);
    legacy.slice_first = false;
    unit.service.begin_record(legacy);
    unit.service.advance_setup();
    unit.service.setup_part_ended(JOBS_TASK, &task);
    let mut over = record(CreatorMode::NewProject, &[]);
    over.finished = true;
    unit.service.begin_record(over);
    unit.service.advance_setup();
    // A task that plays no part is passed over.
    unit.service.setup_task_ended(&task);
    let mut homeless = record(CreatorMode::NewProject, &[]);
    homeless.agent = None;
    unit.service.begin_record(homeless);
    unit.service.advance_setup();
    let args = crate::slice::setup_args("coder", "t", String::new());
    let coder = unit.rig.catalog.specialist("coder").cloned().unwrap();
    assert_eq!(
        unit.service.launch_part("p", args, coder, Vec::new()),
        Err(NO_HOME.to_string())
    );
    assert!(steps(&unit.events()).is_empty());
}

#[test]
fn every_step_that_cannot_start_says_so_and_setting_up_still_ends() {
    let rig = Rig::new(Vec::new());
    rig.backend.fail.set("probe_down");
    let done = [CreationStep::SaveConfig, CreationStep::Scaffold];
    let unit = unit(rig, Some(record(CreatorMode::NewProject, &done)));
    unit.service.state().project_map = Some(ProjectMap {
        domains: vec![DomainFinding {
            domain: "game".to_string(),
            evidence: Vec::new(),
        }],
        ..ProjectMap::default()
    });
    unit.service.advance_setup();
    let link = &unit.link;
    let mut seen = Vec::new();
    polywright_testkit::wait_until("setting up to end", &mut || {
        seen.extend(link.drain());
        seen.iter()
            .any(|event| matches!(event, Event::CreationFinished { .. }))
    });
    let failed = |step| {
        steps(&seen)
            .into_iter()
            .any(|(known, state)| known == step && matches!(state, StepState::Failed(_)))
    };
    assert!(failed(CreationStep::SlicePlan));
    assert!(failed(CreationStep::Jobs));
    assert!(failed(CreationStep::Panels));
    assert!(steps(&seen).contains(&(CreationStep::GapReview, StepState::Skipped)));
}

#[test]
fn jobs_that_do_not_read_well_are_kept_with_what_is_wrong() {
    let rig = Rig::new(Vec::new());
    rig.store.fail.set("save_jobs");
    let mut deriving = record(CreatorMode::ExistingProject, &[]);
    deriving
        .tasks
        .insert(JOBS_TASK.to_string(), TaskId("j".to_string()));
    let unit = unit(rig, Some(deriving));
    let jobs = json!({"jobs": [
        {"id": "a", "title": "A", "frequency": "daily", "need": "panel"},
        {"id": "a", "title": "A", "frequency": "daily", "need": "agent"}
    ]});
    let task = ended("j", TaskStatus::Succeeded, &jobs.to_string());
    unit.service.setup_part_ended(JOBS_TASK, &task);
    let news = steps(&unit.events());
    assert_eq!(news[0], (CreationStep::Jobs, StepState::Done));
    let record = unit.service.creation_record().unwrap();
    let detail = record.step(CreationStep::Jobs).unwrap().detail.clone();
    assert_eq!(
        detail.as_deref(),
        Some("2 jobs, 1 need panels (Two jobs are called \"a\".)")
    );
    // Kept nowhere: saving failed, and said so.
    assert_eq!(unit.rig.store.inner.load_jobs().unwrap(), None);
}

#[test]
fn the_jobs_input_lists_the_real_items_with_their_parts() {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    rig.store.inner.save_jobs(&Jobs::default()).unwrap();
    let unit = unit(rig, None);
    let input = unit.service.jobs_input().unwrap();
    assert!(input.contains("- character/mira (parts: sheet)"), "{input}");
    unit.rig.store.fail.set("save_jobs");
    let covers = std::collections::BTreeMap::from([("p".to_string(), vec!["j".to_string()])]);
    unit.service.note_covers(&covers);
    assert_eq!(
        unit.rig.store.inner.load_jobs().unwrap(),
        Some(Jobs::default())
    );
}

#[test]
fn the_jobs_input_says_which_of_an_item_s_values_the_code_reads() {
    // Live run 6's playtest tuned a speed and a hop the code kept constants
    // of its own for: the designer is told which values the code reads.
    let rig = Rig::new(Vec::new());
    let character: polywright_core::kind::KindDef = toml::from_str(
        r#"
id = "character"
name = "Character"
[fields]
type = "object"
[fields.properties.title]
type = "string"
[fields.properties.move_speed]
type = "number"
[fields.properties.hop_strength]
type = "number"
"#,
    )
    .unwrap();
    rig.store.inner.save_kind(&character).unwrap();
    let frog = polywright_core::item::ItemRecord::new(
        polywright_core::kind::KindId::new("character").unwrap(),
        polywright_core::ItemId("frog".to_string()),
    );
    rig.store.inner.save_item(&frog).unwrap();
    rig.store.inner.save_jobs(&Jobs::default()).unwrap();
    let root = rig.project.root.clone();
    let unit = unit(rig, None);
    // The project's code reads neither yet.
    let input = unit.service.jobs_input().unwrap();
    let neither = "- character/frog (values no code reads, so tune none: hop_strength, move_speed)";
    assert!(input.ends_with(neither), "{input}");
    // Code that only names a field, as live run 7's did while parsing
    // PolyWright's records, doesn't read it.
    std::fs::write(
        root.join("player.gd"),
        "var speed = fields[\"move_speed\"]\n",
    )
    .unwrap();
    let input = unit.service.jobs_input().unwrap();
    assert!(input.ends_with(neither), "{input}");
    // Bound to a constant the code defines once, it is read.
    std::fs::write(
        root.join("player.gd"),
        "const MOVE_SPEED = 90 # polywright: character/frog.move_speed\n",
    )
    .unwrap();
    let mut bound = frog.clone();
    bound
        .constants
        .push(polywright_context::bound::ConstantBinding {
            field: "move_speed".into(),
            path: panel_spec::path::ProjectPath::new("player.gd").unwrap(),
            name: "MOVE_SPEED".into(),
        });
    unit.rig.store.inner.save_item(&bound).unwrap();
    let input = unit.service.jobs_input().unwrap();
    assert!(
        input.contains(
            "- character/frog (values the code reads: move_speed; values no code reads, so \
             tune none: hop_strength)"
        ),
        "{input}"
    );
    let unread = unit.service.subjects(None).unread;
    assert_eq!(
        unread["character"].iter().collect::<Vec<_>>(),
        ["hop_strength"]
    );
    // Kinds that can't be read tune nothing.
    unit.rig.store.fail.set("load_kinds");
    assert!(unit.service.tunable_fields().is_empty());
}

/// A plan with `items`, `code` and `media`, approved.
fn approved(plan: serde_json::Value) -> CreationRecord {
    let done = [
        CreationStep::SaveConfig,
        CreationStep::Scaffold,
        CreationStep::SlicePlan,
        CreationStep::ApproveSlice,
    ];
    let mut record = record(CreatorMode::NewProject, &done);
    record.slice = Some(plan);
    record.approved = true;
    record
}

/// How each piece went, once `record` is built as far as it can go.
fn built(unit: &Unit, record: &CreationRecord) -> Vec<(String, String)> {
    unit.service.build_slice(record);
    unit.events();
    let record = unit.service.creation_record().unwrap();
    record.slice_done.into_iter().collect()
}

#[test]
fn a_media_piece_that_landed_nothing_says_what_is_missing_in_the_slice_s_outcome() {
    let unit = Rig::new(Vec::new()).unit();
    unit.service.begin_record(approved(json!({"summary": "s"})));
    let missing = "Nothing landed: the run handed back no file, so \
                   sound/whispering-gate-theme got no audio/*.";
    let task = super::records::task(
        1,
        TaskStatus::Failed {
            message: missing.to_string(),
        },
        &[],
    );
    let part = format!("{SLICE_PART}media_0");
    unit.service.piece_ended(&part, &task);
    let record = unit.service.creation_record().unwrap();
    assert_eq!(record.slice_done[&part], format!("failed: {missing}"));
}

#[test]
fn pieces_that_cannot_be_made_say_why_and_the_rest_go_on() {
    let mut rig = Rig::new(Vec::new());
    with_story(&rig);
    rig.backend.inner.on_models(Ok(Vec::new()));
    rig.backend
        .inner
        .on_providers(Ok((vec![acme(false)], vec!["acme".to_string()])));
    rig.store.inner.save_specialist(&artist()).unwrap();
    let mut catalog_without_coder = slice_catalog();
    catalog_without_coder
        .specialists
        .retain(|known| known.id != "coder");
    rig.catalog = catalog_without_coder.clone();
    let plan = json!({
        "summary": "s",
        "items": [{"kind": "nothing", "item": "x"}],
        "code": [{"what": "c"}],
        "media": [{"item": "shot/opening", "agent": "storyboard-artist", "what": "Draw it."}]
    });
    let record = approved(plan);
    let mut unit = rig.unit();
    unit.rig.catalog = catalog_without_coder;
    unit.service.begin_record(record.clone());
    let fresh = unit.service.fresh(&home(), ConversationKind::ProjectAgent);
    unit.service.state().conversations.insert(home(), fresh);
    let mut done = built(&unit, &record);
    let record = unit.service.creation_record().unwrap();
    done.extend(built(&unit, &record));
    let found: std::collections::BTreeMap<String, String> = done.into_iter().collect();
    assert!(
        found["slice_items"].starts_with("made 0 of 1 items: "),
        "{found:?}"
    );
    assert_eq!(
        found[&format!("{SLICE_PART}code")],
        "couldn't start: there is no coder"
    );
    assert!(
        found[&format!("{SLICE_PART}media_0")].starts_with("waits for a model"),
        "{found:?}"
    );
}

/// A rig whose project keeps sounds, made by a composer agent that would
/// run on Muse Spark alone, with no model that makes audio: the live
/// setup's sound effects.
fn soundless() -> Rig {
    sounds(vec![super::kinds::muse()])
}

/// [`soundless`], with `models` set up.
fn sounds(models: Vec<polywright_core::capability::ModelInfo>) -> Rig {
    let rig = Rig::new(Vec::new());
    let sound: polywright_core::kind::KindDef = toml::from_str(
        r#"
id = "sound"
name = "Sound"
[[parts]]
name = "audio"
accepts = ["audio/*"]
"#,
    )
    .unwrap();
    rig.store.inner.save_kind(&sound).unwrap();
    rig.store
        .inner
        .save_specialist(&mine("composer", Vec::new(), false))
        .unwrap();
    rig.backend.inner.on_models(Ok(models));
    rig
}

/// Whether the composer was started on the sound effect: setting up goes
/// on to its jobs once the slice is over.
fn composed(unit: &Unit) -> bool {
    let started = unit.rig.backend.started();
    started
        .iter()
        .any(|task| task.title == "Slice: sound/imp-hit")
}

/// A slice with one sound effect for the composer to make.
fn effect_plan() -> serde_json::Value {
    json!({
        "summary": "s",
        "media": [{"item": "sound/imp-hit", "slot": "audio", "agent": "composer",
                   "what": "One-second woody thud-squeak sound effect for a bolt hitting the imp."}]
    })
}

/// What the live setup's user declined: a model for sound effects.
fn effects_need() -> polywright_core::capability::ContentNeed {
    polywright_core::capability::ContentNeed {
        mime: "audio/wav".to_string(),
        direction: polywright_core::capability::Direction::Write,
        why: String::new(),
        purpose: Some("sound_effect".to_string()),
    }
}

#[test]
fn a_slice_s_music_longer_than_every_music_model_makes_is_not_started() {
    // The slice asks for the track at the kind's 60 s; this machine saw
    // Lyria, the one music model, make 30.8 s. The piece is refused before
    // its run starts, with the finding, and nothing is spent.
    let mut limits = polywright_core::capability::limits::Limits::new();
    polywright_core::capability::limits::note_shortfall(
        &mut limits,
        "lyria-3-clip-preview",
        (60.0, 30.8),
        Utc::now(),
    );
    let rig = Rig::new(Vec::new()).settings(polywright_core::settings::UserSettings {
        limits,
        ..polywright_core::settings::UserSettings::default()
    });
    let sound: polywright_core::kind::KindDef = toml::from_str(
        r#"
id = "sound"
name = "Sound"
[[parts]]
name = "audio"
accepts = ["audio/*"]
contract = "audio@1"
spec = { seconds = 60 }
"#,
    )
    .unwrap();
    rig.store.inner.save_kind(&sound).unwrap();
    rig.store
        .inner
        .save_specialist(&mine("composer", Vec::new(), false))
        .unwrap();
    let models = vec![super::kinds::muse(), super::media_lands::lyria()];
    rig.backend.inner.on_models(Ok(models));
    let plan = json!({
        "summary": "s",
        "media": [{"item": "sound/theme", "slot": "audio", "agent": "composer",
                   "what": "Looping chiptune theme music for the pond level."}]
    });
    let record = approved(plan);
    let unit = unit(rig, Some(record.clone()));
    let done = built(&unit, &record);
    assert_eq!(done.len(), 1, "{done:?}");
    assert_eq!(done[0].0, format!("{SLICE_PART}media_0"));
    assert!(
        done[0].1.starts_with(
            "Not started, so nothing was spent: sound/theme's audio at /seconds: expected a \
             sound of at most 30.8 s"
        ),
        "{}",
        done[0].1
    );
    assert!(unit.rig.backend.started().is_empty());
}

#[test]
fn a_sound_effect_no_model_makes_is_held_at_once_when_its_request_was_declined() {
    let record = approved(effect_plan());
    let unit = unit(soundless(), Some(record.clone()));
    unit.service.snapshot().unwrap();
    unit.service.remember_declined(vec![effects_need()]);
    let done = built(&unit, &record);
    assert_eq!(
        done,
        [(
            format!("{SLICE_PART}media_0"),
            "no model makes sound effect audio yet (you declined connecting one)".to_string()
        )]
    );
    // Nothing ran, and nobody is asked again.
    assert!(!composed(&unit));
    assert!(unit.service.state().capabilities.is_empty());
}

#[test]
fn a_sound_effect_no_model_makes_waits_for_a_model_asked_for_once() {
    let record = approved(effect_plan());
    let rig = soundless();
    // The item's own words count toward what its sound is for.
    let mut hit = polywright_core::item::ItemRecord::new(
        polywright_core::kind::KindId::new("sound").unwrap(),
        polywright_core::ItemId("imp-hit".to_string()),
    );
    hit.fields.insert("name".to_string(), json!("Imp hit"));
    hit.fields.insert("loops".to_string(), json!(false));
    rig.store.inner.save_item(&hit).unwrap();
    let unit = unit(rig, Some(record.clone()));
    let done = built(&unit, &record);
    assert_eq!(
        done,
        [(
            format!("{SLICE_PART}media_0"),
            "waiting for a model".to_string()
        )]
    );
    assert!(!composed(&unit));
    // It asked for one, for sound effects; held again, it asks no more.
    let asked: Vec<_> = unit
        .service
        .state()
        .capabilities
        .values()
        .map(|open| open.needs.clone())
        .collect();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(asked[0][0].purpose.as_deref(), Some("sound_effect"));
    // The summary of setting up names the request still open.
    let made = unit.service.setup_made();
    let open = made.iter().find(|line| line.starts_with("Open requests: "));
    assert!(
        open.is_some_and(|line| line.contains("needs a model that can")),
        "{made:?}"
    );
    let again = approved(effect_plan());
    unit.service.begin_record(again.clone());
    built(&unit, &again);
    assert_eq!(unit.service.state().capabilities.len(), 1);
}

#[test]
fn a_sound_effect_its_kind_says_is_held_when_only_unfit_models_make_audio() {
    // Live run 8: the pieces said "Make hop boing clip." and the items
    // "Springy boing on jump"; only the kind said sound effect. With a
    // speech model (gpt-audio) and music models set up, both pieces ran,
    // spent, and failed.
    let mut speech = super::kinds::muse();
    speech.provider = "acme".to_string();
    speech.model = "gpt-audio".to_string();
    speech.output_types = vec!["audio/*".to_string()];
    let rig = sounds(vec![super::kinds::muse(), speech]);
    let effect: polywright_core::kind::KindDef = toml::from_str(
        r#"
id = "sound"
name = "Sound Effect"
description = "A short sound effect for a game action."
[[parts]]
name = "audio"
accepts = ["audio/*"]
description = "The short sound-effect clip."
"#,
    )
    .unwrap();
    rig.store.inner.save_kind(&effect).unwrap();
    rig.backend
        .inner
        .on_providers(Ok((vec![acme(true)], vec!["acme".to_string()])));
    let plan = json!({
        "summary": "s",
        "media": [{"item": "sound/imp-hit", "slot": "audio", "agent": "composer",
                   "what": "Make hop boing clip."}]
    });
    let record = approved(plan);
    let unit = unit(rig, Some(record.clone()));
    let done = built(&unit, &record);
    assert_eq!(
        done,
        [(
            format!("{SLICE_PART}media_0"),
            "waiting for a model".to_string()
        )]
    );
    assert!(!composed(&unit));
    let asked: Vec<_> = unit
        .service
        .state()
        .capabilities
        .values()
        .map(|open| open.needs.clone())
        .collect();
    assert_eq!(asked[0][0].purpose.as_deref(), Some("sound_effect"));
}

#[test]
fn a_sound_effect_a_model_makes_runs() {
    let mut boom = super::kinds::muse();
    boom.provider = "acme".to_string();
    boom.model = "boom-1".to_string();
    boom.output_types = vec!["audio/*".to_string()];
    let rig = sounds(vec![super::kinds::muse(), boom]);
    rig.backend
        .inner
        .on_providers(Ok((vec![acme(true)], vec!["acme".to_string()])));
    let record = approved(effect_plan());
    let unit = unit(rig, Some(record.clone()));
    unit.service.build_slice(&record);
    polywright_testkit::wait_until("the composer to start", &mut || composed(&unit));
}

#[test]
fn a_media_piece_whose_agent_can_t_be_readied_or_started_says_why() {
    let rig = Rig::new(Vec::new());
    rig.backend
        .inner
        .on_models(Err(polywright_backend::BackendError::Unavailable(
            "down".to_string(),
        )));
    rig.store.inner.save_specialist(&artist()).unwrap();
    rig.store
        .inner
        .save_specialist(&mine("plain", Vec::new(), false))
        .unwrap();
    with_story(&rig);
    let plan = json!({
        "summary": "s",
        "media": [
            {"item": "shot/opening", "agent": "storyboard-artist", "what": "Draw it."},
            {"item": "shot/opening", "agent": "plain", "what": "Note it."}
        ],
        "code": [{"what": "c"}]
    });
    let record = approved(plan);
    let unit = unit(rig, Some(record.clone()));
    unit.rig.backend.fail.set("probe_down");
    let done: std::collections::BTreeMap<String, String> =
        built(&unit, &record).into_iter().collect();
    assert!(
        done["slice_media_0"].starts_with("couldn't start: "),
        "{done:?}"
    );
    assert!(
        done["slice_media_1"].starts_with("couldn't start: "),
        "{done:?}"
    );
    assert!(
        done["slice_code"].starts_with("couldn't start: "),
        "{done:?}"
    );
}

#[test]
fn a_slice_never_approved_is_skipped_and_the_smoke_run_uses_the_map() {
    let unit = unit(Rig::new(Vec::new()), None);
    let mut record = approved(json!({"summary": "s"}));
    record.approved = false;
    unit.service.begin_record(record.clone());
    unit.service.build_slice(&record);
    assert!(steps(&unit.events()).contains(&(CreationStep::SliceBuild, StepState::Skipped)));
    unit.service.state().project_map = Some(ProjectMap {
        workflows: vec![WorkflowCommand {
            stage: "test".to_string(),
            command: "npm test".to_string(),
            source: "package.json".to_string(),
        }],
        ..ProjectMap::default()
    });
    let plan = polywright_backend::tools::SlicePlanned::default();
    assert_eq!(unit.service.smoke_commands(&plan), ["npm test"]);
}

#[test]
fn the_slice_s_words_name_the_files_its_tasks_changed() {
    let unit = unit(Rig::new(Vec::new()), None);
    let mut record = approved(json!({"summary": "One level."}));
    let part = format!("{SLICE_PART}code");
    record.tasks.insert(part.clone(), TaskId("c".to_string()));
    record
        .tasks
        .insert(JOBS_TASK.to_string(), TaskId("j".to_string()));
    record.slice_done.insert(part, "done".to_string());
    let mut task = ended("c", TaskStatus::Succeeded, "");
    task.result.as_mut().unwrap().changed_files = vec![polywright_core::task::ChangedFile {
        path: "src/level.js".to_string(),
        change: polywright_core::task::FileChange::Added,
    }];
    unit.rig.store.inner.save_task(&task).unwrap();
    let words = unit.service.slice_words(&record);
    assert!(
        words.ends_with("Files its tasks made or changed:\n- src/level.js"),
        "{words}"
    );
}

#[test]
fn updating_the_panels_says_why_when_it_can_t() {
    let rig = Rig::new(Vec::new());
    let unit = unit(rig, None);
    // Nobody to ask: no conversation is open.
    unit.rig.store.inner.save_jobs(&Jobs::default()).unwrap();
    unit.rig
        .store
        .inner
        .save_specialist(&mine("sfx", Vec::new(), false))
        .unwrap();
    unit.service.offer_panel_update();
    // Asked where it isn't the Project Agent's conversation.
    let creator = ConversationId("conv_creator".to_string());
    let interview = unit
        .service
        .fresh(&creator, ConversationKind::Creator(CreatorMode::NewProject));
    unit.service
        .state()
        .conversations
        .insert(creator.clone(), interview);
    unit.service.state().current = Some(creator);
    unit.service.offer_panel_update();
    assert!(unit.service.panel_offer.lock().unwrap().asked.is_none());
    // A refresh whose answer isn't jobs, or whose designer can't start.
    unit.service
        .jobs_refreshed(&ended("r", TaskStatus::Succeeded, "no"));
    unit.rig.store.fail.set("save_jobs");
    let jobs = json!({"jobs": [{"id": "a", "title": "A", "frequency": "daily", "need": "panel"}]});
    unit.service
        .jobs_refreshed(&ended("r", TaskStatus::Succeeded, &jobs.to_string()));
    // Its designer's end, with nothing uncovered, says nothing.
    let designer = TaskId("d".to_string());
    unit.service.panel_offer.lock().unwrap().designer = Some(designer.clone());
    let mut finished = ended("d", TaskStatus::Succeeded, "");
    finished.id = designer;
    unit.rig.store.fail.clear("save_jobs");
    unit.rig.store.inner.save_jobs(&Jobs::default()).unwrap();
    unit.rig.store.inner.remove_specialist("sfx").unwrap();
    unit.service.refresh_finished(&finished);
    let notices: Vec<String> = unit
        .events()
        .into_iter()
        .filter_map(|event| match event {
            Event::Notice { text, .. } => Some(text),
            _ => None,
        })
        .collect();
    assert!(
        notices
            .iter()
            .any(|text| text.contains("didn't hand back the project's jobs")),
        "{notices:?}"
    );
    assert!(
        notices
            .iter()
            .any(|text| text.starts_with("The panels couldn't be updated: ")),
        "{notices:?}"
    );
    let _ = Seen::default();
}

#[test]
fn a_panel_update_that_can_t_start_or_be_kept_says_so() {
    let rig = Rig::new(Vec::new());
    rig.backend.fail.set("probe_down");
    rig.store.fail.set("save_jobs");
    let unit = unit(rig, None);
    let question = crate::gaps::offer_question(&["the agent sfx".to_string()]);
    unit.service.panel_offer_answered(
        &home(),
        &question,
        &polywright_core::conversation::Answer::Option(0),
        "Update the panels",
    );
    let warned = unit.events().into_iter().any(|event| {
        matches!(event, Event::Notice { text, .. } if text.starts_with("The panels couldn't be updated"))
    });
    assert!(warned);
}

fn media_plan() -> serde_json::Value {
    json!({
        "summary": "s",
        "media": [{"item": "shot/opening", "agent": "storyboard-artist", "what": "Draw it."}]
    })
}

#[test]
fn media_waits_while_its_agent_is_being_designed_then_starts() {
    let rig = Rig::new(Vec::new());
    rig.store.inner.save_specialist(&artist()).unwrap();
    with_story(&rig);
    let record = approved(media_plan());
    let unit = unit(rig, Some(record.clone()));
    let agent: polywright_backend::tools::ProposedAgent = serde_json::from_value(json!({
        "id": "storyboard-artist", "name": "Storyboard artist", "purpose": "p", "why": "w"
    }))
    .unwrap();
    unit.service
        .state()
        .starting_agents
        .insert(agent.id.clone(), agent);
    assert!(built(&unit, &record).is_empty());

    unit.service.state().starting_agents.clear();
    let started = built(&unit, &record);
    assert_eq!(started.len(), 1, "{started:?}");
    assert_eq!(started[0].0, format!("{SLICE_PART}media_0"));
}

#[test]
fn media_whose_agent_failed_to_be_designed_says_no_agent() {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    let record = approved(media_plan());
    let unit = unit(rig, Some(record.clone()));
    unit.service.state().failed_agents.insert(
        "storyboard-artist".to_string(),
        ("Storyboard artist".to_string(), "no model".to_string()),
    );
    let done = built(&unit, &record);
    assert_eq!(
        done[0].1,
        "no agent: the Storyboard artist agent couldn't be set up: no model"
    );
}

#[test]
fn a_held_piece_is_not_started_and_the_rest_are() {
    let plan: SlicePlanned = serde_json::from_value(json!({
        "summary": "s",
        "code": [{"what": "c"}],
        "media": [
            {"item": "a/b", "agent": "x", "what": "w"},
            {"item": "a/c", "agent": "y", "what": "w"}
        ]
    }))
    .unwrap();
    let all = pieces(&plan, false);
    let mut record = CreationRecord::default();
    let held = |piece: &Piece| piece.work == Work::Media(0);
    let started = |record: &CreationRecord| match step(&all, record, &held) {
        Step::Start(start) => start.iter().map(|piece| piece.work).collect::<Vec<_>>(),
        _ => Vec::new(),
    };
    assert_eq!(started(&record), vec![Work::Media(1)]);
    assert_eq!(step(&all, &record, &|_: &Piece| true), Step::Wait);
    // The code loads what the media landed: it waits for all of it.
    for at in 0..2 {
        let part = format!("{SLICE_PART}media_{at}");
        record.slice_done.insert(part, "done".to_string());
    }
    assert_eq!(started(&record), vec![Work::Code]);
}

#[test]
fn the_code_task_is_told_where_the_parts_no_agent_makes_go() {
    // A level whose background the scenery artist draws, and whose tile
    // map no media agent makes: the coder is told the map's exact path,
    // so the map it writes lands on the level.
    let rig = Rig::new(Vec::new());
    let level: polywright_core::kind::KindDef = toml::from_str(
        r#"
id = "level"
name = "Level"
[[parts]]
name = "tilemap"
accepts = ["application/json"]
[[parts]]
name = "notes"
accepts = ["text/*"]
[[parts]]
name = "tileset"
accepts = ["image/*"]
[[parts]]
name = "background"
accepts = ["image/*"]
many = true
[layout]
folder = "levels"
"#,
    )
    .unwrap();
    rig.store.inner.save_kind(&level).unwrap();
    let record = approved(json!({
        "summary": "s",
        "items": [
            {"kind": "level", "item": "forest"},
            {"kind": "nothing", "item": "x"}
        ],
        "media": [{"item": "level/forest", "slot": "background",
                   "agent": "scenery-artist", "what": "A forest."}],
        "code": [{"what": "Load the level."}]
    }));
    let unit = unit(rig, Some(record.clone()));
    let plan: SlicePlanned = serde_json::from_value(record.slice.clone().unwrap()).unwrap();
    assert_eq!(
        unit.service.laid_out_parts(&plan),
        ["- level/forest's tilemap: levels/forest-tilemap.json"]
    );
    built(&unit, &record);
    let backend = &unit.rig.backend;
    polywright_testkit::wait_until("the coder to start", &mut || !backend.started().is_empty());
    let code = backend.started()[0].clone();
    assert_eq!(code.title, "Slice: code");
    let told = format!(
        "{}\n- level/forest's tilemap: levels/forest-tilemap.json",
        crate::slice_build::LAID_OUT
    );
    assert!(code.instructions.contains(&told), "{}", code.instructions);
    // Once the level holds a map, the coder isn't told it again.
    let mut forest = polywright_core::item::ItemRecord::new(
        polywright_core::kind::KindId::new("level").unwrap(),
        polywright_core::ItemId("forest".to_string()),
    );
    forest.parts.push(super::kinds::part(
        "tilemap",
        "levels/forest-tilemap.json",
        "application/json",
        b"{}",
    ));
    unit.service.store.save_item(&forest).unwrap();
    assert!(unit.service.laid_out_parts(&plan).is_empty());
}

#[test]
fn slice_media_draws_each_state_with_the_frames_its_spec_declares() {
    // Live run 15: a cheap slice drew 4 of a hop's 6 declared frames, and
    // the sprite's contract then held it unplayable.
    let rig = Rig::new(Vec::new());
    let bat: polywright_core::kind::KindDef = toml::from_str(
        r#"
id = "bat"
name = "Bat"
[[parts]]
name = "sprite"
accepts = ["image/*"]
contract = "sprite_animation@1"
[parts.spec]
frame_size = "4x4"
states = [{ name = "flap", frames = 8 }]
"#,
    )
    .unwrap();
    rig.store.inner.save_kind(&bat).unwrap();
    rig.store
        .inner
        .save_specialist(&super::animation::animator("bat"))
        .unwrap();
    rig.backend
        .inner
        .on_models(Ok(vec![super::kinds::muse(), super::kinds::brush()]));
    let record = approved(json!({
        "summary": "s",
        "media": [{"item": "bat/cave", "slot": "sprite", "agent": "bat-animator",
                   "what": "A bat flapping."}]
    }));
    let unit = unit(rig, Some(record.clone()));
    built(&unit, &record);
    let started = unit.rig.backend.wait_started(1)[0].clone();
    let brief = started
        .context
        .iter()
        .find(|(name, _)| name == "animation")
        .map(|(_, text)| text.clone())
        .unwrap_or_default();
    assert!(brief.contains("State flap: frames 1-8 of 8."), "{brief}");
}

#[test]
fn slice_media_draws_the_states_its_item_asks_for_not_every_state_of_its_kind() {
    // Live run 6: one character kind declares idle, hop and walk for the
    // frog and the beetle alike; the beetle asked for its walk and got an
    // idle and a hop, the frog asked for idle and hop and got a walk. Live
    // run 7: read from its words, "hit feedback done in code" drew a hit.
    // The plan lists them.
    let rig = Rig::new(Vec::new());
    let bat: polywright_core::kind::KindDef = toml::from_str(
        r#"
id = "bat"
name = "Bat"
[[parts]]
name = "sprite"
accepts = ["image/*"]
contract = "sprite_animation@1"
[parts.spec]
frame_size = "4x4"
states = [{ name = "flap", frames = 2 }, { name = "perch", frames = 2 }, { name = "dive", frames = 2 }]
"#,
    )
    .unwrap();
    rig.store.inner.save_kind(&bat).unwrap();
    rig.store
        .inner
        .save_specialist(&super::animation::animator("bat"))
        .unwrap();
    rig.backend
        .inner
        .on_models(Ok(vec![super::kinds::muse(), super::kinds::brush()]));
    let record = approved(json!({
        "summary": "s",
        "media": [{"item": "bat/cave", "slot": "sprite", "agent": "bat-animator",
                   "what": "A bat sheet with 2 dive and 2 flap frames; perch done in code.",
                   "states": ["flap", "dive"]}]
    }));
    let unit = unit(rig, Some(record.clone()));
    built(&unit, &record);
    let started = unit.rig.backend.wait_started(1)[0].clone();
    let brief = started
        .context
        .iter()
        .find(|(name, _)| name == "animation")
        .map(|(_, text)| text.clone())
        .unwrap_or_default();
    assert!(brief.contains("State flap: frames 1-2 of 2."), "{brief}");
    assert!(brief.contains("State dive: frames 1-2 of 2."), "{brief}");
    assert!(!brief.contains("perch"), "{brief}");
}

#[test]
fn a_live_view_waiting_for_the_slice_is_one_more_goal_of_its_code_task() {
    let mut record = approved(json!({"summary": "s", "code": [{"what": "the game loop"}]}));
    record.live_view = Some("the game, playable".to_string());
    let unit = unit(Rig::new(Vec::new()), Some(record.clone()));
    // The scaffold landed: the client's own coder would change the same
    // files as the slice's, so it waits.
    unit.service.start_live_view(&home());
    assert!(unit.rig.backend.started().is_empty());
    built(&unit, &record);
    let backend = &unit.rig.backend;
    polywright_testkit::wait_until("the slice's coder to start", &mut || {
        !backend.started().is_empty()
    });
    let started = backend.started();
    assert_eq!(started.len(), 1, "one coder, not two");
    let code = &started[0];
    assert_eq!(code.title, "Slice: code");
    let goal = "Last, the live view: The user approved a live view of this project's app";
    assert!(code.instructions.contains(goal), "{}", code.instructions);
    let protocol = |(name, _): &(String, String)| name == "live_view_protocol";
    assert!(code.context.iter().any(protocol));
    let check = |line: &String| line.starts_with("`surface-test");
    assert!(code.acceptance.iter().any(check));
    assert_eq!(unit.service.creation_record().unwrap().live_view, None);
}

#[test]
fn a_live_view_waiting_for_a_slice_without_code_starts_once_it_is_built() {
    let mut record = approved(json!({"summary": "s"}));
    record.live_view = Some("the game, playable".to_string());
    let unit = unit(Rig::new(Vec::new()), Some(record.clone()));
    unit.service.start_live_view(&home());
    assert!(unit.rig.backend.started().is_empty());
    unit.service.build_slice(&record);
    // Setting up carries on to its jobs beside it.
    let client = || {
        let started = unit.rig.backend.started();
        let titles = started.iter().map(|task| task.title.as_str());
        titles
            .filter(|title| *title == "Add the live view client")
            .count()
    };
    polywright_testkit::wait_until("the client's coder to start", &mut || client() > 0);
    assert_eq!(client(), 1);
    assert_eq!(unit.service.creation_record().unwrap().live_view, None);
}

#[test]
fn a_slice_without_code_is_wired_then_smoke_run_and_neither_takes_the_live_view() {
    let mut record = approved(json!({"summary": "s", "wire": "load the level"}));
    record.live_view = Some("the game, playable".to_string());
    let unit = unit(Rig::new(Vec::new()), Some(record.clone()));
    unit.service.state().project_map = Some(ProjectMap {
        workflows: vec![WorkflowCommand {
            stage: "test".to_string(),
            command: "npm test".to_string(),
            source: "package.json".to_string(),
        }],
        ..ProjectMap::default()
    });
    unit.service.build_slice(&record);
    record
        .slice_done
        .insert(format!("{SLICE_PART}wire"), "done".to_string());
    unit.service.build_slice(&record);
    let backend = &unit.rig.backend;
    polywright_testkit::wait_until("both to start", &mut || backend.started().len() == 2);
    let started = backend.started();
    // Each starts on its own, so in either order.
    let mut titles: Vec<&str> = started.iter().map(|task| task.title.as_str()).collect();
    titles.sort_unstable();
    assert_eq!(titles, ["Slice: smoke run", "Slice: wire it up"]);
    let record = unit.service.creation_record().unwrap();
    assert_eq!(record.live_view.as_deref(), Some("the game, playable"));
}

#[test]
fn media_two_pieces_landed_in_one_slot_is_said_once_and_a_failed_piece_is_held() {
    // The far and mid layers both landed in the opening's boards; the
    // mira sheet's piece failed, though mira holds a sheet of her own.
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    let mut opening = rig
        .store
        .inner
        .load_item(&super::kinds::key("shot/opening"))
        .unwrap()
        .unwrap();
    for path in [
        "art/shots/opening-boards.png",
        "art/shots/opening-boards-2.png",
    ] {
        opening.parts.push(super::kinds::part(
            "boards",
            path,
            "image/png",
            path.as_bytes(),
        ));
    }
    rig.store.inner.save_item(&opening).unwrap();
    let media = |item: &str, slot: &str| json!({"item": item, "slot": slot, "agent": "storyboard-artist", "what": "x"});
    let mut over = approved(json!({"summary": "s", "media": [
        media("shot/opening", "boards"),
        media("shot/opening", "boards"),
        media("character/mira", "sheet"),
    ]}));
    for (at, how) in ["done", "done", "failed: its own check failed"]
        .iter()
        .enumerate()
    {
        over.slice_done
            .insert(format!("{SLICE_PART}media_{at}"), how.to_string());
    }
    let unit = unit(rig, Some(over));
    let made = unit.service.setup_made();
    let media: Vec<&String> = made
        .iter()
        .filter(|line| line.starts_with("Media"))
        .collect();
    assert_eq!(
        media,
        [
            "Media landed: shot/opening boards (2 files)",
            "Media held: character/mira sheet (failed: its own check failed)"
        ]
    );
}

#[test]
fn setting_up_ends_saying_what_it_made() {
    // Before anything is made, each says none.
    let unit_of = |rig| unit(rig, None);
    let empty = unit_of(Rig::new(Vec::new()));
    assert_eq!(
        empty.service.setup_made(),
        ["Agents: none", "Panels: none", "Open requests: none"]
    );
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    rig.store.inner.save_specialist(&artist()).unwrap();
    let board = polywright_core::panel::PanelFile {
        id: "board".to_string(),
        title: "Board".to_string(),
        description: String::new(),
        doc: json!({"pipeui": {}}),
    };
    let committed = polywright_core::panel::PanelStorage::Committed;
    polywright_core::panel::write_panel(&rig.project.root, committed, &board).unwrap();
    // Three pieces of media: the character's sheet landed, the shot's
    // frame said it was done but landed nothing, and its boards wait.
    let media = |item: &str, slot: &str| json!({"item": item, "slot": slot, "agent": "storyboard-artist", "what": "x"});
    let mut over = approved(json!({"summary": "A first shot.", "media": [
        media("shot/opening", "frame"),
        media("character/mira", "sheet"),
        media("shot/opening", "boards"),
    ]}));
    over.slice_done
        .insert(format!("{SLICE_PART}media_0"), "done".to_string());
    over.slice_done.insert(
        format!("{SLICE_PART}media_2"),
        "waits for a model that can make it".to_string(),
    );
    let unit = unit(rig, Some(over));
    unit.service.state().failed_agents.insert(
        "drafter".to_string(),
        ("Drafter".to_string(), "its design failed".to_string()),
    );
    assert_eq!(
        unit.service.setup_made(),
        [
            "Agents: Storyboard artist",
            "Agents not set up: Drafter (its design failed)",
            "Panels: Board",
            "Media landed: character/mira sheet",
            "Media held: shot/opening frame (nothing landed); shot/opening boards (waits for \
             a model that can make it)",
            "Open requests: none",
        ]
    );
}

#[test]
fn media_started_again_because_its_models_were_gone_says_so() {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    let retried = "sora-2 was retired by OpenAI; retried with grok-imagine-video-1.5.";
    for (n, notes) in [
        (1, vec![retried]),
        (2, vec!["another note", retried]),
        (3, vec![]),
    ] {
        let mut task = super::records::task(n, TaskStatus::Succeeded, &[]);
        task.result.get_or_insert_with(TaskResult::default).notes =
            notes.into_iter().map(String::from).collect();
        rig.store.inner.save_task(&task).unwrap();
    }
    let media = |item: &str, slot: &str| json!({"item": item, "slot": slot, "agent": "storyboard-artist", "what": "x"});
    let mut over = approved(json!({"summary": "s", "media": [
        media("character/mira", "sheet"),
        media("shot/opening", "frame"),
        media("shot/opening", "boards"),
    ]}));
    for (at, how) in ["done", "failed: it failed again", "done"]
        .iter()
        .enumerate()
    {
        let part = format!("{SLICE_PART}media_{at}");
        over.slice_done.insert(part.clone(), how.to_string());
        over.tasks.insert(part, TaskId(format!("task_{}", at + 1)));
    }
    let unit = unit(rig, Some(over));
    let made = unit.service.setup_made();
    let media: Vec<&String> = made
        .iter()
        .filter(|line| line.starts_with("Media"))
        .collect();
    let said = "sora-2 was retired by OpenAI; retried with grok-imagine-video-1.5";
    let media: Vec<String> = media.into_iter().cloned().collect();
    assert_eq!(
        media,
        [
            format!("Media landed: character/mira sheet ({said})"),
            format!(
                "Media held: shot/opening frame (failed: it failed again; {said}); \
                 shot/opening boards (nothing landed)"
            ),
        ]
    );
}

#[test]
fn the_slice_s_media_is_priced_on_the_model_its_agent_s_writing_stage_declares() {
    let rig = Rig::new(Vec::new());
    let layout = json!({"regions": [{"name": "art", "accepts": ["image/*"]}]});
    let painter = |id: &str, models: serde_json::Value| {
        let mut agent = mine(id, Vec::new(), false);
        agent.graph = json!({"layout": layout, "stages": [
            {"name": "paint", "output_routing": {"image/*": "art"}, "model": {"models": models}}
        ]});
        agent
    };
    let agents = [
        // A model, with a provider or without: priced where the user's
        // order routes it, when the catalog has it.
        painter(
            "routed",
            json!([{"provider": "openai", "model": "gpt-image-1"}]),
        ),
        painter("unnamed", json!([{"model": "gpt-image-1"}])),
        // No model at all: nothing to price it on.
        painter("modelless", json!([])),
        // An agent that writes nothing.
        mine("reader", Vec::new(), true),
    ];
    for agent in &agents {
        rig.store.inner.save_specialist(agent).unwrap();
    }
    let unit = rig.unit();
    let media: Vec<serde_json::Value> = ["routed", "unnamed", "modelless", "reader", "nobody"]
        .iter()
        .map(|agent| json!({"item": format!("sprite/{agent}"), "slot": "sheet", "agent": agent, "what": "A sprite."}))
        .collect();
    let plan: SlicePlanned =
        serde_json::from_value(json!({"summary": "s", "media": media})).unwrap();
    let words = unit.service.slice_cost(&plan);
    assert!(words.starts_with("about $"), "{words}");
    // No catalog prices here: every piece is said to be unpriced.
    for agent in ["routed", "unnamed", "modelless", "reader", "nobody"] {
        assert!(
            words.contains(&format!("sprite/{agent} by {agent}")),
            "{words}"
        );
    }
    // Without the project's kinds, no laid-out part is listed.
    unit.rig.store.fail.set("load_kinds");
    assert!(unit.service.laid_out_parts(&plan).is_empty());
}

#[test]
fn a_model_named_bare_is_priced_where_the_user_s_order_would_route_it() {
    // A design names its models bare, so its price is the one of the first
    // provider in the user's order serving that model, as Leviath routes
    // it; a saved design still naming a provider is priced the same way.
    let rig = Rig::new(Vec::new());
    let layout = json!({"regions": [{"name": "art", "accepts": ["image/*"]}]});
    let painter = |id: &str, models: serde_json::Value| {
        let mut agent = mine(id, Vec::new(), false);
        agent.graph = json!({"layout": layout, "stages": [
            {"name": "paint", "output_routing": {"image/*": "art"}, "model": {"models": models}}
        ]});
        agent
    };
    for agent in [
        painter("bare", json!([{"model": "brush-1"}])),
        painter("pinned", json!([{"provider": "dear", "model": "brush-1"}])),
    ] {
        rig.store.inner.save_specialist(&agent).unwrap();
    }
    let priced = |provider: &str, usd: &str, configured: bool| {
        let mut model = super::kinds::brush();
        model.provider = provider.to_string();
        model.configured = configured;
        model.pricing = Some(polywright_core::capability::ModelPricing {
            input_per_mtok: "0".to_string(),
            output_per_mtok: "0".to_string(),
            unit: Some(polywright_core::capability::UnitPrice {
                usd: usd.to_string(),
                unit: "IMAGE".to_string(),
                label: "img".to_string(),
            }),
        });
        model
    };
    let models = vec![
        priced("dear", "0.50", true),
        priced("off", "0.01", false),
        priced("acme", "0.04", true),
    ];
    rig.backend.inner.on_models(Ok(models));
    let order = vec!["off".to_string(), "acme".to_string(), "dear".to_string()];
    rig.backend.inner.on_providers(Ok((Vec::new(), order)));
    let unit = rig.unit();
    let media: Vec<serde_json::Value> = ["bare", "pinned"]
        .iter()
        .map(|agent| json!({"item": format!("sprite/{agent}"), "agent": agent, "what": "x"}))
        .collect();
    let plan: SlicePlanned =
        serde_json::from_value(json!({"summary": "s", "media": media})).unwrap();
    assert_eq!(unit.service.slice_cost(&plan), "about $0.08");
}

#[test]
fn media_that_waited_for_its_agent_starts_once_the_agent_is_set_up() {
    let rig = Rig::new(Vec::new());
    rig.store.inner.save_specialist(&artist()).unwrap();
    with_story(&rig);
    let record = approved(media_plan());
    let unit = unit(rig, Some(record.clone()));
    let agent: polywright_backend::tools::ProposedAgent = serde_json::from_value(json!({
        "id": "storyboard-artist", "name": "Storyboard artist", "purpose": "p", "why": "w"
    }))
    .unwrap();
    unit.service
        .state()
        .starting_agents
        .insert(agent.id.clone(), agent.clone());
    assert!(built(&unit, &record).is_empty(), "it waits for its agent");
    // The agent's design is answered: setting up goes on by itself.
    let caller = crate::tasks::Caller {
        conversation: home(),
        call: "proposal".to_string(),
        after: crate::tasks::After::Starting(Box::new(agent)),
    };
    unit.service
        .answer_design(&caller, "Set up.".to_string(), false);
    let backend = &unit.rig.backend;
    polywright_testkit::wait_until("the media to start", &mut || !backend.started().is_empty());
    assert!(!unit.service.agent_starting("storyboard-artist"));
}

#[test]
fn a_part_of_a_kind_with_no_layout_goes_where_the_default_layout_puts_it() {
    let rig = Rig::new(Vec::new());
    let map: polywright_core::kind::KindDef = toml::from_str(
        r#"
id = "map"
name = "Map"
[[parts]]
name = "grid"
accepts = ["application/json"]
"#,
    )
    .unwrap();
    rig.store.inner.save_kind(&map).unwrap();
    let unit = rig.unit();
    let plan: SlicePlanned = serde_json::from_value(json!({
        "summary": "s", "items": [{"kind": "map", "item": "town"}]
    }))
    .unwrap();
    let lines = unit.service.laid_out_parts(&plan);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("- map/town's grid: "), "{lines:?}");
}

#[test]
fn the_code_task_is_told_the_files_that_landed_with_a_sheet_s_index() {
    // A frog whose sheet landed with its index under a name of its agent's
    // own, a track that never came, and the frog's tuned speed: the coder
    // is told each exactly, after the media is over.
    let rig = Rig::new(Vec::new());
    let frog: polywright_core::kind::KindDef = toml::from_str(
        r#"
id = "character"
name = "Character"
[[parts]]
name = "sprite"
accepts = ["image/*"]
contract = "sprite_animation@1"
[parts.spec]
frame_size = "32x32"
states = [{ name = "idle", frames = 4 }]
"#,
    )
    .unwrap();
    rig.store.inner.save_kind(&frog).unwrap();
    let index = "{\n  \"states\": [{\"name\": \"idle\", \"frames\": [{\"x\": 0, \"y\": 0}]}]\n}";
    let root = rig.project.root.clone();
    std::fs::create_dir_all(root.join("art")).unwrap();
    std::fs::write(root.join("art/frog-sprite.json"), index).unwrap();
    let mut hero = polywright_core::item::ItemRecord::new(
        polywright_core::kind::KindId::new("character").unwrap(),
        polywright_core::ItemId("frog".to_string()),
    );
    hero.fields.insert("title".to_string(), json!("Frog"));
    hero.fields.insert("move_speed".to_string(), json!(90));
    hero.parts.push(super::kinds::part(
        "sprite",
        "art/frog-sprite.json",
        "application/json",
        index.as_bytes(),
    ));
    let mut png = Vec::new();
    image::RgbaImage::new(64, 32)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    hero.parts.push(super::kinds::part(
        "sprite",
        "art/frog-sprite.png",
        "image/png",
        &png,
    ));
    rig.store.inner.save_item(&hero).unwrap();
    let mut record = approved(json!({
        "summary": "s",
        "items": [{"kind": "character", "item": "frog"}, {"kind": "track", "item": "loop"}],
        "media": [
            {"item": "character/frog", "slot": "sprite", "agent": "artist", "what": "A frog."},
            {"item": "character/frog", "slot": "sprite", "agent": "artist", "what": "Again."},
            {"item": "track/loop", "agent": "composer", "what": "A loop."}
        ],
        "code": [{"what": "Load the frog."}]
    }));
    record.slice_done.insert(
        format!("{SLICE_PART}media_2"),
        "failed: no model".to_string(),
    );
    let unit = unit(rig, Some(record.clone()));
    let plan: SlicePlanned = serde_json::from_value(record.slice.clone().unwrap()).unwrap();
    let landed = unit.service.slice_landed(&plan, &record);
    assert_eq!(landed.parts.len(), 1, "{:?}", landed.parts);
    assert!(
        landed.parts[0].starts_with(
            "- character/frog's sprite: art/frog-sprite.json (application/json), its index: \
             {\"states\":[{\"frames\":[{\"x\":0,\"y\":0}],\"name\":\"idle\"}]}; \
             art/frog-sprite.png (image/png, 64x32); its contract: \
             {\"contract\":\"sprite_animation@1\",\"slot\":\"sprite\",\"spec\":"
        ),
        "{:?}",
        landed.parts
    );
    assert_eq!(landed.missing, ["- track/loop: failed: no model"]);
    assert_eq!(
        landed.values,
        ["- character/frog (values file: data/character/frog.json): move_speed = 90"]
    );
    assert!(landed.attached.is_empty());
    // An index too long to show goes with the task as the item's file, and
    // the line says to read it there; one that isn't JSON is said to be
    // unreadable. Neither is passed over in silence.
    let long = json!({"states": [{"name": "idle", "frames": vec![json!({"x": 0, "y": 0}); 400]}]});
    std::fs::write(root.join("art/frog-sprite.json"), long.to_string()).unwrap();
    let landed = unit.service.slice_landed(&plan, &record);
    let bytes = long.to_string().len();
    assert!(bytes > crate::slice_landed::MAX_INDEX);
    assert!(
        landed.parts[0].contains(&format!(
            "art/frog-sprite.json (application/json), its index is {bytes} bytes, too long to \
             show here: the item's files go with this task, so read it whole from the attached \
             art/frog-sprite.json; "
        )),
        "{:?}",
        landed.parts
    );
    assert_eq!(landed.attached, ["character/frog"]);
    std::fs::write(root.join("art/frog-sprite.json"), "not json").unwrap();
    let landed = unit.service.slice_landed(&plan, &record);
    assert!(
        landed.parts[0].contains(
            "art/frog-sprite.json (application/json), its index could not be read as JSON: cut \
             nothing by a guess, and say so in your summary; "
        ),
        "{:?}",
        landed.parts
    );
    assert!(landed.attached.is_empty());
}

/// Live run 8's pond: a tile sheet of seven named tiles, and a level that
/// links to it, whose 16x4 map no agent makes.
fn pond() -> (Rig, CreationRecord) {
    let rig = Rig::new(Vec::new());
    for text in [
        r#"
id = "tile-set"
name = "Tile Set"
[[parts]]
name = "tiles"
accepts = ["image/*"]
contract = "tile_sheet@1"
spec = { tile_size = 16 }
[layout]
folder = "art/tiles"
"#,
        r#"
id = "level"
name = "Level"
[fields.properties.fly_count]
type = "integer"
format = "unit:flies"
[[parts]]
name = "map"
accepts = ["application/json"]
description = "Tile map layout for this level."
contract = "tile_map@1"
spec = { width = 16, height = 4, tileset = "tileset", entities = [{ name = "fly" }] }
[[refs]]
name = "tileset"
kind = "tile-set"
[layout]
folder = "levels"
"#,
    ] {
        let kind: polywright_core::kind::KindDef = toml::from_str(text).unwrap();
        rig.store.inner.save_kind(&kind).unwrap();
    }
    let names = [
        "grass-top",
        "dirt-fill",
        "stone-block",
        "water-surface",
        "water-fill",
        "lily-pad",
        "sandy-shore",
    ];
    let mut tiles = super::kinds::item("tile-set/pond");
    let spec: Vec<serde_json::Value> = names
        .iter()
        .map(|name| json!({"name": name, "shape": "fill"}))
        .collect();
    tiles.fields.insert("tiles".to_string(), json!(spec));
    let mut png = Vec::new();
    image::RgbaImage::new(112, 16)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    tiles.parts.push(super::kinds::part(
        "tiles",
        "art/tiles/pond-tiles.png",
        "image/png",
        &png,
    ));
    rig.store.inner.save_item(&tiles).unwrap();
    let mut level = super::kinds::item("level/one");
    level.fields.insert(
        "description".to_string(),
        json!("Frog starts col 1; platforms cols 3-4, 11-12; goal col 15."),
    );
    level.fields.insert("fly_count".to_string(), json!(3));
    level
        .refs
        .push(super::kinds::link("tileset", "tile-set/pond"));
    rig.store.inner.save_item(&level).unwrap();
    let record = approved(json!({
        "summary": "s",
        "items": [{"kind": "tile-set", "item": "pond"}, {"kind": "level", "item": "one"}],
        "media": [{"item": "tile-set/pond", "slot": "tiles", "agent": "artist",
                   "what": "Seven tiles."}],
        "code": [{"what": "Load the level."}]
    }));
    (rig, record)
}

#[test]
fn the_code_writing_a_layout_is_told_its_tile_set_s_names_and_its_planned_size() {
    // Live run 8's coder was told only the map's path: its legend named
    // tiles of its own, and its map was 40 wide for a level up to column 15.
    let (rig, record) = pond();
    let unit = unit(rig, Some(record.clone()));
    let plan: SlicePlanned = serde_json::from_value(record.slice.clone().unwrap()).unwrap();
    let laid = unit.service.laid_out_parts(&plan);
    assert_eq!(laid.len(), 1, "{laid:?}");
    for said in [
        "- level/one's map: levels/one-map.json It holds to its contract, exactly: {",
        "\"contract\":\"tile_map@1\"",
        "\"tileset\":{\"item\":\"pond\",\"tiles\":[\"grass-top\",\"dirt-fill\",",
        "\"sandy-shore\"]}",
        "\"width\":16",
    ] {
        assert!(laid[0].contains(said), "{said}\n{}", laid[0]);
    }
    let landed = unit.service.slice_landed(&plan, &record);
    assert!(
        landed.parts[0].starts_with(
            "- tile-set/pond's tiles: art/tiles/pond-tiles.png (image/png, 112x16); its \
             contract: {\"contract\":\"tile_sheet@1\""
        ),
        "{:?}",
        landed.parts
    );
    assert!(landed.parts[0].contains("\"tile_size\":16"));
    assert_eq!(
        landed.values,
        ["- level/one (values file: data/level/one.json): fly_count = 3 flies"]
    );
    let commands: Vec<String> = Vec::new();
    let (task, acceptance) = crate::slice_build::code_brief(&plan, &commands, &laid, &landed);
    assert!(task.contains(&laid[0]));
    assert!(acceptance.contains(&crate::slice_build::LAYOUT_HELD.to_string()));
    // A part told no contract isn't held to one.
    let (_, plain) = crate::slice_build::code_brief(
        &plan,
        &commands,
        &["- level/one's map: levels/one-map.json".to_string()],
        &landed,
    );
    assert!(!plain.contains(&crate::slice_build::LAYOUT_HELD.to_string()));
}

#[test]
fn a_layout_naming_tiles_its_set_hasnt_or_wider_than_planned_is_a_gap() {
    let (rig, record) = pond();
    let root = rig.project.root.clone();
    let unit = unit(rig, Some(record));
    assert!(unit.service.layout_gaps().is_empty(), "no map yet");
    let mut level = unit
        .service
        .store
        .load_item(&polywright_core::item::ItemKey::parse("level/one").unwrap())
        .unwrap()
        .unwrap();
    let mut grid = vec![vec![serde_json::Value::Null; 16]; 4];
    grid[3][2] = json!("grass (solid)");
    let map = json!({"width": 16, "height": 4, "tileset": "pond", "grid": grid, "entities": [
        {"kind": "fly", "x": 40, "y": 0}]});
    let bytes = serde_json::to_vec(&map).unwrap();
    std::fs::create_dir_all(root.join("levels")).unwrap();
    std::fs::write(root.join("levels/one-map.json"), &bytes).unwrap();
    level.parts.push(super::kinds::part(
        "map",
        "levels/one-map.json",
        "application/json",
        &bytes,
    ));
    unit.service.store.save_item(&level).unwrap();
    let gaps = unit.service.layout_gaps();
    assert_eq!(gaps.len(), 1, "{gaps:?}");
    let lines: Vec<&str> = gaps[0].lines().collect();
    assert!(
        lines[0].starts_with(
            "level/one's map at /grid/3/2: expected null or one of the tile set's tiles \
             (grass-top, dirt-fill,"
        ),
        "{gaps:?}"
    );
    assert!(lines[1].starts_with("level/one's map at /entities/0: expected a cell inside"));
    // The gap review says them.
    let subjects = unit.service.subjects(None);
    assert_eq!(subjects.layouts, gaps);
    let lines = crate::gaps::gaps(&subjects, &[], &std::collections::BTreeMap::new());
    assert!(
        lines.iter().any(|line| line.contains("/grid/3/2")),
        "{lines:?}"
    );
    // A map that isn't JSON says so; no kinds, no gaps.
    std::fs::write(root.join("levels/one-map.json"), "not json").unwrap();
    assert!(unit.service.layout_gaps()[0].contains("found it isn't JSON"));
    unit.rig.store.fail.set("load_kinds");
    assert!(unit.service.layout_gaps().is_empty());
}

#[test]
fn a_saved_agent_naming_a_provider_runs_its_models_by_bare_name() {
    // An agent saved before designs were checked for bare names still
    // names a provider: the task it runs names the model alone, so
    // Leviath picks the provider, in the user's order.
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    let mut pinned = artist();
    pinned.graph["stages"][1]["model"]["models"] = json!([
        {"provider": "acme", "model": "brush-1"},
        {"model": "openrouter/acme/brush-1"},
        {"model": "pencil-2"}
    ]);
    rig.store.inner.save_specialist(&pinned).unwrap();
    let models = vec![super::kinds::muse(), super::kinds::brush()];
    rig.backend.inner.on_models(Ok(models));
    let record = approved(media_plan());
    let unit = unit(rig, Some(record.clone()));
    built(&unit, &record);
    let backend = &unit.rig.backend;
    polywright_testkit::wait_until("the artist to start", &mut || !backend.started().is_empty());
    let graph = backend.started()[0].graph.clone();
    let draw = graph["stages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|stage| stage["name"] == "draw")
        .unwrap()
        .clone();
    assert_eq!(
        draw["model"]["models"],
        json!([{"model": "brush-1"}, {"model": "pencil-2"}])
    );
}

#[test]
fn a_level_map_drawn_by_its_own_agent_waits_for_its_tile_set_and_is_told_its_tiles() {
    // The pond's map is made by a level designer, and its level links the
    // tile set the slice also draws: the map waits for the tiles, and its
    // brief names them as the coder's does, with the files that landed.
    let (rig, _) = pond();
    rig.store.inner.save_specialist(&artist()).unwrap();
    let mut designer = artist();
    designer.id = "level-designer".to_string();
    rig.store.inner.save_specialist(&designer).unwrap();
    let models = vec![super::kinds::muse(), super::kinds::brush()];
    rig.backend.inner.on_models(Ok(models));
    let mut record = approved(json!({
        "summary": "s",
        "items": [
            {"kind": "tile-set", "item": "pond"},
            {"kind": "level", "item": "one",
             "links": [{"name": "tileset", "items": ["tile-set/pond"]}]}
        ],
        "media": [
            {"item": "level/one", "slot": "map", "agent": "level-designer",
             "what": "The pond's map."},
            {"item": "tile-set/pond", "slot": "tiles", "agent": "storyboard-artist",
             "what": "Seven tiles."}
        ],
        "code": [{"what": "Load the level."}]
    }));
    record
        .slice_done
        .insert("slice_items".to_string(), "made 2 of 2 items".to_string());
    let unit = unit(rig, Some(record.clone()));
    let backend = &unit.rig.backend;
    let titled = |title: &str| {
        backend
            .started()
            .into_iter()
            .filter(|request| request.title == title)
            .collect::<Vec<_>>()
    };
    built(&unit, &record);
    polywright_testkit::wait_until("the tiles to start", &mut || {
        !titled("Slice: tile-set/pond").is_empty()
    });
    assert!(titled("Slice: level/one").is_empty(), "the map waits");
    // The tiles' brief is told of nothing landed: it waits for nothing.
    let tiles = &titled("Slice: tile-set/pond")[0];
    assert!(!tiles.instructions.contains(crate::slice_landed::LANDED));

    unit.service.change_record(&mut |record| {
        let parts: Vec<String> = record.tasks.keys().cloned().collect();
        for part in parts.into_iter().filter(|part| part.contains("media_1")) {
            record.slice_done.insert(part, "done".to_string());
        }
    });
    let record = unit.service.creation_record().unwrap();
    built(&unit, &record);
    polywright_testkit::wait_until("the map to start", &mut || {
        !titled("Slice: level/one").is_empty()
    });
    let map = &titled("Slice: level/one")[0];
    for said in [
        crate::slice_landed::LANDED,
        "- tile-set/pond's tiles: art/tiles/pond-tiles.png (image/png, 112x16); its contract:",
        "The item's map part: It holds to its contract, exactly: {",
        "\"tiles\":[\"grass-top\",\"dirt-fill\",",
        "\"width\":16",
    ] {
        assert!(
            map.instructions.contains(said),
            "{said}\n{}",
            map.instructions
        );
    }
    // Only what it waited for is told: no values, no other item's files.
    assert!(!map.instructions.contains(crate::slice_landed::VALUES));
    let held = format!(
        "The item's map part is written whole: {}",
        crate::data_parts::EVERY_CELL
    );
    assert!(map.acceptance.contains(&held), "{:?}", map.acceptance);
    let uses = crate::slice_build::USES_LANDED.to_string();
    assert!(map.acceptance.contains(&uses), "{:?}", map.acceptance);
    assert!(
        titled("Slice: code").is_empty(),
        "the code waits for the map"
    );
}

#[test]
fn a_media_piece_whose_linked_media_ended_done_but_left_no_file_is_told_so() {
    // The tile set's piece ended done (a redraw's does), yet its item holds
    // no file: the map runs, told no file is there, and isn't held to
    // using one.
    let (rig, _) = pond();
    let mut designer = artist();
    designer.id = "level-designer".to_string();
    rig.store.inner.save_specialist(&designer).unwrap();
    let models = vec![super::kinds::muse(), super::kinds::brush()];
    rig.backend.inner.on_models(Ok(models));
    let mut record = approved(json!({
        "summary": "s",
        "items": [
            {"kind": "tile-set", "item": "none"},
            {"kind": "level", "item": "one",
             "links": [{"name": "tileset", "items": ["tile-set/none"]}]}
        ],
        "media": [
            {"item": "level/one", "slot": "map", "agent": "level-designer", "what": "A map."},
            {"item": "tile-set/none", "slot": "tiles", "agent": "nobody", "what": "Tiles."}
        ]
    }));
    record
        .slice_done
        .insert("slice_items".to_string(), "made 2 of 2 items".to_string());
    record
        .slice_done
        .insert(media_part(1), crate::slice_build::DONE.to_string());
    let unit = unit(rig, Some(record.clone()));
    built(&unit, &record);
    let backend = &unit.rig.backend;
    polywright_testkit::wait_until("the map to start", &mut || !backend.started().is_empty());
    let map = backend.started()[0].clone();
    assert_eq!(map.title, "Slice: level/one");
    let missing = format!(
        "{}\n- tile-set/none's tiles: its agent landed no file",
        crate::slice_landed::MISSING
    );
    assert!(map.instructions.contains(&missing), "{}", map.instructions);
    let uses = crate::slice_build::USES_LANDED.to_string();
    assert!(!map.acceptance.contains(&uses), "{:?}", map.acceptance);
}

#[test]
fn a_media_piece_whose_linked_media_was_not_made_is_blocked_and_the_code_is_told() {
    // The tile set's piece failed: the map, drawn from it, is blocked with
    // the reason and never runs; the code runs with what landed, told that
    // neither is there.
    let (rig, _) = pond();
    let mut designer = artist();
    designer.id = "level-designer".to_string();
    rig.store.inner.save_specialist(&designer).unwrap();
    let models = vec![super::kinds::muse(), super::kinds::brush()];
    rig.backend.inner.on_models(Ok(models));
    let mut record = approved(json!({
        "summary": "s",
        "items": [
            {"kind": "tile-set", "item": "none"},
            {"kind": "level", "item": "one",
             "links": [{"name": "tileset", "items": ["tile-set/none"]}]}
        ],
        "media": [
            {"item": "level/one", "slot": "map", "agent": "level-designer", "what": "A map."},
            {"item": "tile-set/none", "slot": "tiles", "agent": "nobody", "what": "Tiles."}
        ],
        "code": [{"what": "Load the level."}]
    }));
    record
        .slice_done
        .insert("slice_items".to_string(), "made 2 of 2 items".to_string());
    record
        .slice_done
        .insert(media_part(1), "failed: no model".to_string());
    let unit = unit(rig, Some(record.clone()));
    let done = built(&unit, &record);
    let blocked = "blocked: tile-set/none's tiles wasn't made: failed: no model";
    assert!(
        done.contains(&(media_part(0), blocked.to_string())),
        "{done:?}"
    );
    // With the map over, the code starts on its own: the only task.
    let backend = &unit.rig.backend;
    polywright_testkit::wait_until("the code to start", &mut || !backend.started().is_empty());
    let titles: Vec<String> = backend
        .started()
        .into_iter()
        .map(|request| request.title)
        .collect();
    assert_eq!(titles, ["Slice: code"]);
    let code = backend.started()[0].clone();
    let missing = format!(
        "{}\n- level/one's map: {blocked}\n- tile-set/none's tiles: failed: no model",
        crate::slice_landed::MISSING
    );
    assert!(
        code.instructions.contains(&missing),
        "{}",
        code.instructions
    );
}
