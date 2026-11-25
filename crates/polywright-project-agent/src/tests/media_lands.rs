//! A media agent's file lands, or its task says what is missing, on the
//! Music Composer of a real project setup: its compose stage made a 744 KB
//! mp3 that Leviath kept, its report stage's answer named no file, and the
//! task said "succeeded, no files changed" with nothing in the project.

use leviath_runtime::spec::graph::RunGraph;
use leviath_runtime::spec::issues::SpecPath;
use polywright_backend::fake::FakeBackendCall;
use polywright_backend::tools::DISPATCH_SPECIALIST;
use polywright_backend::{RunFile, TaskEvent};
use polywright_context::testing::Seed;
use polywright_core::capability::ModelInfo;
use polywright_core::clock::Timestamp;
use polywright_core::decision::AutonomyLevel;
use polywright_core::kind::{KindDef, KindRef};
use polywright_core::settings::UserSettings;
use polywright_core::specialist::{ProjectSpecialist, SPECIALIST_SCHEMA};
use polywright_core::store::StateStore;
use polywright_core::task::{MADE_REGION, RunOutput, TaskDisposition, TaskResult, TaskStatus};
use polywright_core::{Event, TaskId};
use serde_json::{Value, json};

use super::following::running_in;
use super::kinds::*;
use super::support::*;
use super::wrong_files::wav;
use crate::self_check::VERDICT_RULE;
use polywright_core::report::CheckedReport;
use polywright_core::settings::SettingsStore;

/// The project's sound kind, as the setup made it.
pub(crate) const SOUND: &str = r#"
id = "sound"
name = "Sound"
description = "A piece of music, a sound effect or ambience."
[[parts]]
name = "audio"
accepts = ["audio/*"]
[layout]
folder = "sounds"
file = "{id}-{slot}.{ext}"
"#;

/// The bytes of an mp3, as far as its type goes.
const MP3: &[u8] = b"ID3\x04\x00\x00\x00\x00\x00\x00 a forest loop";

/// The hash Leviath keeps the composer's mp3 under, as its run listed it.
const SHA: &str = "c917a8f7a4de";

/// The composer's graph as its creator designed it, trimmed: a brief on
/// Muse Spark, music on Lyria in a stage that routes nothing, and a report
/// that hands back only text.
fn composer_graph() -> Value {
    json!({
        "entry": "brief",
        "inputs": [task_input()],
        "layout": layout(vec![
            pinned("task"),
            pinned("brief"),
            pinned("findings"),
            json!({"name": "conversation", "kind": {"kind": "sliding_window", "max_items": 40}, "budget": "30%"}),
        ]),
        "stages": [
            {"name": "brief", "tools": ["read_file", "context_append"],
             "model": {"models": [{"model": "muse-spark-1.3"}]}},
            {"name": "compose", "tools": [],
             "model": {"models": [{"model": "lyria-3-clip-preview"}]}},
            {"name": "report", "mode": "output", "allow_complete": true,
             "require_output": true, "tools": ["submit_output"],
             "model": {"models": [{"model": "muse-spark-1.3"}]},
             "output": {"format": "markdown",
                        "instructions": "Sections, in order: Composed; File and links."}},
        ],
        "edges": [
            {"name": "compose", "from": "brief", "to": "compose",
             "gate": {"require_regions": ["brief"], "message": "Write the brief."}},
            {"name": "verify", "from": "compose", "to": "report"},
        ],
    })
}

pub(crate) fn composer() -> ProjectSpecialist {
    ProjectSpecialist {
        schema: SPECIALIST_SCHEMA,
        id: "composer".to_string(),
        name: "Music Composer".to_string(),
        description: "Composes level music as Sound items.".to_string(),
        read_only: false,
        focus: None,
        needs: Vec::new(),
        consumes: Vec::new(),
        produces: vec![KindRef {
            kind: kind("sound"),
            slot: Some("audio".to_string()),
        }],
        route: None,
        regions: Vec::new(),
        model_reason: "Lyria makes music.".to_string(),
        graph: composer_graph(),
        stages: Vec::new(),
        roles: Vec::new(),
        created_at: Timestamp::now(),
    }
}

