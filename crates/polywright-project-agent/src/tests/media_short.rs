//! A model recorded as too short for the length a part asks is passed over
//! for that run, and the next model of the agent's list that is set up
//! runs (live run 9: the clip model made 30 s whatever was asked, and the
//! second music model never ran).

use polywright_backend::TaskRequest;
use polywright_core::capability::ModelInfo;
use polywright_core::capability::limits::{Limits, note_take};
use polywright_core::clock::Timestamp;
use polywright_core::settings::UserSettings;
use polywright_core::task::{TaskRecord, TaskStatus};
use serde_json::{Value, json};

use super::kinds::*;
use super::media_lands::{
    composer, composing_agent, ended, finish, lyria, passed, seen_limit, the_wav, timed_sound,
    timed_sound_of,
};
use super::support::*;
use super::wrong_files::wav;

/// What a refusal up front ends with: who sets the length for the item,
/// and how it is changed.
const SET_BY: &str = " sound/whispering-gate-theme's own field `seconds` sets its audio's \
    seconds: to change it for sound/whispering-gate-theme, save that field, then have its audio \
    made again.";

/// The second music model, which makes as long a piece as is asked.
fn pro() -> ModelInfo {
    ModelInfo {
        model: "lyria-3-pro-preview".to_string(),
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

/// `limits` with each of `seen` (model, seconds made) recorded short of 60 s.
fn seen_short(seen: &[(&str, f64)]) -> UserSettings {
    let mut limits = Limits::new();
    for (model, made) in seen {
        note_take(&mut limits, model, (60.0, *made), Timestamp::now());
    }
    UserSettings {
        limits,
        ..UserSettings::default()
    }
}

/// The models a request's compose stage lists, in order.
fn compose_models(request: &TaskRequest) -> Vec<String> {
    let stages = request.graph["stages"].as_array().unwrap();
    let stage = stages.iter().find(|s| s["name"] == "compose").unwrap();
    let models = stage["model"]["models"].as_array().unwrap();
    models
        .iter()
        .map(|entry: &Value| entry["model"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn the_next_model_runs_when_the_first_is_recorded_short_of_the_ask_and_the_task_says_why() {
    let settings = seen_short(&[("lyria-3-clip-preview", 30.8)]);
    let models = vec![muse(), lyria(), pro()];
    let mut h = composing_agent(&timed_sound(), settings, &[], (two_makers(), models));
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    assert_eq!(compose_models(&request), ["lyria-3-pro-preview"]);
    h.rig.backend.inner.on_run_file(Ok(wav(60.0)));
    finish(&h, &task, &passed("A 60 s loop."), vec![the_wav(60.0)]);
    let record = ended(&mut h, &task);
    assert_eq!(record.status, TaskStatus::Succeeded);
    assert_eq!(
        record.result.unwrap().notes[0],
        "lyria-3-clip-preview makes up to 30.8 s; 60 s was asked, so the run left it out and \
         started on lyria-3-pro-preview."
    );
    h.stop();
}

/// A third music model, with no record.
fn third() -> ModelInfo {
    ModelInfo {
        model: "lyria-002".to_string(),
        ..lyria()
    }
}

#[test]
fn a_shortfall_after_a_pass_over_is_laid_to_the_model_that_ran_and_not_the_one_left_out() {
    let settings = seen_short(&[("lyria-3-clip-preview", 30.8)]);
    let models = vec![muse(), lyria(), pro()];
    let mut h = composing_agent(&timed_sound(), settings, &[], (two_makers(), models));
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    assert_eq!(compose_models(&request), ["lyria-3-pro-preview"]);
    // The pro model comes back at 45 s, short of 60: that is its record.
    h.rig.backend.inner.on_run_file(Ok(wav(45.0)));
    h.rig
        .backend
        .inner
        .on_answered_models(Ok(Some(vec!["lyria-3-pro-preview".to_string()])));
    finish(&h, &task, &passed("A 60 s loop."), vec![the_wav(45.0)]);
    let record = ended(&mut h, &task);
    assert_eq!(seen_limit(&h, "lyria-3-pro-preview"), Some((60.0, 45.0)));
    assert_eq!(seen_limit(&h, "lyria-3-clip-preview"), Some((60.0, 30.8)));
    // What was passed over is kept with the task's record.
    let kept = record.landing.unwrap().items.unwrap().passed_over.unwrap();
    assert_eq!(kept.started, "lyria-3-pro-preview");
    assert_eq!(kept.gone, [("lyria-3-clip-preview".to_string(), 30_800)]);
    h.stop();
}

#[test]
fn when_every_listed_model_is_recorded_short_the_run_goes_to_one_that_is_not() {
    let settings = seen_short(&[
        ("lyria-3-clip-preview", 30.8),
        ("lyria-3-pro-preview", 45.0),
    ]);
    let models = vec![muse(), lyria(), pro(), third()];
    let mut h = composing_agent(&timed_sound(), settings, &[], (two_makers(), models));
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    assert_eq!(compose_models(&request), ["lyria-002"]);
    h.rig.backend.inner.on_run_file(Ok(wav(60.0)));
    finish(&h, &task, &passed("A 60 s loop."), vec![the_wav(60.0)]);
    let record = ended(&mut h, &task);
    assert_eq!(
        record.result.unwrap().notes[0],
        "lyria-3-clip-preview makes up to 30.8 s and lyria-3-pro-preview makes up to 45 s; \
         60 s was asked, so the run left them out and started on lyria-002."
    );
    h.stop();
}

#[test]
fn every_maker_set_up_recorded_short_is_refused_up_front_with_three_named() {
    let seen = [
        ("lyria-3-clip-preview", 30.8),
        ("lyria-3-pro-preview", 45.0),
        ("lyria-002", 20.0),
    ];
    let models = vec![muse(), lyria(), pro(), third()];
    let mut h = composing_agent(
        &timed_sound(),
        seen_short(&seen),
        &[],
        (two_makers(), models),
    );
    h.turn_finished();
    let (said, is_error) = result_of(&h.requests(2)[1], "d");
    assert!(is_error, "{said}");
    assert!(
        said.ends_with(&format!(
            "lyria-3-clip-preview makes up to 30.8 s; lyria-3-pro-preview makes up to 45 s; \
             lyria-002 makes up to 20 s.{SET_BY}"
        )),
        "{said}"
    );
    assert!(h.rig.backend.started().is_empty());
    h.stop();
}

#[test]
fn an_agent_whose_saved_stage_routes_nothing_is_refused_by_the_stage_a_dispatch_would_run() {
    // The saved compose stage routes nothing and declares no artifacts, and
    // the part takes mpeg first while the one model set up writes wav: the
    // dispatch's routing finds the stage, and the sound family is the one
    // the part takes, so the only maker, recorded short, is held to.
    let sound = timed_sound().replace(
        r#"accepts = ["audio/*"]"#,
        r#"accepts = ["audio/mpeg", "audio/wav"]"#,
    );
    let wav_only = ModelInfo {
        output_types: vec!["text/*".to_string(), "audio/wav".to_string()],
        ..lyria()
    };
    let settings = seen_short(&[("lyria-3-clip-preview", 30.8)]);
    let models = vec![muse(), wav_only];
    let mut h = composing_agent(&sound, settings, &[], (composer(), models));
    h.turn_finished();
    let (said, is_error) = result_of(&h.requests(2)[1], "d");
    assert!(is_error, "{said}");
    assert!(
        said.starts_with("Not started, so nothing was spent: ")
            && said.ends_with(&format!(
                ". lyria-3-clip-preview makes up to 30.8 s.{SET_BY}"
            )),
        "{said}"
    );
    assert!(h.rig.backend.started().is_empty());
    h.stop();
}

#[test]
fn a_shorter_ask_the_first_model_can_meet_runs_on_the_first_model_and_says_nothing() {
    let settings = seen_short(&[("lyria-3-clip-preview", 30.8)]);
    let models = vec![muse(), lyria(), pro()];
    let mut h = composing_agent(&timed_sound_of(30), settings, &[], (two_makers(), models));
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    assert_eq!(
        compose_models(&request),
        ["lyria-3-clip-preview", "lyria-3-pro-preview"]
    );
    h.rig.backend.inner.on_run_file(Ok(wav(30.8)));
    finish(&h, &task, &passed("A 30 s loop."), vec![the_wav(30.8)]);
    let record = ended(&mut h, &task);
    let notes = record.result.unwrap().notes;
    assert!(
        notes.iter().all(|note| !note.contains("left it out")),
        "{notes:?}"
    );
    h.stop();
}

#[test]
fn every_maker_recorded_short_is_refused_up_front_naming_each_and_what_it_reached() {
    let settings = seen_short(&[
        ("lyria-3-clip-preview", 30.8),
        ("lyria-3-pro-preview", 45.0),
    ]);
    let models = vec![muse(), lyria(), pro()];
    let mut h = composing_agent(&timed_sound(), settings, &[], (two_makers(), models));
    h.turn_finished();
    let (said, is_error) = result_of(&h.requests(2)[1], "d");
    assert!(is_error, "{said}");
    assert!(
        said.ends_with(&format!(
            "lyria-3-clip-preview makes up to 30.8 s; lyria-3-pro-preview makes up to 45 s.\
             {SET_BY}"
        )),
        "{said}"
    );
    assert!(h.rig.backend.started().is_empty());
    h.stop();
}

#[test]
fn a_repair_refused_for_its_length_reports_who_sets_the_length_once() {
    // The one music model comes back short: it is recorded, so the repair
    // is refused before it starts, and the report says who sets the length
    // once, beside what the attempt was held to, not again in why it
    // stopped.
    let models = vec![muse(), lyria()];
    let only = (composer(), models);
    let mut h = composing_agent(&timed_sound(), UserSettings::default(), &[], only);
    let task = h.task_started();
    h.rig.backend.inner.on_run_file(Ok(wav(30.8)));
    h.rig
        .backend
        .inner
        .on_answered_models(Ok(Some(vec!["lyria-3-clip-preview".to_string()])));
    finish(&h, &task, &passed("A 60 s loop."), vec![the_wav(30.8)]);
    let report = h.message("the report", &|content| {
        matches!(content, polywright_core::conversation::MessageContent::Notice { text, .. }
            if text.contains("could not be made to its contract"))
    });
    let polywright_core::conversation::MessageContent::Notice { text, .. } = report.content else {
        unreachable!();
    };
    assert!(
        text.contains(
            ": no repair could be sent, and repairing stopped: Not started, so nothing was spent:"
        ),
        "{text}"
    );
    let set_by = "sound/whispering-gate-theme's own field `seconds` sets its audio's seconds";
    assert_eq!(text.matches(set_by).count(), 1, "{text}");
    assert!(
        text.contains(&format!("What sets the values it is held to:\n- {set_by}")),
        "{text}"
    );
    assert!(
        text.contains(
            "- Change the value on sound/whispering-gate-theme: save its field `seconds` with the \
             value wanted"
        ),
        "{text}"
    );
    h.stop();
}

#[test]
fn the_repair_that_follows_a_newly_noted_shortfall_runs_on_the_next_model() {
    let models = vec![muse(), lyria(), pro()];
    let first = (two_makers(), models);
    let mut h = composing_agent(&timed_sound(), UserSettings::default(), &[], first);
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    assert_eq!(
        compose_models(&request),
        ["lyria-3-clip-preview", "lyria-3-pro-preview"]
    );
    // The clip model comes back at 30.8 s: it is recorded, the part is
    // held, and the repair goes out without it.
    h.rig.backend.inner.on_run_file(Ok(wav(30.8)));
    h.rig
        .backend
        .inner
        .on_answered_models(Ok(Some(vec!["lyria-3-clip-preview".to_string()])));
    finish(&h, &task, &passed("A 60 s loop."), vec![the_wav(30.8)]);
    let repair = h.task_started();
    assert_eq!(seen_limit(&h, "lyria-3-clip-preview"), Some((60.0, 30.8)));
    let request = h.rig.backend.started_task(&repair);
    assert!(request.title.starts_with("Repair "), "{}", request.title);
    assert_eq!(compose_models(&request), ["lyria-3-pro-preview"]);
    let record: TaskRecord = ended(&mut h, &task);
    assert!(
        record
            .result
            .unwrap()
            .notes
            .iter()
            .all(|note| !note.contains("left it out"))
    );
    h.stop();
}
