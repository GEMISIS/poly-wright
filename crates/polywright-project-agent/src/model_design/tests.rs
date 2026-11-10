//! The model is designed and reviewed before anything is made from it.

use polywright_backend::TaskRequest;
use polywright_backend::tools::PROPOSE_PROJECT;
use polywright_core::TaskId;
use polywright_core::capability::ModelInfo;
use polywright_core::conversation::{CreatorMode, MessageContent, NoticeTone};
use polywright_core::settings::{SettingsStore, UserSettings};
use polywright_core::setup::BackendStatus;
use polywright_core::store::{ItemStore, StateStore};
use polywright_core::task::TaskStatus;
use polywright_core::worker::{CreationStep, StepState};
use serde_json::{Value, json};

use super::*;
use crate::tests::creator::{
    accept_proposal, creator_rig, progress, project_agent_opened, start_creator,
};
use crate::tests::designer::finish;
use crate::tests::support::*;

/// A game whose sprite kind the Project Creator sketched at 32x32, drawn
/// by the user.
fn sketched() -> Value {
    json!({
        "name": "Hop", "description": "A small game.", "kind": "a game", "tools": [],
        "rationale": "r", "autonomy": "guide_me", "starting_setup": "",
        "workflow": [{"step": "draw the hero", "to": ["hero"], "by": "user"}],
        "kinds": [{"id": "hero", "name": "Hero", "folder": "art/heroes",
                   "parts": [{"name": "sprite", "accepts": "image/*", "contract": "image@1",
                              "spec": {"width": 32, "height": 32}}]}]
    })
}

/// The hero kind the model designer hands back, its sprite `width` wide.
fn designed(width: u32) -> Value {
    json!({"id": "hero", "name": "Hero", "folder": "art/heroes",
           "parts": [{"name": "sprite", "accepts": "image/*", "contract": "image@1",
                      "spec": {"width": width, "height": 32, "alpha": true}}]})
}

/// A project whose proposal was accepted, with a model designer: the
/// harness and the model designer's task.
fn designing() -> (Harness, TaskId) {
    designing_with(UserSettings::default(), Vec::new())
}

/// [`designing`] on a machine whose `settings` are the user's and whose
/// backend knows `models`.
fn designing_with(settings: UserSettings, models: Vec<ModelInfo>) -> (Harness, TaskId) {
    let mut rig =
        creator_rig(vec![calls(vec![call("p", PROPOSE_PROJECT, sketched())])]).settings(settings);
    rig.catalog.model_designer.graph = json!({"stages": ["design", "review", "done"]});
    rig.backend.inner.on_models(Ok(models));
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A small game");
    accept_proposal(&mut h, &creator);
    let task = h.task_started();
    (h, task)
}

/// The progress `step` last reported.
fn last(h: &mut Harness, step: CreationStep) -> StepState {
    progress(&h.all())
        .into_iter()
        .rev()
        .find(|progress| progress.step == step)
        .map(|progress| progress.state)
        .expect("the step reported")
}

#[test]
fn an_approved_model_is_saved_over_the_sketch_before_anything_is_made_from_it() {
    let (mut h, task) = designing();
    let request = h.rig.backend.started_task(&task);
    assert_eq!(request.specialist, "model-designer");
    let sent = |name: &str| {
        let found = request.context.iter().find(|(input, _)| input == name);
        found.map(|(_, text)| text.clone()).unwrap()
    };
    assert!(sent("sketch").contains("\"width\": 32"));
    assert!(sent("contracts").contains("tile_sheet@1"));
    assert!(sent("request").contains("Name: Hop"));
    assert!(
        sent("request").contains("draw the hero"),
        "{}",
        sent("request")
    );
    // Its graph checks the model through the context tools.
    assert!(request.graph["mcp_servers"][0]["name"] == "items");
    // The graph it ships with declares every input it is sent, as Leviath
    // requires before it starts.
    let shipped = TaskRequest {
        graph: polywright_agents::catalog().model_designer.graph,
        ..request.clone()
    };
    assert_eq!(polywright_leviath::spawn_inputs(&shipped).err(), None);
    // Nothing is made from the sketch meanwhile: the interview waits.
    assert_eq!(last(&mut h, CreationStep::DesignModel), StepState::Running);
    let answer = json!({"verdict": "approve", "kinds": [designed(48)], "findings": []});
    finish(&h, &task, TaskStatus::Succeeded, &answer.to_string());
    project_agent_opened(&mut h);
    let kinds = h.rig.store.inner.load_kinds().unwrap();
    let hero = kinds
        .iter()
        .find(|kind| kind.id.as_str() == "hero")
        .unwrap();
    assert_eq!(hero.parts[0].spec["width"], 48);
    assert_eq!(last(&mut h, CreationStep::ReviewModel), StepState::Done);
    h.stop();
}