pub(crate) fn lyria() -> ModelInfo {
    ModelInfo {
        provider: "google".to_string(),
        model: "lyria-3-clip-preview".to_string(),
        display_name: None,
        input_types: vec!["text/*".to_string()],
        output_types: vec!["text/*".to_string(), "audio/*".to_string()],
        supports_tools: false,
        context_window: None,
        configured: true,
        pricing: None,
    }
}

/// The setup's slice dispatching the composer on its sound, started.
fn composing() -> (Harness, TaskId) {
    composing_into(SOUND)
}

/// [`composing`], into the sound kind `sound` defines.
fn composing_into(sound: &str) -> (Harness, TaskId) {
    let mut h = composing_with(sound, UserSettings::default());
    let task = h.task_started();
    (h, task)
}

/// The Project Agent asked to compose into the sound kind `sound`
/// defines, autonomously, with the user's `settings` otherwise; the task
/// is started, or refused, by the time the harness is back.
pub(crate) fn composing_with(sound: &str, settings: UserSettings) -> Harness {
    composing_listing(sound, settings, &[])
}

/// [`composing_with`], on a backend whose catalog lists these request
/// parameters for these models.
pub(crate) fn composing_listing(
    sound: &str,
    settings: UserSettings,
    listed: &[(&str, &[&str])],
) -> Harness {
    composing_agent(sound, settings, listed, (composer(), vec![muse(), lyria()]))
}

/// [`composing_listing`], the dispatched agent and the models set up as
/// given.
pub(crate) fn composing_agent(
    sound: &str,
    settings: UserSettings,
    listed: &[(&str, &[&str])],
    (agent, models): (ProjectSpecialist, Vec<ModelInfo>),
) -> Harness {
    let args = json!({
        "specialist": "composer",
        "title": "Slice: sound/whispering-gate-theme",
        "task": "Whispering Gate forest music loop",
        "target": "sound/whispering-gate-theme",
    });
    let rig = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
        reply("Started."),
    ])
    .settings(UserSettings {
        autonomy: AutonomyLevel::Autonomous,
        ..settings
    })
    .with_lander();
    let sound: KindDef = toml::from_str(sound).unwrap();
    rig.store.inner.save_kind(&sound).unwrap();
    rig.store.inner.save_specialist(&agent).unwrap();
    rig.backend.inner.on_models(Ok(models));
    rig.backend.take_parameters(listed);
    std::fs::create_dir_all(rig.project.root.join(".polywright")).unwrap();
    std::fs::write(rig.project.root.join(".polywright/project.toml"), "").unwrap();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Compose the gate's theme");
    h
}

/// [`SOUND`] holding to `audio@1` at 60 s, looping: what live run 16's
/// level music asked.
pub(crate) fn timed_sound() -> String {
    timed_sound_of(60)
}

/// [`timed_sound`] asking `seconds`.
pub(crate) fn timed_sound_of(seconds: u32) -> String {
    format!(
        "{}\ncontract = \"audio@1\"\nspec = {{ seconds = {seconds}, loop = true }}\n[layout]{}",
        SOUND.split("[layout]").next().unwrap(),
        SOUND.split("[layout]").nth(1).unwrap()
    )
}

/// The run ends with `summary` as its answer, handing back `outputs`.
pub(crate) fn finish(h: &Harness, task: &TaskId, summary: &str, outputs: Vec<RunOutput>) {
    running_in(h, task, "Music-Composer-1793005905-57702a5df581", "report");
    h.rig.backend.emit(
        task,
        TaskEvent::Finished {
            task: task.clone(),
            status: TaskStatus::Succeeded,
            result: Some(TaskResult {
                summary: summary.to_string(),
                outputs,
                ..TaskResult::default()
            }),
        },
    );
}

/// A report whose check passed, with `report` its words.
pub(crate) fn passed(report: &str) -> String {
    serde_json::json!({"verdict": "pass", "findings": [], "report": report, "beyond_focus": []})
        .to_string()
}

/// A report whose check failed on `(part, problem, fix)`.
fn failed((part, problem, fix): (&str, &str, &str), report: &str) -> String {
    serde_json::json!({
        "verdict": "fail",
        "findings": [{"part": part, "problem": problem, "fix": fix}],
        "report": report,
        "beyond_focus": [],
    })
    .to_string()
}

