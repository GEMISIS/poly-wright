//! Looking a media model's limit up in the background: which models,
//! when, what it keeps, and the user's correction.

use polywright_backend::tools::PROPOSE_PROJECT;
use polywright_backend::{BackendError, TaskRequest};
use polywright_core::capability::ModelInfo;
use polywright_core::capability::limits::{LimitSource, Lookup, MediaLimit, Observed, Shortfall};
use polywright_core::conversation::CreatorMode;
use polywright_core::settings::{SettingsStore, UserSettings};
use polywright_core::task::{TaskResult, TaskStatus};
use polywright_core::worker::{Command, Event};
use polywright_testkit::wait_until;
use serde_json::{Value, json};

use super::*;
use crate::tests::creator::{accept_proposal, creator_rig, project_agent_opened, start_creator};
use crate::tests::following::finish;
use crate::tests::kinds::muse;
use crate::tests::media_lands::lyria;
use crate::tests::records::task;
use crate::tests::support::*;

const CARD: &str = "https://ai.google.dev/gemini-api/docs/music-generation";

/// A second music model, beside Lyria.
fn lyria_two() -> ModelInfo {
    ModelInfo {
        model: "lyria-002".to_string(),
        ..lyria()
    }
}

fn kinds(parts: Value) -> Vec<ProposedKind> {
    serde_json::from_value(json!([{
        "id": "track", "name": "Track", "description": "A level's theme music.",
        "folder": "music", "parts": parts
    }]))
    .unwrap()
}

fn need(mime: &str, direction: Direction) -> ContentNeed {
    ContentNeed {
        mime: mime.to_string(),
        direction,
        why: String::new(),
        purpose: None,
    }
}

#[test]
fn a_design_names_each_timed_family_it_makes_with_what_it_is_for() {
    let design = kinds(json!([
        {"name": "music", "accepts": "audio/*, audio/wav"},
        {"name": "clip", "accepts": "video/mp4"},
        {"name": "art", "accepts": "image/png"},
    ]));
    let Scouting::Design(wants) = Scouting::design(&design) else {
        panic!("a design");
    };
    let families: Vec<&str> = wants.iter().map(|(mime, _)| mime.as_str()).collect();
    assert_eq!(families, ["audio/*", "video/*"]);
    assert_eq!(wants[0].1.as_deref(), Some("music"));
    assert!(Scouting::design(&kinds(json!([]))).is_empty());
    // A model chosen for a sound is looked up; one chosen to read, or for
    // a picture, is not.
    let write = [need("audio/*", Direction::Write)];
    assert_eq!(
        Scouting::chosen("google/lyria-002", &write),
        Scouting::Chosen("lyria-002".to_string())
    );
    assert!(Scouting::chosen("x", &[need("audio/*", Direction::Read)]).is_empty());
    assert!(Scouting::chosen("x", &[need("image/*", Direction::Write)]).is_empty());
    let asked = scout_task("lyria-3-clip-preview");
    assert!(asked.contains("`lyria-3-clip-preview`"));
    assert!(asked.contains("\"unknown\" rather than guess"));
}

/// The user's settings: both music models seen short once, so the
/// rows show a seen limit before anything is found.
fn machine() -> UserSettings {
    let seen = |made: f64| Observed {
        seconds: Some(Shortfall {
            asked: 60.0,
            made,
            at: Timestamp::now(),
        }),
        ..Observed::default()
    };
    UserSettings {
        limits: [
            ("lyria-3-clip-preview".to_string(), seen(30.8)),
            ("lyria-002".to_string(), seen(32.8)),
        ]
        .into(),
        ..UserSettings::default()
    }
}

fn sketch() -> Value {
    json!({
        "name": "Hop", "description": "A small game.", "kind": "a game", "tools": [],
        "rationale": "r", "autonomy": "guide_me", "starting_setup": "",
        "kinds": [{"id": "track", "name": "Track", "folder": "music",
                   "parts": [{"name": "music", "accepts": "audio/*", "contract": "audio@1",
                              "spec": {"seconds": 20}}]}]
    })
}

