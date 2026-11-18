//! A length asked between what the music models set up make is refused
//! before it is paid for again (live run 10: the clip model made about
//! 30 s, the pro model 55 to 63 s of a 45 s ask, and twelve paid takes
//! landed nothing).

use polywright_core::capability::ModelInfo;
use polywright_core::capability::limits::{Limits, note_take};
use polywright_core::clock::Timestamp;
use polywright_core::conversation::MessageContent;
use polywright_core::settings::{SettingsStore, UserSettings};
use serde_json::json;

use super::kinds::*;
use super::media_lands::{
    composer, composing_agent, ended, finish, lyria, passed, the_wav, timed_sound_of,
};
use super::support::*;
use super::wrong_files::wav;

/// The second music model, which makes more than a short ask.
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

/// The clip model recorded at 30.8 s of 60 asked.
fn clip_short() -> UserSettings {
    let mut limits = Limits::new();
    note_take(
        &mut limits,
        "lyria-3-clip-preview",
        (60.0, 30.8),
        Timestamp::now(),
    );
    UserSettings {
        limits,
        ..UserSettings::default()
    }
}

/// The text of the report posted when repairing stopped.
fn report(h: &mut Harness) -> String {
    let posted = h.message("the report", &|content| {
        matches!(content, MessageContent::Notice { text, .. }
            if text.contains("could not be made to its contract"))
    });
    let MessageContent::Notice { text, .. } = posted.content else {
        unreachable!();
    };
    text
}

#[test]
fn a_first_take_too_long_that_leaves_no_model_reaching_the_ask_ends_with_the_report() {
    let models = vec![muse(), lyria(), pro()];
    let mut h = composing_agent(
        &timed_sound_of(45),
        clip_short(),
        &[],
        (two_makers(), models),
    );
    let task = h.task_started();
    // The run's record says the pro model answered.
    h.rig
        .backend
        .inner
        .on_answered_models(Ok(Some(vec!["lyria-3-pro-preview".to_string()])));
    h.rig.backend.inner.on_run_file(Ok(wav(55.0)));
    finish(&h, &task, &passed("A 45 s loop."), vec![the_wav(55.0)]);
    let text = report(&mut h);
    // The take taught what the pro model makes, so no model set up reaches
    // 45 s: no repair is paid for, and the report says what each makes.
    assert!(
        text.contains(
            ": no repair could be sent, and repairing stopped: Not started, so nothing was \
             spent: sound/whispering-gate-theme's audio at /seconds: expected a sound of at most \
             30.8 s or of at least 55 s: no model connected that makes it makes a length \
             between, found 45 s."
        ),
        "{text}"
    );
    // One full stop ends the reason, however it was said.
    assert!(
        text.contains(
            "lyria-3-clip-preview makes up to 30.8 s; lyria-3-pro-preview makes 55 s or \
             more.\n\nWhat was asked"
        ),
        "{text}"
    );
    assert_eq!(h.rig.backend.started().len(), 1, "no repair was sent");
    let limits = h.rig.settings.inner.load().unwrap().limits;
    assert_eq!(limits["lyria-3-pro-preview"].least(), Some(55.0));
    h.stop();
}

#[test]
fn a_repair_that_misses_a_length_its_model_landed_before_says_so_when_it_stops() {
    // Live run 11: the pro model had made 48.17 s of 45 s; its next take
    // of 45 s came back at 62.667 s.
    let mut settings = clip_short();
    note_take(
        &mut settings.limits,
        "lyria-3-pro-preview",
        (45.0, 48.17),
        Timestamp::now(),
    );
    let models = vec![muse(), lyria(), pro()];
    let mut h = composing_agent(&timed_sound_of(45), settings, &[], (two_makers(), models));
    let task = h.task_started();
    let pro_answered = Ok(Some(vec!["lyria-3-pro-preview".to_string()]));
    h.rig.backend.inner.on_answered_models(pro_answered);
    h.rig.backend.inner.on_run_file(Ok(wav(62.667)));
    finish(&h, &task, &passed("A 45 s loop."), vec![the_wav(62.667)]);
    // The miss the landed take shows wrong is variance, not kept: the
    // repair is sent, not refused up front.
    let repair = h.task_started();
    let limits = h.rig.settings.inner.load().unwrap().limits;
    let kept = &limits["lyria-3-pro-preview"];
    assert_eq!(kept.least(), None);
    assert!(kept.reached(45.0).is_some());
    // The repair misses the same way on the same model: the loop ends, and
    // the report says the model made this length before.
    h.rig.backend.inner.on_run_file(Ok(wav(62.667)));
    finish(&h, &repair, &passed("A 45 s loop."), vec![the_wav(62.667)]);
    let text = report(&mut h);
    assert!(
        text.contains(
            "lyria-3-pro-preview made this length before (48.2 s when asked for 45 s) and \
             missed it this time."
        ),
        "{text}"
    );
    assert_eq!(h.rig.backend.started().len(), 2, "one repair was sent");
    h.stop();
}