/// What Leviath's result reads for the run: the mp3 its compose stage made
/// into PolyWright's region, which the report named nowhere.
fn the_mp3() -> RunOutput {
    RunOutput {
        name: "audio-1.mp3".to_string(),
        path: "audio-1.mp3".to_string(),
        mime: "audio/mpeg".to_string(),
        sha256: Some(SHA.to_string()),
        size: Some(744_583),
        part: true,
    }
}

/// The task's record once it has ended.
pub(crate) fn ended(h: &mut Harness, task: &TaskId) -> polywright_core::task::TaskRecord {
    let task = task.clone();
    h.until("the task ends", &|seen: &[Event]| {
        seen.iter().any(|e| {
            matches!(e, Event::TaskUpdated(record)
                if record.id == task && record.status.is_terminal()
                    && record.result.is_some())
        })
    });
    let saved = h.rig.store.inner.load_tasks().unwrap();
    saved.into_iter().find(|record| record.id == task).unwrap()
}

#[test]
fn the_compose_stage_hands_its_music_back_and_it_lands_in_the_sound_s_audio_slot() {
    let (mut h, task) = composing();
    let request = h.rig.backend.wait_started(1)[0].clone();
    let stage = |name: &str| {
        let stages = request.graph["stages"].as_array().unwrap();
        stages
            .iter()
            .find(|stage| stage["name"] == name)
            .unwrap()
            .clone()
    };
    // What Lyria makes goes where Leviath's result reads it back.
    assert_eq!(
        stage("compose")["output_routing"],
        json!({"audio/*": MADE_REGION})
    );
    let regions = request.graph["layout"]["regions"].as_array().unwrap();
    let made = regions.iter().find(|region| region["name"] == MADE_REGION);
    assert_eq!(made.unwrap()["accepts"], json!(["audio/*"]));
    // Its report is held to the verdict's fields, told of them before its
    // own sections.
    let output = stage("report")["output"].clone();
    assert_eq!(output["schema"], CheckedReport::schema());
    let said = &output["instructions"];
    assert!(said.as_str().unwrap().starts_with(VERDICT_RULE), "{said}");
    // And Leviath takes the graph as it is sent.
    let mut sent = request.graph.clone();
    sent["layout"]["total_budget_tokens"] = json!(100_000);
    let parsed: RunGraph = serde_json::from_value(sent).expect("Leviath reads the graph");
    let checked = parsed.validate(&SpecPath::root().field("graph"));
    assert!(checked.is_ok(), "{checked:?}");
    h.rig.backend.inner.on_run_file(Ok(MP3.to_vec()));
    finish(
        &h,
        &task,
        &passed("## Composed\nWhispering Gate forest music loop."),
        vec![the_mp3()],
    );
    let record = ended(&mut h, &task);
    assert_eq!(record.status, TaskStatus::Succeeded);
    h.until("the task lands", &|seen: &[Event]| {
        seen.iter().any(|e| {
            matches!(e, Event::TaskUpdated(record)
                if record.disposition == TaskDisposition::Landed)
        })
    });
    let root = h.rig.project.root.clone();
    assert_eq!(
        std::fs::read(root.join("sounds/whispering-gate-theme-audio.mp3")).unwrap(),
        MP3
    );
    let sound = polywright_core::item::ItemKey::parse("sound/whispering-gate-theme").unwrap();
    let item = polywright_core::store::ItemStore::load_item(&h.rig.store.inner, &sound)
        .unwrap()
        .unwrap();
    assert_eq!(item.provenance.unwrap().agent.as_deref(), Some("composer"));
    assert!(h.rig.backend.calls().contains(&FakeBackendCall::RunFile {
        run_id: "Music-Composer-1793005905-57702a5df581".to_string(),
        file: RunFile::Blob(SHA.to_string()),
    }));
    h.stop();
}