/// A project designed on a machine whose web tools are installed when
/// `web`, two music models set up: the harness once its model was
/// approved.
fn designed(web: bool) -> Harness {
    let mut rig =
        creator_rig(vec![calls(vec![call("p", PROPOSE_PROJECT, sketch())])]).settings(machine());
    rig.catalog.model_designer.graph = json!({"stages": ["design", "review", "done"]});
    rig.backend
        .inner
        .on_models(Ok(vec![muse(), lyria(), lyria_two()]))
        .on_web_tools_ready(Ok(web));
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A small game");
    accept_proposal(&mut h, &creator);
    let designer = h.task_started();
    let kinds = sketch()["kinds"].clone();
    let answer = json!({"verdict": "approve", "kinds": kinds, "findings": []});
    finish(&h, &designer, TaskStatus::Succeeded, &answer.to_string());
    project_agent_opened(&mut h);
    h
}

/// The limit scout tasks started.
fn scouts(h: &Harness) -> Vec<TaskRequest> {
    let started = h.rig.backend.started().into_iter();
    started.filter(|r| r.specialist == "limit-scout").collect()
}

/// The one limit scout task, once it started.
fn scout(h: &Harness) -> TaskRequest {
    wait_until("the limit scout to start", &mut || !scouts(h).is_empty());
    scouts(h).remove(0)
}

fn kept(h: &Harness, model: &str) -> Option<Observed> {
    let settings = h.rig.settings.inner.load().unwrap();
    settings.limits.get(model).cloned()
}

fn lookup(h: &Harness, model: &str) -> Option<LookupState> {
    kept(h, model)?.lookup.map(|lookup| lookup.state)
}

/// The next limits Models & media is told, after those seen already.
fn shown(h: &mut Harness) -> (Vec<MediaLimit>, bool) {
    match h.next("the media limits", &|e| {
        matches!(e, Event::MediaLimits { .. })
    }) {
        Event::MediaLimits {
            limits,
            web_research,
        } => (limits, web_research),
        _ => unreachable!(),
    }
}

fn row(limits: &[MediaLimit], model: &str) -> MediaLimit {
    limits
        .iter()
        .find(|row| row.model == model)
        .cloned()
        .unwrap()
}

#[test]
fn only_the_routed_music_model_is_looked_up_and_its_finding_kept_with_its_source() {
    let mut h = designed(true);
    let request = scout(&h);
    // One scout, for the model the music is routed to, not one for every
    // model that makes audio.
    assert_eq!(scouts(&h).len(), 1);
    assert_eq!(
        request.title,
        "Look up how long lyria-3-clip-preview makes a clip"
    );
    assert!(request.instructions.contains("`lyria-3-clip-preview`"));
    assert_eq!(lookup(&h, "lyria-002"), None);
    // While it runs, the page says it is looking.
    assert_eq!(
        lookup(&h, "lyria-3-clip-preview"),
        Some(LookupState::Looking)
    );
    h.send(Command::LoadMediaLimits);
    let (limits, research) = shown(&mut h);
    assert!(research);
    assert_eq!(
        row(&limits, "lyria-3-clip-preview").source,
        LimitSource::Seen
    );
    let answer = json!({
        "model": "lyria-3-clip-preview", "seconds": 30.0, "source_url": CARD,
        "confidence": "high", "notes": ""
    });
    finish(
        &h,
        &request.task,
        TaskStatus::Succeeded,
        &answer.to_string(),
    );
    shown(&mut h);
    let record = kept(&h, "lyria-3-clip-preview").unwrap();
    let doc = record.documented.unwrap();
    assert_eq!((doc.seconds, doc.source_url.as_str()), (30.0, CARD));
    assert_eq!(record.lookup, None, "the look-up is over");
    h.stop();
}

#[test]
fn unknown_waits_a_month() {
    let mut h = designed(true);
    let request = scout(&h);
    let answer = json!({
        "model": "lyria-3-clip-preview", "source_url": "", "confidence": "low", "notes": ""
    });
    finish(
        &h,
        &request.task,
        TaskStatus::Succeeded,
        &answer.to_string(),
    );
    shown(&mut h);
    let record = kept(&h, "lyria-3-clip-preview").unwrap();
    assert_eq!(record.documented, None);
    assert_eq!(record.lookup.unwrap().state, LookupState::Unknown);
    h.stop();
}