/// A track kind whose music asks for `seconds`, as the designer writes
/// one.
fn track(seconds: u32) -> Value {
    json!({"id": "track", "name": "Track", "description": "A level's theme music.",
           "folder": "music",
           "parts": [{"name": "music", "accepts": "audio/*", "contract": "audio@1",
                      "spec": {"seconds": seconds, "loop": true}}]})
}

#[test]
fn the_designer_is_told_what_each_model_makes_and_a_length_over_it_is_refused() {
    // The second project on a machine whose first saw Lyria make 30.8 s
    // of 60 asked: the designer is told so, as structured JSON in its
    // contracts; its desk carries the ceiling, so its own check_model
    // refuses 60 s of music and accepts 30; and a model it hands back as
    // approved with 60 s is caught by PolyWright's check all the same.
    let mut limits = polywright_core::capability::limits::Limits::new();
    polywright_core::capability::limits::note_shortfall(
        &mut limits,
        "lyria-3-clip-preview",
        (60.0, 30.8),
        chrono::Utc::now(),
    );
    let settings = UserSettings {
        limits,
        ..UserSettings::default()
    };
    let models = vec![
        crate::tests::kinds::muse(),
        crate::tests::media_lands::lyria(),
    ];
    let (mut h, task) = designing_with(settings, models);
    let request = h.rig.backend.started_task(&task);
    let contracts = request
        .context
        .iter()
        .find(|(input, _)| input == "contracts")
        .map(|(_, text)| serde_json::from_str::<Value>(text).unwrap())
        .unwrap();
    assert_eq!(
        contracts["limits"],
        json!({"lyria-3-clip-preview": {"seconds": 30.8}})
    );
    assert!(contracts["audio@1"].is_object(), "{contracts}");
    // The desk the context server reads says the ceiling for music.
    let staged = polywright_context::stage::StagedRun::new(&h.rig.project.root, &task.0);
    let desk = staged.desk().unwrap().unwrap();
    let music = desk
        .ceilings
        .iter()
        .find(|c| c.purpose.as_deref() == Some("music"))
        .unwrap();
    assert_eq!((music.mime.as_str(), music.seconds), ("audio/*", 30.8));
    let site = crate::context_mcp::ContextSite {
        project: h.rig.project.root.clone(),
        run: task.0.clone(),
    };
    let check = |seconds: u32| {
        let args = json!({"model": {"kinds": [track(seconds)]}});
        let answer = crate::context_mcp::call(&site, "check_model", &args);
        let text = answer["content"][0]["text"].as_str().unwrap();
        serde_json::from_str::<Value>(text).unwrap()
    };
    let refused = check(60);
    assert_eq!(refused["ok"], false, "{refused}");
    let problem = refused["problems"][0].as_str().unwrap();
    assert!(
        problem.contains("at /parts/0/spec/seconds: expected a sound of at most 30.8 s"),
        "{problem}"
    );
    assert!(
        problem.contains("lower seconds to 30.8 or less, or connect a model"),
        "{problem}"
    );
    assert_eq!(check(30)["ok"], true);
    // Approved with 60 s all the same: not approved here.
    let answer = json!({"verdict": "approve", "kinds": [track(60)], "findings": []});
    finish(&h, &task, TaskStatus::Succeeded, &answer.to_string());
    let (_, messages) = project_agent_opened(&mut h);
    let said = format!("{messages:?}");
    assert!(said.contains("/parts/0/spec/seconds"), "{said}");
    assert_eq!(
        last(&mut h, CreationStep::ReviewModel),
        StepState::Failed(NOT_APPROVED.to_string())
    );
    h.stop();
}

