//! A run started without a model reads which was left out and which its
//! stage starts on, in an input of its own (live run 10: the composer's
//! brief and reports named the model the run left out, for takes the next
//! model made).

use polywright_backend::TaskRequest;
use polywright_core::capability::ModelInfo;
use polywright_core::capability::limits::{Limits, note_take};
use polywright_core::clock::Timestamp;
use polywright_core::settings::UserSettings;
use serde_json::{Value, json};

use super::kinds::*;
use super::media_lands::{
    composer, composing_agent, finish, lyria, passed, the_wav, timed_sound, timed_sound_of,
};
use super::wrong_files::wav;
use crate::tasks::failed;

/// What every run with a media stage is told of how its stage moves on.
const RULE: &str = "A stage moves to a later model only if an earlier one cannot make the thing. \
    PolyWright's record of the take, not this run, knows which model made a file: when you name \
    a model, say the stage starts on it, and never guess.";

/// What a run reads when the clip model was left out of a 60 s ask and
/// its compose stage starts on `started`.
fn told(started: &str) -> String {
    format!(
        "lyria-3-clip-preview makes up to 30.8 s; 60 s was asked, so the run left it out and \
         started on {started}. A model the run left out made nothing in it: never credit one \
         with a take. The compose stage starts on {started}, no model after it. {RULE}"
    )
}

/// What a run reads when nothing was left out of its compose stage.
fn starts_on_clip() -> String {
    format!(
        "The compose stage starts on lyria-3-clip-preview, then, in order, \
         lyria-3-pro-preview. {RULE}"
    )
}

/// The second music model, which makes as long a piece as is asked.
fn pro() -> ModelInfo {
    ModelInfo {
        model: "lyria-3-pro-preview".to_string(),
        ..lyria()
    }
}

/// A third music model, with no record.
fn third() -> ModelInfo {
    ModelInfo {
        model: "lyria-002".to_string(),
        ..lyria()
    }
}

/// The composer, its compose stage listing the clip model, then the pro one.
fn two_makers() -> polywright_core::specialist::ProjectSpecialist {
    let mut agent = composer();
    let models = json!([{"model": "lyria-3-clip-preview"}, {"model": "lyria-3-pro-preview"}]);
    agent.graph["stages"][1]["model"]["models"] = models;
    agent
}

/// The clip model recorded at `made` s of 60 asked, when it is.
fn clip_short(made: Option<f64>) -> UserSettings {
    let mut limits = Limits::new();
    if let Some(made) = made {
        note_take(
            &mut limits,
            "lyria-3-clip-preview",
            (60.0, made),
            Timestamp::now(),
        );
    }
    UserSettings {
        limits,
        ..UserSettings::default()
    }
}

/// The `left_out` text `request` hands its run, after checking that the
/// graph it launches takes it as an input bound to a region of its own,
/// hidden from the stage that makes the music.
fn left_out_of(request: &TaskRequest) -> Option<String> {
    let text = request
        .context
        .iter()
        .find(|(name, _)| name == "left_out")
        .map(|(_, text)| text.clone())?;
    let graph = &request.graph;
    let inputs = graph["inputs"].as_array().unwrap();
    let input = inputs.iter().find(|input| input["name"] == "left_out");
    let input = input.unwrap_or_else(|| panic!("{:#}", graph["inputs"]));
    assert_eq!(input["binds"], json!([{"region": "left_out"}]));
    let regions = graph["layout"]["regions"].as_array().unwrap();
    assert!(regions.iter().any(|region| region["name"] == "left_out"));
    let stages = graph["stages"].as_array().unwrap();
    let compose = stages
        .iter()
        .find(|stage| stage["name"] == "compose")
        .unwrap();
    let hidden: Vec<&Value> = compose["hide"].as_array().into_iter().flatten().collect();
    assert!(hidden.contains(&&json!("left_out")), "{compose:#}");
    // Nothing of it rides in the item list.
    let items = request.context.iter().find(|(name, _)| name == "items");
    assert!(items.is_none_or(|(_, items)| !items.contains("left out")));
    Some(text)
}