#[test]
fn a_failed_run_waits_a_day() {
    let mut h = designed(true);
    let request = scout(&h);
    let failed = TaskStatus::Failed {
        message: "no".to_string(),
    };
    finish(&h, &request.task, failed, "");
    shown(&mut h);
    assert_eq!(
        lookup(&h, "lyria-3-clip-preview"),
        Some(LookupState::Failed)
    );
    h.stop();
}

#[test]
fn without_the_web_tools_nothing_is_looked_up() {
    let mut h = designed(false);
    h.send(Command::LoadMediaLimits);
    let (limits, research) = shown(&mut h);
    assert!(!research);
    assert!(limits.iter().any(|row| row.model == "lyria-3-clip-preview"));
    assert!(scouts(&h).is_empty());
    assert_eq!(lookup(&h, "lyria-3-clip-preview"), None);
    h.stop();
}

/// A unit whose backend knows `models`, with the web tools installed.
fn researching(rig: Rig, models: Vec<ModelInfo>) -> Unit {
    rig.backend
        .inner
        .on_models(Ok(models))
        .on_web_tools_ready(Ok(true));
    let unit = rig.unit();
    let home = crate::conversation::Conversation::default();
    unit.service.state().conversations.insert(home_id(), home);
    unit
}

/// The conversation the units look limits up from.
fn home_id() -> ConversationId {
    ConversationId("c1".to_string())
}

#[test]
fn two_overlapping_look_ups_start_one_scout_per_model() {
    let unit = researching(Rig::new(Vec::new()), vec![muse(), lyria()]);
    let home = home_id();
    let music = Scouting::Design(vec![("audio/*".to_string(), Some("music".to_string()))]);
    unit.service.launch_scouts(&home, &music);
    unit.service.launch_scouts(&home, &music);
    let chosen = Scouting::Chosen("lyria-3-clip-preview".to_string());
    unit.service.launch_scouts(&home, &chosen);
    let count = || {
        let started = unit.rig.backend.started();
        started
            .iter()
            .filter(|r| r.specialist == "limit-scout")
            .count()
    };
    wait_until("the limit scout to start", &mut || count() > 0);
    assert_eq!(count(), 1);
    let kept = unit.service.user_settings().limits;
    let stamp = kept["lyria-3-clip-preview"].lookup.unwrap();
    assert_eq!(stamp.state, LookupState::Looking);
}

#[test]
fn a_scout_that_cannot_start_waits_a_day() {
    let rig = Rig::new(Vec::new()).without_state();
    let unit = researching(rig, vec![muse(), lyria()]);
    let home = home_id();
    let chosen = Scouting::Chosen("lyria-3-clip-preview".to_string());
    unit.service.launch_scouts(&home, &chosen);
    let kept = unit.service.user_settings().limits;
    let stamp: Lookup = kept["lyria-3-clip-preview"].lookup.unwrap();
    assert_eq!(stamp.state, LookupState::Failed);
    // Nothing to look up starts nothing.
    unit.service
        .scout_limits(&home, Scouting::Design(Vec::new()));
    assert!(unit.rig.backend.started().is_empty());
}

#[test]
fn nothing_is_looked_up_when_the_models_or_the_tools_cannot_be_read() {
    let rig = Rig::new(Vec::new());
    let down = || BackendError::Unavailable("down".to_string());
    rig.backend
        .inner
        .on_models(Err(down()))
        .on_web_tools_ready(Ok(true));
    let unit = rig.unit();
    let home = home_id();
    let music = Scouting::Design(vec![("audio/*".to_string(), None)]);
    unit.service.launch_scouts(&home, &music);
    assert!(unit.service.user_settings().limits.is_empty());
    // The limits shown with no catalog are the records alone.
    unit.service
        .correct_media_limit("lyria-3-clip-preview", 30.0);
    let rows = unit.events().into_iter().find_map(|event| match event {
        Event::MediaLimits { limits, .. } => Some(limits),
        _ => None,
    });
    assert_eq!(rows.unwrap().len(), 1);
    // With the tools unreadable, nothing either.
    let rig = Rig::new(Vec::new());
    rig.backend.inner.on_web_tools_ready(Err(down()));
    let unit = rig.unit();
    let chosen = Scouting::Chosen("veo".to_string());
    unit.service.launch_scouts(&home, &chosen);
    assert!(unit.service.user_settings().limits.is_empty());
}