#[test]
fn a_model_the_review_sends_back_goes_no_further_and_says_what_it_found() {
    let (mut h, task) = designing();
    let answer = json!({"verdict": "revise", "kinds": [designed(48)], "findings": [
        {"kind": "hero", "part": "sprite", "problem": "the request asks for a walk",
         "fix": "make it a sprite_animation@1 with a walk"},
        {"kind": "hero", "problem": "no level", "fix": "add a level kind"}]});
    finish(&h, &task, TaskStatus::Succeeded, &answer.to_string());
    let (_, messages) = project_agent_opened(&mut h);
    let notice = messages
        .iter()
        .find_map(|message| match &message.content {
            MessageContent::Notice { text, tone } => Some((text.clone(), *tone)),
            _ => None,
        })
        .unwrap();
    assert_eq!(notice.1, NoticeTone::Warning);
    assert!(
        notice
            .0
            .contains("hero's sprite: the request asks for a walk"),
        "{}",
        notice.0
    );
    assert!(
        notice.0.contains("hero: no level (add a level kind)"),
        "{}",
        notice.0
    );
    assert_eq!(
        last(&mut h, CreationStep::ReviewModel),
        StepState::Failed(NOT_APPROVED.to_string())
    );
    // The sketch stays as it was saved, and setting up goes no further.
    let kinds = h.rig.store.inner.load_kinds().unwrap();
    assert_eq!(kinds[0].parts[0].spec["width"], 32);
    let record = h.rig.store.inner.load_creation().unwrap().unwrap();
    assert!(!record.jobs_first);
    h.stop();
}

#[test]
fn a_model_that_breaks_the_design_check_or_never_comes_back_goes_no_further() {
    let (mut h, task) = designing();
    let broken = json!({"verdict": "approve", "kinds": [{"id": "hero", "name": "Hero",
        "parts": [{"name": "sprite", "accepts": "image/*", "contract": "image@1", "spec": {}}]}],
        "findings": []});
    finish(&h, &task, TaskStatus::Succeeded, &broken.to_string());
    let (_, messages) = project_agent_opened(&mut h);
    let said = format!("{messages:?}");
    assert!(said.contains("/parts/0/spec/width"), "{said}");
    h.stop();
    let (mut h, task) = designing();
    finish(
        &h,
        &task,
        TaskStatus::Failed {
            message: "cut off".to_string(),
        },
        "cut off",
    );
    project_agent_opened(&mut h);
    assert_eq!(
        last(&mut h, CreationStep::DesignModel),
        StepState::Failed(NO_MODEL.to_string())
    );
    assert_eq!(last(&mut h, CreationStep::ReviewModel), StepState::Skipped);
    h.stop();
}

#[test]
fn a_model_whose_kinds_cannot_be_saved_goes_no_further() {
    let (mut h, task) = designing();
    h.rig.store.fail.set("save_kind");
    let answer = json!({"verdict": "approve", "kinds": [designed(48)], "findings": []});
    finish(&h, &task, TaskStatus::Succeeded, &answer.to_string());
    project_agent_opened(&mut h);
    assert_eq!(
        last(&mut h, CreationStep::ReviewModel),
        StepState::Failed(NOT_APPROVED.to_string())
    );
    h.stop();
}

#[test]
fn a_model_designer_that_cannot_start_says_so() {
    let mut rig = Rig::with(
        vec![calls(vec![call("p", PROPOSE_PROJECT, sketched())])],
        Vec::new(),
        BackendStatus::NotInstalled {
            hint: "brew install leviath".to_string(),
        },
    )
    .without_state();
    rig.catalog.model_designer.graph = json!({"stages": ["design"]});
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A small game");
    accept_proposal(&mut h, &creator);
    project_agent_opened(&mut h);
    assert_eq!(
        last(&mut h, CreationStep::DesignModel),
        StepState::Failed(NO_MODEL.to_string())
    );
    h.stop();
}

#[test]
fn a_run_that_ends_with_no_setup_waiting_is_passed_over_and_a_desk_that_fails_is_said() {
    let unit = Rig::new(Vec::new()).unit();
    let task = polywright_core::task::TaskRecord {
        id: TaskId("task_m".to_owned()),
        conversation: None,
        specialist: "model-designer".to_owned(),
        title: "Design the project's model".to_owned(),
        instructions: String::new(),
        constraints: Vec::new(),
        workdir: std::path::PathBuf::new(),
        branch: None,
        base: None,
        created_at: chrono::Utc::now(),
        status: TaskStatus::Succeeded,
        run_id: None,
        result: None,
        disposition: polywright_core::task::TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
        runs_as: None,
        inputs: Default::default(),
        refused: Default::default(),
    };
    unit.service.model_designed(&task);
    assert!(unit.service.state().pending_model.is_none());
    // The staged folder can't be made: the desk isn't written, and the run
    // gets no context tools.
    let local = unit.rig.project.root.join(".polywright/local");
    std::fs::create_dir_all(&local).unwrap();
    std::fs::write(local.join("staged"), b"a file").unwrap();
    let mut graph = json!({"stages": [{"name": "design", "tools": ["context_write"]}]});
    let copy = tempfile::tempdir().unwrap();
    unit.service.model_desk(&task.id, copy.path(), &mut graph);
    assert!(graph.get("mcp_servers").is_none(), "{graph}");
}

