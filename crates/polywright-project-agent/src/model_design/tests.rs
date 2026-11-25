//! The model is designed and reviewed before anything is made from it.

use polywright_backend::TaskRequest;
use polywright_backend::tools::PROPOSE_PROJECT;
use polywright_core::TaskId;
use polywright_core::capability::ModelInfo;
use polywright_core::clock::Timestamp;
use polywright_core::conversation::{CreatorMode, MessageContent, NoticeTone};
use polywright_core::settings::UserSettings;
use polywright_core::setup::BackendStatus;
use polywright_core::store::{ItemStore, StateStore};
use polywright_core::task::TaskStatus;
use polywright_core::worker::{CreationStep, StepState};
use serde_json::{Value, json};

use super::*;
use crate::tests::creator::{
    accept_proposal, creator_rig, progress, project_agent_opened, start_creator,
};
use crate::tests::following::finish;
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
fn a_fresh_machine_designs_the_model_at_once_with_no_ceiling_for_its_media_models() {
    // Live setup 2026-11-10: samples of five media models held the model
    // designer back five and a half minutes and made nothing. Nothing is
    // measured now: the designer is the first task once the configuration
    // is saved, a model with no record gives no ceiling, and 60 s of music
    // passes its check until a shortfall teaches otherwise.
    let models = vec![
        crate::tests::kinds::muse(),
        crate::tests::media_lands::lyria(),
    ];
    let (mut h, task) = designing_with(UserSettings::default(), models);
    let request = h.rig.backend.started_task(&task);
    assert_eq!(request.specialist, "model-designer");
    assert_eq!(h.rig.backend.started().len(), 1);
    assert_eq!(last(&mut h, CreationStep::SaveConfig), StepState::Done);
    assert_eq!(last(&mut h, CreationStep::DesignModel), StepState::Running);
    let contracts = request
        .context
        .iter()
        .find(|(input, _)| input == "contracts")
        .map(|(_, text)| serde_json::from_str::<Value>(text).unwrap())
        .unwrap();
    assert_eq!(contracts["limits"], json!({}));
    let site = crate::context_mcp::ContextSite {
        project: h.rig.project.root.clone(),
        run: task.0.clone(),
    };
    let args = json!({"model": {"kinds": [track(60)]}});
    let answer = crate::context_mcp::call(&site, "check_model", &args);
    let text = answer["content"][0]["text"].as_str().unwrap();
    assert_eq!(serde_json::from_str::<Value>(text).unwrap()["ok"], true);
    h.stop();
}

#[test]
fn the_designer_is_told_what_each_model_makes_and_a_length_over_it_is_refused() {
    // The second project on a machine whose first saw Lyria make 30.8 s
    // of 60 asked: the designer is told so, as structured JSON in its
    // contracts; its desk carries the ceiling, so its own check_model
    // refuses 60 s of music and accepts 30; and a model it hands back as
    // approved with 60 s is caught by PolyWright's check all the same.
    let mut limits = polywright_core::capability::limits::Limits::new();
    polywright_core::capability::limits::note_take(
        &mut limits,
        "lyria-3-clip-preview",
        (60.0, 30.8),
        Timestamp::now(),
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
    // Past ten segments of 30.8 s joined, refused; 60 s is two.
    let refused = check(400);
    assert_eq!(refused["ok"], false, "{refused}");
    let problem = refused["problems"][0].as_str().unwrap();
    assert!(
        problem.contains("at /parts/0/spec/seconds: expected a sound of at most 308 s"),
        "{problem}"
    );
    assert!(
        problem.contains("lower seconds to 308 or less, or connect a model"),
        "{problem}"
    );
    assert_eq!(check(30)["ok"], true);
    assert_eq!(check(60)["ok"], true);
    // Approved with 400 s all the same: not approved here.
    let answer = json!({"verdict": "approve", "kinds": [track(400)], "findings": []});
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
        created_at: Timestamp::now(),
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
        never_launched: false,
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
