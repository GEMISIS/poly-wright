//! Measuring the media models: the sample task's graph, which models are
//! sampled, and what each sample comes to. The setup it is part of is
//! tested end to end with the model designer ([`crate::model_design`]).

use leviath_runtime::spec::graph::RunGraph;
use leviath_runtime::spec::issues::SpecPath;
use polywright_core::capability::ModelInfo;
use polywright_core::settings::SettingsStore;
use polywright_core::task::{RunOutput, TaskRecord};

use super::*;
use crate::tests::kinds::muse;
use crate::tests::media_lands::lyria;
use crate::tests::records::task;
use crate::tests::support::Rig;

fn veo() -> ModelInfo {
    ModelInfo {
        model: "veo-3.1-fast".to_string(),
        output_types: vec!["video/*".to_string()],
        ..lyria()
    }
}

fn one(model: ModelInfo, mime: &str) -> Unmeasured {
    Unmeasured {
        model,
        mime: mime.to_string(),
    }
}

#[test]
fn a_sample_asks_the_shortest_brief_for_what_the_model_makes() {
    assert_eq!(sample_brief("audio/*"), "A two-second test tone.");
    assert_eq!(
        sample_brief("video/*"),
        "A two-second clip of a plain white square."
    );
}

#[test]
fn the_sample_task_is_one_media_stage_on_the_model_routed_to_the_made_region() {
    for (model, mime) in [(lyria(), "audio/*"), (veo(), "video/*")] {
        let graph = definition(&one(model.clone(), mime));
        assert_eq!(graph.id, PROBE);
        let graph = graph.graph;
        // One stage, on the model by its bare name, that makes the family
        // and routes it where a run's result reads it back.
        let stages = graph["stages"].as_array().unwrap();
        assert_eq!(stages.len(), 1);
        assert_eq!(
            stages[0]["model"]["models"],
            json!([{"model": model.model}])
        );
        assert_eq!(stages[0]["output_routing"], json!({ mime: "made" }));
        assert_eq!(stages[0]["output"]["artifacts"][0]["mime_type"], mime);
        let made = graph["layout"]["regions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|region| region["name"] == "made")
            .unwrap();
        assert_eq!(made["accepts"], json!([mime]));
        // And Leviath takes it as it is sent.
        let mut sent = graph.clone();
        sent["layout"]["total_budget_tokens"] = json!(100_000);
        let parsed: RunGraph = serde_json::from_value(sent).expect("Leviath reads the graph");
        let checked = parsed.validate(&SpecPath::root().field("graph"));
        assert!(checked.is_ok(), "{checked:?}");
    }
}

#[test]
fn a_model_sampled_this_session_is_not_sampled_again_whatever_came_of_it() {
    let rig = Rig::new(Vec::new());
    rig.backend
        .inner
        .on_models(Ok(vec![muse(), lyria(), veo()]));
    let unit = rig.unit();
    let names = |unit: &crate::tests::support::Unit| -> Vec<String> {
        unit.service
            .unmeasured()
            .into_iter()
            .map(|one| one.model.model)
            .collect()
    };
    assert_eq!(names(&unit), ["lyria-3-clip-preview", "veo-3.1-fast"]);
    unit.service
        .state()
        .probed
        .insert("lyria-3-clip-preview".to_string());
    assert_eq!(names(&unit), ["veo-3.1-fast"]);
}

#[test]
fn nothing_is_sampled_when_the_models_cannot_be_read() {
    let rig = Rig::new(Vec::new());
    rig.backend
        .inner
        .on_models(Err(polywright_backend::BackendError::Unavailable(
            "down".to_string(),
        )));
    let unit = rig.unit();
    assert_eq!(unit.service.unmeasured(), Vec::<Unmeasured>::new());
}

#[test]
fn a_sample_nobody_waits_for_is_passed_over() {
    let rig = Rig::new(Vec::new());
    let unit = rig.unit();
    // No setup is measuring: an ended sample, or one settled twice, changes
    // nothing.
    let ended = task(1, TaskStatus::Succeeded, &[]);
    unit.service.probe_ended("probe:ghost", &ended);
    unit.service.probe_over("probe:ghost", Ok(30.0));
    assert!(unit.service.user_settings().limits.is_empty());
    assert!(unit.service.state().measuring.is_none());
}

#[test]
fn a_length_that_cannot_be_kept_says_so() {
    let rig = Rig::new(Vec::new());
    let unit = rig.unit();
    // A model measured before (by another project, meanwhile) keeps its
    // record: the line says nothing was kept.
    let at = Utc::now();
    let mut settings = unit.service.user_settings();
    limits::note_probe(
        &mut settings.limits,
        "lyria-3-clip-preview",
        (2.0, 30.8),
        at,
    );
    unit.rig.settings.inner.save(&settings).unwrap();
    let line = unit.service.record_probe("lyria-3-clip-preview", 12.0);
    assert_eq!(
        line,
        "lyria-3-clip-preview: not measured (it already has a record, or made no length)"
    );
    assert_eq!(
        unit.service.record_probe("lyria-002", 32.5),
        "lyria-002: 32.5 s"
    );
    let kept = unit.service.user_settings().limits;
    assert_eq!(kept["lyria-3-clip-preview"].made(), Some(30.8));
    assert_eq!(kept["lyria-002"].made(), Some(32.5));
}

/// A task that made `outputs`, run `run`.
fn made(outputs: Vec<RunOutput>) -> TaskRecord {
    let mut done = task(2, TaskStatus::Succeeded, &[]);
    done.run_id = Some("run_1".to_string());
    done.result = Some(polywright_core::task::TaskResult {
        outputs,
        ..Default::default()
    });
    done
}

fn output(part: bool, mime: &str) -> RunOutput {
    RunOutput {
        name: "audio-1.wav".to_string(),
        path: "audio-1.wav".to_string(),
        mime: mime.to_string(),
        sha256: Some("abc".to_string()),
        size: None,
        part,
    }
}

#[test]
fn a_samples_length_is_read_from_the_file_its_run_handed_back_or_why_not() {
    let rig = Rig::new(Vec::new());
    let unit = rig.unit();
    let seconds = |done: &TaskRecord| unit.service.sample_seconds(done, "audio/*");
    // A run that failed, or made no sound, or never ran, has no length.
    let failed = task(
        1,
        TaskStatus::Failed {
            message: "no".to_string(),
        },
        &[],
    );
    assert_eq!(seconds(&failed), Err("failed: no".to_string()));
    assert_eq!(
        seconds(&made(Vec::new())),
        Err("it made no file".to_string())
    );
    assert_eq!(
        seconds(&made(vec![output(true, "image/png")])),
        Err("it made no file".to_string())
    );
    let mut unrun = made(vec![output(true, "audio/wav")]);
    unrun.run_id = None;
    assert_eq!(seconds(&unrun), Err("it made no file".to_string()));
    // A file the backend can't give.
    let held = made(vec![output(true, "audio/wav")]);
    let lost = seconds(&held).unwrap_err();
    assert!(lost.starts_with("its file couldn't be fetched"), "{lost}");
    // A file that is no sound.
    unit.rig.backend.inner.on_run_file(Ok(b"nothing".to_vec()));
    let unread = seconds(&held).unwrap_err();
    assert!(unread.starts_with("its file couldn't be read"), "{unread}");
    // A file handed back by name is fetched by name; its length is read.
    let named = made(vec![output(false, "audio/wav")]);
    let rig = Rig::new(Vec::new());
    rig.backend
        .inner
        .on_run_file(Ok(crate::tests::wrong_files::wav(3.0)));
    let other = rig.unit();
    assert_eq!(other.service.sample_seconds(&named, "audio/*"), Ok(3.0));
}

#[test]
fn a_record_that_cannot_be_saved_is_said() {
    let rig = Rig::new(Vec::new());
    let unit = rig.unit();
    unit.rig.settings.fail.set("save");
    let line = unit.service.record_probe("lyria-002", 32.5);
    assert_eq!(line, "lyria-002: 32.5 s");
    let said = unit.events();
    assert!(
        said.iter().any(|event| matches!(event,
            polywright_core::Event::Notice { text, .. }
                if text.starts_with("Could not save your settings"))),
        "{said:?}"
    );
}