// ── Measuring the media models before the model is designed ─────────────

/// A project whose proposal was accepted, with a model designer, on a
/// machine whose `settings` are the user's and whose backend knows
/// `models`; nothing started yet is waited for.
fn accepted_with(settings: UserSettings, models: Vec<ModelInfo>) -> Harness {
    let mut rig =
        creator_rig(vec![calls(vec![call("p", PROPOSE_PROJECT, sketched())])]).settings(settings);
    rig.catalog.model_designer.graph = json!({"stages": ["design", "review", "done"]});
    rig.backend.inner.on_models(Ok(models));
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A small game");
    accept_proposal(&mut h, &creator);
    h
}

/// A second music model, beside Lyria.
fn lyria_two() -> ModelInfo {
    ModelInfo {
        model: "lyria-002".to_string(),
        ..crate::tests::media_lands::lyria()
    }
}

/// The sample task `task` made a `seconds` long sound: its run hands back
/// the one file, and the backend holds its bytes.
fn sampled(h: &Harness, task: &TaskId, seconds: f64) {
    use crate::tests::media_lands::{finish as hand_back, the_wav};
    h.rig
        .backend
        .inner
        .on_run_file(Ok(crate::tests::wrong_files::wav(seconds)));
    hand_back(h, task, "", vec![the_wav(seconds)]);
}

/// The model each started sample task asks, by its bare name.
fn sampled_models(h: &Harness) -> Vec<String> {
    let started = h.rig.backend.started();
    let probes = started
        .iter()
        .filter(|request| request.specialist == "media-probe");
    probes
        .map(|request| request.graph["stages"][0]["model"]["models"][0]["model"].to_string())
        .collect()
}

/// The model the sample task `task` asks, by its bare name.
fn sampled_model(h: &Harness, task: &TaskId) -> String {
    let request = h.rig.backend.started_task(task);
    let model = &request.graph["stages"][0]["model"]["models"][0]["model"];
    model.as_str().unwrap().to_string()
}

/// What the user's settings keep of the model `model`.
fn kept(h: &Harness, model: &str) -> Option<polywright_core::capability::limits::Observed> {
    h.rig
        .settings
        .inner
        .load()
        .unwrap()
        .limits
        .get(model)
        .cloned()
}