#[test]
fn the_compose_stage_is_sent_the_sound_s_length_from_its_spec_as_its_duration() {
    // The part holds to audio@1 at 60 s, looping: when its model takes a
    // duration, the stage that makes it is asked for exactly that, and
    // nothing in the design says a number.
    let mut h = composing_listing(
        &timed_sound(),
        UserSettings::default(),
        &[("lyria-3-clip-preview", &["max_tokens", "duration"])],
    );
    let _ = h.task_started();
    let request = h.rig.backend.wait_started(1)[0].clone();
    let stages = request.graph["stages"].as_array().unwrap();
    let params = |name: &str| {
        stages
            .iter()
            .find(|stage| stage["name"] == name)
            .map(|stage| stage["model"]["params"].clone())
            .unwrap()
    };
    assert_eq!(params("compose"), json!({"extra": {"duration": 60.0}}));
    assert_eq!(params("brief"), Value::Null);
    assert_eq!(params("report"), Value::Null);
    // The length is a parameter, not a word in the brief.
    let told = format!(
        "{}\n{}",
        request.instructions,
        request
            .context
            .iter()
            .map(|(name, text)| format!("{name}: {text}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert!(!told.contains("duration"), "{told}");
    h.stop();
}

#[test]
fn a_model_not_known_to_take_a_duration_is_sent_none_and_the_brief_states_the_length() {
    // Lyria's listing names no duration (max_tokens, temperature, top_p,
    // seed, response_format): a provider drops one it is sent, so the stage
    // is sent nothing, and the spec's length is the contract's alone.
    let listed: &[(&str, &[&str])] = &[(
        "lyria-3-clip-preview",
        &[
            "max_tokens",
            "temperature",
            "top_p",
            "seed",
            "response_format",
        ],
    )];
    for listing in [listed, &[]] {
        let mut h = composing_listing(&timed_sound(), UserSettings::default(), listing);
        let _ = h.task_started();
        let request = h.rig.backend.wait_started(1)[0].clone();
        let compose = request.graph["stages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|stage| stage["name"] == "compose")
            .unwrap();
        assert_eq!(compose["model"]["params"], Value::Null);
        h.stop();
    }
}

#[test]
fn a_media_task_whose_run_handed_back_no_file_fails_saying_what_is_missing() {
    let (mut h, task) = composing();
    finish(
        &h,
        &task,
        "## Composed\nExpected sounds/whispering-gate-theme-audio.mp3; file NOT present.",
        Vec::new(),
    );
    let record = ended(&mut h, &task);
    assert_eq!(
        record.status,
        TaskStatus::Failed {
            message: format!(
                "Nothing landed: the run handed back no file, so sound/whispering-gate-theme \
                 got no audio/*. Its workflow made none, or the run kept what it made. {}",
                crate::self_check::NO_VERDICT
            )
        }
    );
    assert!(!h.rig.project.root.join("sounds").exists());
    h.stop();
}

#[test]
fn a_media_task_that_landed_nothing_says_so_first_whatever_its_verdict() {
    let missing = "Nothing landed: the run handed back no file, so \
                   sound/whispering-gate-theme got no audio/*. Its workflow made \
                   none, or the run kept what it made.";
    // A PASS with no file for its slot fails.
    let (mut h, task) = composing();
    finish(&h, &task, &passed("Honestly blocked."), Vec::new());
    let record = ended(&mut h, &task);
    assert_eq!(
        record.status,
        TaskStatus::Failed {
            message: missing.to_string()
        }
    );
    h.stop();
    // A FAIL says what landed before what its own check said.
    let (mut h, task) = composing();
    let blocked = failed(
        ("the music", "Blocked.", "Connect a music model."),
        "No file.",
    );
    finish(&h, &task, &blocked, Vec::new());
    let record = ended(&mut h, &task);
    assert_eq!(
        record.status,
        TaskStatus::Failed {
            message: format!(
                "{missing} The agent's own check of its work failed: the music: Blocked (fix: \
                 Connect a music model)."
            )
        }
    );
    h.stop();
}

#[test]
fn a_report_whose_own_check_failed_fails_the_task_even_when_its_file_landed() {
    let (mut h, task) = composing();
    h.rig.backend.inner.on_run_file(Ok(MP3.to_vec()));
    finish(
        &h,
        &task,
        &failed(
            ("the loop", "It has a gap at 0:30.", "Close the gap."),
            "## Composed\nA loop.",
        ),
        vec![the_mp3()],
    );
    let record = ended(&mut h, &task);
    assert_eq!(
        record.status,
        TaskStatus::Failed {
            message: "The agent's own check of its work failed: the loop: It has a gap at \
                      0:30 (fix: Close the gap)."
                .to_string()
        }
    );
    // Nothing of a failed task lands, so it never says what was kept.
    let summary = record.result.unwrap().summary;
    assert!(!summary.contains("Kept as"), "{summary}");
    h.stop();
}

/// A WAV the run made as its part, `seconds` long, held by the run under
/// a hash of its own.
pub(crate) fn the_wav(seconds: f64) -> RunOutput {
    RunOutput {
        name: "audio-1.wav".to_string(),
        path: "audio-1.wav".to_string(),
        mime: "audio/wav".to_string(),
        sha256: Some(format!("wav{seconds}")),
        size: Some(wav(seconds).len() as u64),
        part: true,
    }
}

/// What the user's settings say the model `model` was seen to make.
pub(crate) fn seen_limit(h: &Harness, model: &str) -> Option<(f64, f64)> {
    let limits = h.rig.settings.inner.load().unwrap().limits;
    let seen = limits.get(model)?.seconds.as_ref()?;
    Some((seen.asked, seen.made))
}

#[test]
fn music_that_lands_short_is_held_with_the_finding_and_teaches_what_its_model_makes() {
    // Live run 16: the level's music asked 60 s, Lyria made 30.8 s. The
    // task is held with the contract's finding, as before; and the user's
    // settings now say what lyria-3-clip-preview was seen to make, by its
    // bare name, for every project on this machine.
    let (mut h, task) = composing_into(&timed_sound());
    assert_eq!(seen_limit(&h, "lyria-3-clip-preview"), None);
    h.rig.backend.inner.on_run_file(Ok(wav(30.8)));
    h.rig
        .backend
        .inner
        .on_answered_models(Ok(Some(vec!["lyria-3-clip-preview".to_string()])));
    finish(&h, &task, &passed("A 60 s loop."), vec![the_wav(30.8)]);
    let record = ended(&mut h, &task);
    let held = matches!(&record.status,
        TaskStatus::Failed { message } if message.starts_with("Nothing landed"));
    assert!(held, "{:?}", record.status);
    let notes = record.result.unwrap().notes.join("\n");
    assert!(
        notes.contains(
            "it breaks its contract audio@1:\nat the whole: expected a sound of about 60 s \
             (within 10%, 54.0-66.0\u{a0}s), found one of 30.8 s"
        ),
        "{notes}"
    );
    assert!(!h.rig.project.root.join("sounds").exists());
    assert_eq!(seen_limit(&h, "lyria-3-clip-preview"), Some((60.0, 30.8)));
    let written = toml::to_string(&h.rig.settings.inner.load().unwrap()).unwrap();
    assert!(!written.contains("google"), "{written}");
    h.stop();
}

#[test]
fn music_a_model_makes_a_little_off_its_length_lands_within_the_tolerance() {
    // Live run 17: the probe measured Lyria at 30.4 s, the spec asked 30,
    // and the take ran 30.8 s: within 10%, so it lands whole.
    let (mut h, task) = composing_into(&timed_sound_of(30));
    h.rig.backend.inner.on_run_file(Ok(wav(30.8)));
    finish(&h, &task, &passed("A 30 s loop."), vec![the_wav(30.8)]);
    let record = ended(&mut h, &task);
    assert_eq!(record.status, TaskStatus::Succeeded);
    h.until("the task lands", &|seen: &[Event]| {
        seen.iter().any(|e| {
            matches!(e, Event::TaskUpdated(record)
                if record.disposition == TaskDisposition::Landed)
        })
    });
    assert!(h.rig.project.root.join("sounds").exists());
    h.stop();
}

#[test]
fn music_that_lands_as_asked_is_kept_as_a_take_its_model_landed_and_no_limit() {
    let (mut h, task) = composing_into(&timed_sound());
    h.rig.backend.inner.on_run_file(Ok(wav(60.0)));
    finish(&h, &task, &passed("A 60 s loop."), vec![the_wav(60.0)]);
    let record = ended(&mut h, &task);
    assert_eq!(record.status, TaskStatus::Succeeded);
    let limits = h.rig.settings.inner.load().unwrap().limits;
    for seen in limits.values() {
        assert_eq!((seen.made(), seen.least()), (None, None), "{limits:?}");
        assert_eq!(seen.landed.len(), 1, "{limits:?}");
    }
    h.stop();
}

#[test]
fn music_longer_than_every_model_connected_makes_is_refused_before_the_run_starts() {
    // A machine that saw Lyria make 30.8 s of 60 asked: the next dispatch
    // for 60 s of music, the one model that makes music, is refused with
    // the finding, and no run starts, so nothing is spent.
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
    let mut h = composing_with(&timed_sound(), settings);
    h.turn_finished();
    let (said, is_error) = result_of(&h.requests(2)[1], "d");
    assert!(is_error, "{said}");
    let finding = polywright_core::capability::limits::over_limit(
        polywright_core::kind::Contract::Audio,
        60.0,
        30.8,
    );
    assert_eq!(
        said,
        format!(
            "Not started, so nothing was spent: sound/whispering-gate-theme's audio {finding}. \
             lyria-3-clip-preview makes up to 30.8 s. sound/whispering-gate-theme's own field \
             `seconds` sets its audio's seconds: to change it for sound/whispering-gate-theme, \
             save that field, then have its audio made again."
        )
    );
    assert!(
        said.contains("make it in 2 segments of at most 30.8 s"),
        "{said}"
    );
    assert!(h.rig.backend.started().is_empty());
    h.stop();
}

/// The composer's mp3 as the run of the live setup described it: a WAV.
fn said_to_be_wav() -> RunOutput {
    RunOutput {
        name: "audio-1.wav".to_string(),
        path: "audio-1.wav".to_string(),
        mime: "audio/wav".to_string(),
        ..the_mp3()
    }
}

#[test]
fn music_the_run_called_wav_lands_as_the_mp3_its_bytes_are() {
    let (mut h, task) = composing();
    h.rig.backend.inner.on_run_file(Ok(MP3.to_vec()));
    finish(
        &h,
        &task,
        &passed("Produced audio (audio/wav, 724 KB)."),
        vec![said_to_be_wav()],
    );
    let record = ended(&mut h, &task);
    assert_eq!(record.status, TaskStatus::Succeeded);
    h.until("the task lands", &|seen: &[Event]| {
        seen.iter().any(|e| {
            matches!(e, Event::TaskUpdated(record)
                if record.disposition == TaskDisposition::Landed)
        })
    });
    let root = h.rig.project.root.clone();
    assert_eq!(
        std::fs::read(root.join("sounds/whispering-gate-theme-audio.mp3")).unwrap(),
        MP3
    );
    assert!(!root.join("sounds/whispering-gate-theme-audio.wav").exists());
    let result = record.result.unwrap();
    // The task's record of what the run handed back says what the file is
    // too: live run 11's music task kept `audio/wav` for its MP3 there.
    let mimes: Vec<&str> = result.outputs.iter().map(|o| o.mime.as_str()).collect();
    assert_eq!(mimes, ["audio/mpeg"]);
    let summary = result.summary;
    assert!(
        summary.contains(
            "Kept as sound/whispering-gate-theme: sounds/whispering-gate-theme-audio.mp3 \
             (audio/mpeg"
        ),
        "{summary}"
    );
    // What the run said it made is said as what it is (live run 7).
    assert!(
        summary.contains("Produced audio (audio/mpeg, 724 KB)."),
        "{summary}"
    );
    assert!(!summary.contains("audio/wav"), "{summary}");
    h.stop();
}

#[test]
fn music_whose_bytes_its_slot_takes_none_of_is_not_kept_and_says_why() {
    let only_wav = SOUND.replace(r#"accepts = ["audio/*"]"#, r#"accepts = ["audio/wav"]"#);
    let (mut h, task) = composing_into(&only_wav);
    h.rig.backend.inner.on_run_file(Ok(MP3.to_vec()));
    finish(&h, &task, &passed("A loop."), vec![said_to_be_wav()]);
    let record = ended(&mut h, &task);
    let failed = matches!(&record.status,
        TaskStatus::Failed { message } if message.starts_with("Nothing landed"));
    assert!(failed, "{:?}", record.status);
    let notes = record.result.unwrap().notes;
    let said = "\"audio-1.wav\" wasn't kept: its bytes are audio/mpeg, not the audio/wav the \
                run said, and sound/whispering-gate-theme's audio takes no audio/mpeg";
    assert!(notes.contains(&said.to_string()), "{notes:?}");
    assert!(!h.rig.project.root.join("sounds").exists());
    h.stop();
}