#[test]
fn a_finding_with_no_source_is_unknown_and_a_stray_part_is_passed_over() {
    let unit = Rig::new(Vec::new()).unit();
    let mut done = task(1, TaskStatus::Succeeded, &[]);
    done.result = Some(TaskResult {
        summary: json!({"model": "lyria", "seconds": 30.0, "source_url": " ",
                        "confidence": "low", "notes": ""})
        .to_string(),
        ..Default::default()
    });
    unit.service.limit_scouted("limit:lyria", &done);
    let kept = unit.service.user_settings().limits;
    assert_eq!(kept["lyria"].documented, None);
    assert_eq!(kept["lyria"].lookup.unwrap().state, LookupState::Unknown);
    unit.service.limit_scouted("jobs", &done);
    assert_eq!(unit.service.user_settings().limits.len(), 1);
}

#[test]
fn the_user_s_correction_wins_and_a_length_that_is_none_is_refused() {
    let unit = Rig::new(Vec::new()).settings(machine()).unit();
    unit.service
        .correct_media_limit("lyria-3-clip-preview", 0.0);
    let refused = unit.events().into_iter().any(|event| {
        matches!(event, Event::Refused { subject: Subject::Settings, message } if message == NOT_A_LENGTH)
    });
    assert!(refused);
    unit.service.handle(Command::CorrectMediaLimit {
        model: "lyria-3-clip-preview".to_string(),
        seconds: 45.0,
    });
    let rows = unit.events().into_iter().find_map(|event| match event {
        Event::MediaLimits { limits, .. } => Some(limits),
        _ => None,
    });
    let rows = rows.expect("the limits were shown again");
    let lyria = row(&rows, "lyria-3-clip-preview");
    assert_eq!(lyria.source, LimitSource::Corrected { source_url: None });
    assert_eq!(lyria.seconds, Some(45.0));
}

#[test]
fn forgetting_what_was_seen_keeps_a_documented_and_a_corrected_limit_and_shows_the_rows_again() {
    let mut settings = machine();
    let limits = &mut settings.limits;
    documented::note_documented(
        limits,
        "lyria-3-clip-preview",
        (30.0, CARD),
        Timestamp::now(),
    );
    limits::note_take(
        limits,
        "lyria-3-clip-preview",
        (20.0, 28.0),
        Timestamp::now(),
    );
    documented::correct(limits, "lyria-002", 40.0, Timestamp::now());
    let unit = Rig::new(Vec::new()).settings(settings).unit();
    // Both at once: whichever report goes out last carries both.
    for model in ["lyria-3-clip-preview", "lyria-002"] {
        unit.service.handle(Command::ForgetSeenLimit {
            model: model.to_string(),
        });
    }
    let events = unit.events();
    let kept = unit.service.user_settings().limits;
    let clip = &kept["lyria-3-clip-preview"];
    assert_eq!((clip.seconds.as_ref(), clip.overrun.as_ref()), (None, None));
    assert_eq!(clip.limit(), Some(30.0));
    let two = &kept["lyria-002"];
    assert_eq!((two.seconds.as_ref(), two.limit()), (None, Some(40.0)));
    let rows = events.into_iter().filter_map(|event| match event {
        Event::MediaLimits { limits, .. } => Some(limits),
        _ => None,
    });
    let rows = rows.last().expect("the limits were shown again");
    let clip = row(&rows, "lyria-3-clip-preview");
    let url = CARD.to_string();
    assert_eq!(clip.source, LimitSource::Documented { source_url: url });
    assert_eq!((clip.least, clip.learned), (None, false));
    assert_eq!(row(&rows, "lyria-002").seconds, Some(40.0));
}

#[test]
fn forgetting_a_model_with_no_record_leaves_the_settings_as_they_were() {
    let settings = machine();
    let unit = Rig::new(Vec::new()).settings(settings.clone()).unit();
    unit.service.forget_seen_limit("veo-3.1-lite");
    assert_eq!(unit.service.user_settings().limits, settings.limits);
}