#[test]
fn a_first_project_measures_its_music_model_once_then_designs_within_what_it_made() {
    // Fresh machine, Lyria the one music model. Before the model designer
    // runs, one sample is asked of it (the shortest, cheapest brief);
    // Lyria makes 30.8 s of it whatever it is asked; that is its record;
    // and the designer is told so, its check refuses 60 s of music and
    // accepts 30, and a model it hands back with 60 is not approved.
    let models = vec![
        crate::tests::kinds::muse(),
        crate::tests::media_lands::lyria(),
    ];
    let mut h = accepted_with(UserSettings::default(), models);
    let sample = h.task_started();
    let request = h.rig.backend.started_task(&sample);
    assert_eq!(request.specialist, "media-probe");
    // The brief is the whole prompt: nothing else is sent a media model.
    assert_eq!(request.title, "A two-second test tone.");
    assert_eq!(request.instructions, "");
    assert_eq!(request.context, Vec::<(String, String)>::new());
    assert_eq!(
        request.graph["stages"][0]["model"]["models"][0]["model"],
        "lyria-3-clip-preview"
    );
    assert_eq!(
        request.graph["stages"][0]["output_routing"],
        json!({"audio/*": "made"})
    );
    // Nothing else is under way: the designer waits for the sample.
    assert_eq!(h.rig.backend.started().len(), 1);
    assert_eq!(last(&mut h, CreationStep::MeasureMedia), StepState::Running);
    assert_eq!(kept(&h, "lyria-3-clip-preview"), None);
    sampled(&h, &sample, 30.8);
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    assert_eq!(request.specialist, "model-designer");
    assert_eq!(last(&mut h, CreationStep::MeasureMedia), StepState::Done);
    let detail = progress(&h.all())
        .into_iter()
        .rev()
        .find(|progress| {
            progress.step == CreationStep::MeasureMedia && progress.state == StepState::Done
        })
        .and_then(|progress| progress.detail);
    assert_eq!(detail.as_deref(), Some("lyria-3-clip-preview: 30.8 s"));
    // The record: a measurement, by the bare name, no shortfall.
    let record = kept(&h, "lyria-3-clip-preview").unwrap();
    let probe = record.probe.unwrap();
    assert_eq!((probe.asked, probe.made), (2.0, 30.8));
    assert_eq!(record.seconds, None);
    // The designer is told, and its desk holds to it.
    let contracts = request
        .context
        .iter()
        .find(|(input, _)| input == "contracts")
        .map(|(_, text)| serde_json::from_str::<Value>(text).unwrap())
        .unwrap();
    assert_eq!(
        contracts["limits"],
        json!({"lyria-3-clip-preview": {"seconds": 30.8}})
    );
    let site = crate::context_mcp::ContextSite {
        project: h.rig.project.root.clone(),
        run: task.0.clone(),
    };
    let check = |seconds: u32| {
        let args = json!({"model": {"kinds": [track(seconds)]}});
        let answer = crate::context_mcp::call(&site, "check_model", &args);
        let text = answer["content"][0]["text"].as_str().unwrap();
        serde_json::from_str::<Value>(text).unwrap()
    };
    assert_eq!(check(60)["ok"], false);
    assert_eq!(check(30)["ok"], true);
    let answer = json!({"verdict": "approve", "kinds": [track(60)], "findings": []});
    finish(&h, &task, TaskStatus::Succeeded, &answer.to_string());
    let (_, messages) = project_agent_opened(&mut h);
    let said = format!("{messages:?}");
    assert!(said.contains("/parts/0/spec/seconds"), "{said}");
    h.stop();
}

#[test]
fn what_a_sample_made_is_never_landed_or_kept() {
    let models = vec![
        crate::tests::kinds::muse(),
        crate::tests::media_lands::lyria(),
    ];
    let mut h = accepted_with(UserSettings::default(), models);
    let sample = h.task_started();
    sampled(&h, &sample, 30.8);
    let _designer = h.task_started();
    let root = h.rig.project.root.clone();
    let mut files = vec![root];
    let mut found = Vec::new();
    while let Some(dir) = files.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            match entry.path().is_dir() {
                true => files.push(entry.path()),
                false => found.push(entry.path()),
            }
        }
    }
    let audio: Vec<_> = found
        .iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "wav"))
        .collect();
    assert!(audio.is_empty(), "{audio:?}");
    let items = h
        .rig
        .store
        .inner
        .load_items(&polywright_core::kind::KindId::new("hero").unwrap());
    assert!(items.unwrap_or_default().is_empty());
    h.stop();
}

#[test]
fn a_second_setup_on_the_same_machine_measures_nothing() {
    // The first project's record is in the settings: the model designer is
    // the first task, and no sample is ever asked, of a model measured or
    // of one seen short.
    let mut limits = polywright_core::capability::limits::Limits::new();
    let at = chrono::Utc::now();
    polywright_core::capability::limits::note_probe(
        &mut limits,
        "lyria-3-clip-preview",
        (2.0, 30.8),
        at,
    );
    polywright_core::capability::limits::note_shortfall(&mut limits, "lyria-002", (60.0, 30.0), at);
    let settings = UserSettings {
        limits,
        ..UserSettings::default()
    };
    let models = vec![
        crate::tests::kinds::muse(),
        crate::tests::media_lands::lyria(),
        lyria_two(),
    ];
    let mut h = accepted_with(settings, models);
    let task = h.task_started();
    assert_eq!(
        h.rig.backend.started_task(&task).specialist,
        "model-designer"
    );
    assert_eq!(sampled_models(&h), Vec::<String>::new());
    assert!(
        progress(&h.all())
            .iter()
            .all(|progress| progress.step != CreationStep::MeasureMedia)
    );
    h.stop();
}