#[test]
fn a_run_started_without_a_model_reads_which_was_left_out_and_where_its_stage_starts() {
    let models = vec![muse(), lyria(), pro()];
    let settings = clip_short(Some(30.8));
    let mut h = composing_agent(&timed_sound(), settings, &[], (two_makers(), models));
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    // The saved composer declares no `left_out` input: the launch does.
    assert_eq!(
        left_out_of(&request).as_deref(),
        Some(told("lyria-3-pro-preview").as_str())
    );
    h.stop();
}

#[test]
fn a_repair_started_without_a_model_reads_the_same() {
    // The clip model comes back at 30.8 s: it is recorded, and the repair
    // goes out without it, and says so to its run.
    let models = vec![muse(), lyria(), pro()];
    let settings = clip_short(None);
    let mut h = composing_agent(&timed_sound(), settings, &[], (two_makers(), models));
    let task = h.task_started();
    // Nothing was left out, so it reads where its stage starts and no more.
    assert_eq!(
        left_out_of(&h.rig.backend.started_task(&task)).as_deref(),
        Some(starts_on_clip().as_str())
    );
    h.rig.backend.inner.on_run_file(Ok(wav(30.8)));
    // The run's record says the clip model answered its compose stage.
    h.rig
        .backend
        .inner
        .on_answered_models(Ok(Some(vec!["lyria-3-clip-preview".to_string()])));
    finish(&h, &task, &passed("A 60 s loop."), vec![the_wav(30.8)]);
    let repair = h.task_started();
    let request = h.rig.backend.started_task(&repair);
    assert!(request.title.starts_with("Repair "), "{}", request.title);
    assert_eq!(
        left_out_of(&request).as_deref(),
        Some(told("lyria-3-pro-preview").as_str())
    );
    h.stop();
}

#[test]
fn a_task_started_again_reads_what_its_own_run_left_out() {
    // The pro model's provider couldn't serve it: the task starts again,
    // the clip model still left out, now on the third.
    let models = vec![muse(), lyria(), pro(), third()];
    let settings = clip_short(Some(30.8));
    // Its part is for music, as a task started again needs to know what
    // to mark the gone model unfit for.
    let sound = timed_sound().replace(
        "accepts = [\"audio/*\"]",
        "accepts = [\"audio/*\"]\npurpose = \"music\"",
    );
    assert_ne!(sound, timed_sound());
    // And its compose stage routes the music it makes, as a design's does.
    let mut agent = two_makers();
    let routed = crate::made::route(&mut agent.graph, &models, &["audio/*".to_string()]);
    assert_eq!(routed, ["compose"]);
    let mut h = composing_agent(&sound, settings, &[], (agent, models));
    let first = h.task_started();
    assert_eq!(
        left_out_of(&h.rig.backend.started_task(&first)).as_deref(),
        Some(told("lyria-3-pro-preview").as_str())
    );
    let gone = "API error: [model-unavailable] HTTP 404 Not Found [every route failed: \
        google/lyria-3-pro-preview (model-unavailable)]";
    h.rig.backend.emit(
        &first,
        polywright_backend::TaskEvent::Finished {
            task: first.clone(),
            status: failed(gone.to_string()),
            result: None,
        },
    );
    let again = h.rig.backend.wait_started(2)[1].clone();
    assert_eq!(
        left_out_of(&again).as_deref(),
        Some(told("lyria-002").as_str())
    );
    h.stop();
}

#[test]
fn a_run_nothing_was_left_out_of_reads_where_its_stage_starts_and_nothing_of_a_model_left_out() {
    // The clip model makes up to 30.8 s; 20 s asked is within its reach.
    let models = vec![muse(), lyria(), pro()];
    let settings = clip_short(Some(30.8));
    let mut h = composing_agent(&timed_sound_of(20), settings, &[], (two_makers(), models));
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    assert_eq!(
        left_out_of(&request).as_deref(),
        Some(starts_on_clip().as_str())
    );
    h.stop();
}