/// The clip model recorded at 30.8 s of 60 asked, the pro one at 55 s of
/// 45: what the first take of live run 10 would have taught.
fn both_recorded() -> UserSettings {
    let mut settings = clip_short();
    note_take(
        &mut settings.limits,
        "lyria-3-pro-preview",
        (45.0, 55.0),
        Timestamp::now(),
    );
    settings
}

#[test]
fn a_fresh_ask_between_two_recorded_models_is_refused_up_front_and_nothing_starts() {
    let models = vec![muse(), lyria(), pro()];
    let mut h = composing_agent(
        &timed_sound_of(45),
        both_recorded(),
        &[],
        (two_makers(), models),
    );
    h.turn_finished();
    let (said, is_error) = result_of(&h.requests(2)[1], "d");
    assert!(is_error, "{said}");
    assert!(
        said.contains(
            ". lyria-3-clip-preview makes up to 30.8 s; lyria-3-pro-preview makes 55 s or \
             more. sound/whispering-gate-theme's own field `seconds` sets its audio's seconds"
        ),
        "{said}"
    );
    assert!(h.rig.backend.started().is_empty());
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
fn a_model_recorded_too_long_is_passed_over_for_one_that_reaches_and_the_task_says_which() {
    let models = vec![muse(), lyria(), pro(), third()];
    let mut h = composing_agent(
        &timed_sound_of(45),
        both_recorded(),
        &[],
        (two_makers(), models),
    );
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    let stages = request.graph["stages"].as_array().unwrap();
    let compose = stages.iter().find(|s| s["name"] == "compose").unwrap();
    assert_eq!(compose["model"]["models"], json!([{"model": "lyria-002"}]));
    h.rig.backend.inner.on_run_file(Ok(wav(45.0)));
    finish(&h, &task, &passed("A 45 s loop."), vec![the_wav(45.0)]);
    let record = ended(&mut h, &task);
    assert_eq!(
        record.result.unwrap().notes[0],
        "lyria-3-clip-preview makes up to 30.8 s and lyria-3-pro-preview makes 55 s or \
         more; 45 s was asked, so the run left them out and started on lyria-002."
    );
    let kept = record.landing.unwrap().items.unwrap().passed_over.unwrap();
    assert_eq!(kept.long, [("lyria-3-pro-preview".to_string(), 55_000)]);
    h.stop();
}

#[test]
fn a_joined_part_too_long_or_too_short_teaches_nothing_of_the_model() {
    // A part joined from segments is PolyWright's, not one take of the
    // model: missing its length says nothing of what the model makes.
    for made in [70.0, 30.0] {
        let models = vec![muse(), lyria()];
        let settings = UserSettings::default();
        let mut h = composing_agent(&timed_sound_of(60), settings, &[], (composer(), models));
        let task = h.task_started();
        let workdir = h.rig.backend.started_task(&task).workdir;
        let folder = workdir
            .join(crate::context_mcp::JOINED)
            .join("sound/whispering-gate-theme");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("audio.wav"), wav(made)).unwrap();
        finish(&h, &task, &passed("A 60 s loop."), Vec::new());
        let record = ended(&mut h, &task);
        let notes = record.result.unwrap().notes.join("\n");
        assert!(notes.contains("breaks its contract"), "{notes}");
        let limits = h.rig.settings.inner.load().unwrap().limits;
        assert!(limits.is_empty(), "{made} s: {limits:?}");
        h.stop();
    }
}