#[test]
fn a_sample_that_fails_records_nothing_says_so_and_never_stops_the_setup() {
    // Two music models, sampled together. One's run fails, the other's
    // makes a clip no longer than it was asked; the step says what came of
    // each, the model that failed has no record, and the designer starts
    // once both are in.
    let models = vec![
        crate::tests::kinds::muse(),
        crate::tests::media_lands::lyria(),
        lyria_two(),
    ];
    let mut h = accepted_with(UserSettings::default(), models);
    let (first, second) = (h.task_started(), h.task_started());
    let (broken, fine) = match sampled_model(&h, &first).as_str() {
        "lyria-3-clip-preview" => (first, second),
        _ => (second, first),
    };
    h.rig.backend.wait_started(2);
    assert_eq!(sampled_models(&h).len(), 2, "sampled together");
    finish(
        &h,
        &broken,
        TaskStatus::Failed {
            message: "refused".to_string(),
        },
        "refused",
    );
    // One still out: the designer waits.
    assert_eq!(last(&mut h, CreationStep::MeasureMedia), StepState::Running);
    assert_eq!(h.rig.backend.started().len(), 2);
    sampled(&h, &fine, 2.0);
    let designer = h.task_started();
    assert_eq!(
        h.rig.backend.started_task(&designer).specialist,
        "model-designer"
    );
    let detail = progress(&h.all())
        .into_iter()
        .rev()
        .find(|progress| {
            progress.step == CreationStep::MeasureMedia && progress.state == StepState::Done
        })
        .and_then(|progress| progress.detail)
        .unwrap();
    assert!(
        detail.contains("not measured (failed: refused)"),
        "{detail}"
    );
    // The one that made what it was asked has a record, and shows no
    // limit; the one that failed has none, and the designer is told of
    // neither.
    let (broken, fine) = (sampled_model(&h, &broken), sampled_model(&h, &fine));
    assert_eq!(kept(&h, &broken), None);
    let record = kept(&h, &fine).unwrap();
    assert_eq!(record.made(), None);
    let request = h.rig.backend.started_task(&designer);
    let contracts = request
        .context
        .iter()
        .find(|(input, _)| input == "contracts")
        .unwrap();
    assert!(contracts.1.contains("\"limits\":{}"), "{}", contracts.1);
    h.stop();
}

#[test]
fn a_sample_with_no_file_or_a_file_that_cannot_be_read_is_not_a_measurement() {
    let models = vec![
        crate::tests::kinds::muse(),
        crate::tests::media_lands::lyria(),
        lyria_two(),
    ];
    let mut h = accepted_with(UserSettings::default(), models);
    let (first, second) = (h.task_started(), h.task_started());
    // One hands back nothing; the other hands back bytes that are no sound.
    crate::tests::media_lands::finish(&h, &first, "", Vec::new());
    h.rig.backend.inner.on_run_file(Ok(b"not a sound".to_vec()));
    crate::tests::media_lands::finish(
        &h,
        &second,
        "",
        vec![crate::tests::media_lands::the_wav(5.0)],
    );
    let _designer = h.task_started();
    let detail = progress(&h.all())
        .into_iter()
        .rev()
        .find(|progress| {
            progress.step == CreationStep::MeasureMedia && progress.state == StepState::Done
        })
        .and_then(|progress| progress.detail)
        .unwrap();
    assert!(detail.contains("(it made no file)"), "{detail}");
    assert!(detail.contains("its file couldn't be read"), "{detail}");
    let limits = h.rig.settings.inner.load().unwrap().limits;
    assert!(limits.is_empty(), "{limits:?}");
    h.stop();
}

#[test]
fn a_sample_that_cannot_start_records_nothing_and_setup_goes_on_to_say_what_fails_next() {
    let mut rig = Rig::with(
        vec![calls(vec![call("p", PROPOSE_PROJECT, sketched())])],
        Vec::new(),
        BackendStatus::NotInstalled {
            hint: "brew install leviath".to_string(),
        },
    )
    .without_state();
    rig.catalog.model_designer.graph = json!({"stages": ["design"]});
    rig.backend.inner.on_models(Ok(vec![
        crate::tests::kinds::muse(),
        crate::tests::media_lands::lyria(),
    ]));
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A small game");
    accept_proposal(&mut h, &creator);
    project_agent_opened(&mut h);
    assert_eq!(last(&mut h, CreationStep::MeasureMedia), StepState::Done);
    assert_eq!(
        last(&mut h, CreationStep::DesignModel),
        StepState::Failed(NO_MODEL.to_string())
    );
    assert!(h.rig.settings.inner.load().unwrap().limits.is_empty());
    h.stop();
}
