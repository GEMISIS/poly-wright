//! Media is made by a model made for its purpose, on the Music Maker that
//! went wrong in a game project: a speech chat model chosen for music, a
//! graph that rendered from nothing, and a prompt full of boilerplate.

use polywright_backend::tools::DISPATCH_SPECIALIST;
use polywright_core::capability::Direction;
use polywright_core::capability::routing;
use polywright_core::capability::{
    CapabilityStatus, ConnectHow, ModelInfo, ProviderAuth, ProviderInfo,
};
use polywright_core::clock::Timestamp;
use polywright_core::decision::AutonomyLevel;
use polywright_core::settings::{SettingsStore, UserSettings};
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::store::StateStore;
use polywright_core::task::TaskStatus;
use polywright_core::{ConversationId, Event, MARKER_DIR};
use serde_json::{Value, json};

use super::routing::needed;
use super::support::*;
use crate::media::tests::agent;
use crate::tasks::failed;

fn model(provider: &str, id: &str, outputs: &[&str], configured: bool) -> ModelInfo {
    ModelInfo {
        provider: provider.to_string(),
        model: id.to_string(),
        display_name: None,
        input_types: vec!["text/*".to_string()],
        output_types: outputs.iter().map(|s| s.to_string()).collect(),
        supports_tools: false,
        context_window: None,
        configured,
        pricing: None,
    }
}

fn provider(id: &str, configured: bool) -> ProviderInfo {
    ProviderInfo {
        id: id.to_string(),
        name: id.to_uppercase(),
        auth: ProviderAuth::ApiKey,
        configured,
    }
}

fn region(name: &str) -> Value {
    pinned(name)
}

/// The Music Maker blueprint names a music-capable model explicitly, both of
/// the plan's outcomes edge into it, and its inputs are declared.
fn music_maker() -> ProjectSpecialist {
    let mut maker = agent("music-maker", &[], &[], "gpt-audio-mini");
    maker.name = "Music Maker".to_string();
    maker.description = "Composes theme music and spell sounds tied to story beats".to_string();
    let edge = |name: &str, when: Option<&str>| {
        let mut edge = json!({"name": name, "from": "compose", "to": "render"});
        match when {
            Some(when) => edge["when"] = json!(when),
            None => {
                edge["gate"] = json!({"require_regions": ["brief"], "message": "Write the brief."})
            }
        }
        edge
    };
    maker.graph = json!({
        "entry": "compose",
        "edges": [
            edge("compose_done", None),
            edge("compose_error", Some("error")),
            edge("compose_dead_end", Some("dead_end")),
        ],
        "inputs": [task_input()],
        "layout": layout(vec![
            region("task"),
            region("brief"),
            region("items"),
            region("media"),
            region("panel"),
            region("maintained"),
            json!({"name": "clip", "kind": "pinned", "budget": "8%", "accepts": ["audio/*"]}),
        ]),
        "stages": [
            {"name": "compose", "tools": ["context_write"],
             "model": {"models": [{"model": "muse-spark-1.3"}]}},
            {"name": "render", "mode": "output", "allow_complete": true, "require_output": true, "tools": ["submit_output"],
             "model": {"models": [{"model": "lyria-3-pro-preview"}]},
             "output_routing": {"audio/*": "clip"},
             "output": {"artifacts": [{"name": "clip", "mime_type": "audio/*", "required": true}]}}
        ]
    });
    maker.stages = serde_json::from_value(json!([
        {"name": "compose", "role": "plan", "purpose": "prose", "outputs": []},
        {"name": "render", "role": "make", "purpose": "music", "outputs": ["audio/*"]}
    ]))
    .unwrap();
    maker
}

fn spark() -> ModelInfo {
    let mut spark = model("meta", "muse-spark-1.3", &["text/*"], true);
    spark.input_types.push("audio/*".to_string());
    spark.supports_tools = true;
    spark
}

fn speech_chat() -> ModelInfo {
    model("openai", "gpt-audio-mini", &["text/*", "audio/*"], true)
}

fn lyria(configured: bool) -> ModelInfo {
    model("google", "lyria-3-pro-preview", &["audio/*"], configured)
}

/// A rig whose Project Agent dispatches the Music Maker, with `models` and
/// `providers` reported.
fn dispatching(models: Vec<ModelInfo>, providers: Vec<ProviderInfo>) -> Rig {
    dispatching_as(music_maker(), models, providers)
}

fn dispatching_as(
    specialist: ProjectSpecialist,
    models: Vec<ModelInfo>,
    providers: Vec<ProviderInfo>,
) -> Rig {
    let rig = Rig::new(vec![
        calls(vec![call(
            "d",
            DISPATCH_SPECIALIST,
            json!({"specialist": "music-maker", "title": "Score level 1", "task": "Score it"}),
        )]),
        reply("Waiting."),
    ])
    .settings(UserSettings {
        autonomy: AutonomyLevel::Autonomous,
        ..UserSettings::default()
    });
    rig.store.inner.save_specialist(&specialist).unwrap();
    rig.backend.inner.on_models(Ok(models));
    let order = vec![
        "meta".to_string(),
        "openai".to_string(),
        "google".to_string(),
    ];
    rig.backend.inner.on_providers(Ok((providers, order)));
    rig
}

#[test]
fn a_tool_required_audio_verifier_keeps_its_tool_capable_model() {
    let mut designer = music_maker();
    designer.name = "Sound Designer".to_string();
    designer.description = "Makes spell sound effects".to_string();
    designer.needs = vec![polywright_core::capability::ContentNeed {
        purpose: Some("sound_effect".to_string()),
        mime: "audio/*".to_string(),
        direction: Direction::Write,
        why: "it makes spell sounds".to_string(),
    }];
    let mut sound = region("sound");
    sound["accepts"] = json!(["audio/*"]);
    designer.graph = json!({
        "entry": "brief",
        "edges": [
            {"name": "briefed", "from": "brief", "to": "generate"},
            {"name": "generated", "from": "generate", "to": "verify"}
        ],
        "inputs": [task_input()],
        "layout": layout(vec![region("task"), region("brief"), sound]),
        "stages": [
            {"name": "brief", "tools": ["context_write"],
             "model": {"models": [{"model": "muse-spark-1.3"}]}},
            {"name": "generate", "output_routing": {"audio/*": "sound"},
             "model": {"models": [{"model": "fxgen-v1"}]}},
            {"name": "verify", "mode": "output", "require_output": true,
             "allow_complete": true, "tools": ["submit_output"],
             "model": {"models": [{"model": "muse-spark-1.3"}]}}
        ]
    });
    let fxgen = model("acme", "fxgen-v1", &["audio/*"], true);

    let rig = dispatching_as(
        designer,
        vec![spark(), fxgen],
        vec![provider("meta", true), provider("acme", true)],
    );
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Make a sound for Arcane Spark");
    let request = h.rig.backend.wait_started(1)[0].clone();
    let stages = request.graph["stages"].as_array().unwrap();
    let model_for = |name: &str| {
        stages.iter().find(|stage| stage["name"] == name).unwrap()["model"]["models"][0]["model"]
            .as_str()
            .unwrap()
    };
    assert_eq!(model_for("generate"), "fxgen-v1");
    assert_eq!(model_for("verify"), "muse-spark-1.3");
    h.stop();
}

#[test]
fn a_sound_effect_piece_with_only_speech_and_music_models_is_held_and_says_what_is_missing() {
    // Issue #416: nothing PolyWright can reach makes sound effects. With a
    // speech model and a music model both set up, a sound-effect piece is
    // made on neither: its dispatch is held, the user is asked whether to
    // search for a model, and nothing is spent.
    let mut designer = music_maker();
    designer.name = "Sound Designer".to_string();
    designer.description = "Makes spell sound effects".to_string();
    designer.stages[1].purpose = polywright_core::specialist::Purpose::SoundEffect;
    let rig = dispatching_as(
        designer,
        vec![spark(), speech_chat(), lyria(true)],
        vec![
            provider("meta", true),
            provider("openai", true),
            provider("google", true),
        ],
    );
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Make a sound for Arcane Spark");
    let event = h.next("the request", &|e| {
        matches!(e, Event::CapabilityNeeded { .. })
    });
    let Event::CapabilityNeeded {
        request,
        for_what,
        needs,
        status,
        ..
    } = event
    else {
        unreachable!("{event:?}")
    };
    assert_eq!(for_what, "Sound Designer");
    assert_eq!(status, CapabilityStatus::Unknown);
    assert_eq!(needs.len(), 1, "{needs:?}");
    assert_eq!(needs[0].purpose.as_deref(), Some("sound_effect"));
    assert_eq!(
        (needs[0].mime.as_str(), needs[0].direction),
        ("audio/*", Direction::Write)
    );
    // The Project Agent hears the same, in words, to pass on.
    assert!(
        crate::capabilities::status_words(&needs, &status)
            .starts_with("Nothing PolyWright knows of can write audio/* for sound_effect"),
        "{}",
        crate::capabilities::status_words(&needs, &status)
    );
    assert!(h.rig.backend.started().is_empty(), "nothing is spent");
    // Left alone, the piece is said not to have run, and why.
    h.rig.reasoner.push(reply("Told them."));
    h.send(polywright_core::Command::DismissCapability(request));
    let notice = h.next("the notice", &|e| matches!(e, Event::Notice { .. }));
    let Event::Notice { text, .. } = notice else {
        unreachable!("{notice:?}")
    };
    assert!(
        text.starts_with(
            "Sound Designer didn't run: it needs a model that can write audio/* for sound_effect"
        ),
        "{text}"
    );
    assert!(h.rig.backend.started().is_empty());
    h.stop();
}

#[test]
fn the_speech_model_is_not_used_for_music_and_google_is_offered_with_its_key_page() {
    let rig = dispatching(
        vec![spark(), speech_chat(), lyria(false)],
        vec![
            provider("meta", true),
            provider("openai", true),
            provider("google", false),
        ],
    );
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Score level 1");
    let (_, status) = needed(&mut h);
    let CapabilityStatus::NeedsProvider { offer } = status else {
        unreachable!("{status:?}")
    };
    assert_eq!(offer.provider.id, "google");
    assert_eq!(
        offer.how,
        ConnectHow::ApiKey {
            provider: "google".to_string(),
            get_key_url: Some("https://aistudio.google.com/apikey".to_string()),
            steps: Vec::new(),
        }
    );
    assert_eq!(offer.models, vec![lyria(false)]);
    assert!(h.rig.backend.started().is_empty());
    h.stop();
}

#[test]
fn a_configured_lyria_model_runs_when_the_blueprint_declares_it() {
    let rig = dispatching(
        vec![spark(), speech_chat(), lyria(true)],
        vec![
            provider("meta", true),
            provider("openai", true),
            provider("google", true),
        ],
    );
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Score level 1");
    let request = h.rig.backend.wait_started(1)[0].clone();
    let render = &request.graph["stages"][1];
    // The model made for music, not the speech model the old rule named.
    assert_eq!(render["model"]["models"][0]["model"], "lyria-3-pro-preview");
    // Its prompt is the brief alone, and it never sees what PolyWright
    // declares on every agent.
    assert_eq!(render["prompt_regions"], json!(["brief"]));
    assert_eq!(
        render["hide"],
        json!([
            "items",
            "media",
            "panel",
            "maintained",
            "live_view_protocol",
            "focus",
            "project_map",
            "left_out"
        ])
    );
    // A plan that failed fails the run; one cut off at its limit renders
    // from the brief PolyWright seeded.
    let edges = request.graph["edges"].as_array().unwrap();
    assert_eq!(edges.len(), 2, "{edges:?}");
    assert_eq!(edges[0]["name"], "compose_done");
    assert_eq!(edges[1]["when"], "max_iterations");
    assert_eq!(edges[1].get("gate"), None);
    assert!(request.context.iter().any(|(name, _)| name == "brief"));
    h.stop();
}

/// A unit whose project holds the Music Maker, with the speech model and an
/// unknown audio model set up, and Google known.
fn refusing() -> (Unit, polywright_core::task::TaskRecord) {
    // This fixture records a refusal by an older, purpose-unknown model. It
    // must be named in the blueprint so the refusal can be attributed to it.
    refusing_on(json!([{"model": "tunesmith-1"}]))
}

/// [`refusing`], its render stage listing `models`, each an unknown audio
/// model set up.
fn refusing_on(models: Value) -> (Unit, polywright_core::task::TaskRecord) {
    let rig = Rig::new(Vec::new());
    let mut maker = music_maker();
    let mut set_up = vec![spark(), speech_chat()];
    for listed in models.as_array().unwrap() {
        let name = listed["model"].as_str().unwrap();
        set_up.push(model("acme", name, &["audio/*"], true));
    }
    maker.graph["stages"][1]["model"]["models"] = models;
    rig.store.inner.save_specialist(&maker).unwrap();
    rig.backend.inner.on_models(Ok(set_up));
    rig.backend.inner.on_providers(Ok((
        vec![
            provider("meta", true),
            provider("acme", true),
            provider("google", false),
        ],
        vec!["meta".to_string(), "acme".to_string()],
    )));
    let unit = rig.unit();
    let mut record = super::records::task(1, TaskStatus::Succeeded, &[]);
    record.specialist = "music-maker".to_string();
    record.title = "Score level 1".to_string();
    record.conversation = Some(ConversationId("conv_1".to_string()));
    (unit, record)
}

const BAD_REQUEST: &str = "the provider rejected the request: HTTP 400 unsupported modalities";

#[test]
fn the_model_named_for_a_project_agent_is_its_failed_stage_s_only_one() {
    let (unit, record) = refusing();
    assert_eq!(
        unit.service.answered_by(&record, Some("render")),
        Some("tunesmith-1".to_string())
    );
    // A stage the graph doesn't hold names nothing.
    assert_eq!(unit.service.answered_by(&record, Some("mix")), None);
}

/// A no-media failure names the model the run's record says answered the
/// stage, whatever the stage lists; a record naming several names none.
#[test]
fn the_model_named_for_a_no_media_failure_is_the_one_the_run_s_record_names() {
    let two = json!([{"model": "tunesmith-1"}, {"model": "tunesmith-2"}]);
    let (unit, mut record) = refusing_on(two.clone());
    record.run_id = Some("run_second".to_string());
    let answered = |models: &[&str]| -> polywright_backend::fake::AnsweredReply {
        Ok(Some(models.iter().map(|m| m.to_string()).collect()))
    };
    unit.rig
        .backend
        .inner
        .on_answered_models(answered(&["acme/tunesmith-2", "tunesmith-2"]));
    assert_eq!(
        unit.service.answered_by(&record, Some("render")),
        Some("tunesmith-2".to_string())
    );
    // A record naming both never falls back on the list.
    let (unit, mut record) = refusing_on(two);
    record.run_id = Some("run_both".to_string());
    unit.rig
        .backend
        .inner
        .on_answered_models(answered(&["tunesmith-1", "tunesmith-2"]));
    assert_eq!(unit.service.answered_by(&record, Some("render")), None);
    // A silent record falls back on the one model listed.
    let (unit, mut record) = refusing();
    record.run_id = Some("run_silent".to_string());
    assert_eq!(
        unit.service.answered_by(&record, Some("render")),
        Some("tunesmith-1".to_string())
    );
}

#[test]
fn a_refused_request_marks_the_model_unfit_and_offers_the_provider_that_can() {
    let (unit, record) = refusing();
    let (said, asked) = unit
        .service
        .media_refusal((&record, Some("render")), failed(BAD_REQUEST.to_string()));
    // The request's card speaks for the failure: no news is owed.
    assert!(asked);
    let TaskStatus::Failed { message } = said else {
        unreachable!("{said:?}")
    };
    // The unknown model was the only one that might do it; it can't.
    assert!(
        message.starts_with("tunesmith-1 can't make music"),
        "{message}"
    );
    assert!(
        message.contains("needs a provider for music: connect GOOGLE (Lyria)"),
        "{message}"
    );
    assert!(!message.contains("400"), "{message}");
    // It is recorded in the project's table, with why.
    let table = routing::load(&unit.rig.project.root.join(MARKER_DIR)).unwrap();
    assert!(table.is_unfit("tunesmith-1", "music"));
    assert!(table.unfit[0].reason.contains("unsupported modalities"));
    // And the user is offered Google to connect.
    let offered = unit.events().into_iter().any(|event| {
        matches!(event, Event::CapabilityNeeded { status: CapabilityStatus::NeedsProvider { offer }, .. }
            if offer.provider.id == "google")
    });
    assert!(offered);
    // The same refusal again changes nothing in the table.
    unit.service
        .media_refusal((&record, Some("render")), failed(BAD_REQUEST.to_string()));
    let table = routing::load(&unit.rig.project.root.join(MARKER_DIR)).unwrap();
    assert_eq!(table.unfit.len(), 1);
}

#[test]
fn a_refusal_is_laid_to_the_model_whose_try_ended_the_stage_not_the_one_it_started_on() {
    // The stage started on tunesmith-1, the one it lists; Leviath moved it
    // to tunesmith-2, whose provider refused: the run's newest try of the
    // stage, which failed, says so.
    let (unit, mut record) = refusing();
    record.run_id = Some("run_1".to_string());
    unit.rig
        .backend
        .inner
        .on_failed_on(Ok(Some("acme/tunesmith-2".to_string())));
    unit.service
        .media_refusal((&record, Some("render")), failed(BAD_REQUEST.to_string()));
    let table = routing::load(&unit.rig.project.root.join(MARKER_DIR)).unwrap();
    assert!(table.is_unfit("tunesmith-2", "music"));
    assert!(!table.is_unfit("tunesmith-1", "music"));
    let asked = polywright_backend::fake::FakeBackendCall::FailedOn {
        run_id: "run_1".to_string(),
        stage: "render".to_string(),
    };
    assert!(unit.rig.backend.inner.calls().contains(&asked));
}

#[test]
fn a_refusal_the_record_can_t_place_is_laid_to_the_one_model_listed() {
    // The newest try answered (or there is none), then a read that fails:
    // the stage lists one model, so that one refused.
    for reply in [
        Ok(None),
        Err(polywright_backend::BackendError::Unavailable(
            "down".to_string(),
        )),
    ] {
        let (unit, mut record) = refusing();
        record.run_id = Some("run_1".to_string());
        unit.rig.backend.inner.on_failed_on(reply);
        unit.service
            .media_refusal((&record, Some("render")), failed(BAD_REQUEST.to_string()));
        let table = routing::load(&unit.rig.project.root.join(MARKER_DIR)).unwrap();
        assert!(table.is_unfit("tunesmith-1", "music"));
    }
}

#[test]
fn a_refusal_the_record_can_t_place_among_two_listed_models_blames_none() {
    let (unit, mut record) =
        refusing_on(json!([{"model": "tunesmith-1"}, {"model": "tunesmith-2"}]));
    record.run_id = Some("run_1".to_string());
    let status = failed(BAD_REQUEST.to_string());
    let said = unit
        .service
        .media_refusal((&record, Some("render")), status.clone())
        .0;
    assert_eq!(said, status, "the status goes on as it came");
    let table = routing::load(&unit.rig.project.root.join(MARKER_DIR)).unwrap();
    assert!(table.unfit.is_empty(), "{table:?}");
    // Nor one started on a model outside the list, with the record silent.
    use polywright_core::task::{ItemPlan, PassedOver, TaskLanding};
    let (unit, mut record) = refusing();
    let passed = PassedOver {
        long: Vec::new(),
        stage: "render".to_string(),
        asked_ms: 60_000,
        gone: vec![("tunesmith-1".to_string(), 30_800)],
        started: "tunesmith-2".to_string(),
    };
    record.landing = Some(TaskLanding {
        items: Some(ItemPlan {
            passed_over: Some(passed),
            ..ItemPlan::default()
        }),
        ..TaskLanding::default()
    });
    let said = unit
        .service
        .media_refusal((&record, Some("render")), status.clone())
        .0;
    assert_eq!(said, status);
}

#[test]
fn a_model_whose_provider_refuses_the_tools_is_kept_aside_on_this_machine_for_a_week() {
    // Live setup 2026-11-10: Google answered a media stage with this. It
    // refuses the stage's shape (it names submit_output), not music: the
    // project's unfit table is left alone, the model is kept aside in the
    // user's settings for a week, and a dispatch tries the stage's other
    // models first meanwhile.
    let refusal = "the provider rejected the request: HTTP 400 \
                   Function calling is not enabled for this model";
    let (unit, record) = refusing();
    let before = Timestamp::now();
    let said = unit
        .service
        .media_refusal((&record, Some("render")), failed(refusal.to_string()))
        .0;
    let TaskStatus::Failed { message } = said else {
        unreachable!("{said:?}")
    };
    let kept = unit.rig.settings.inner.load().unwrap().tools_refused;
    let refused = &kept["tunesmith-1"];
    assert!(
        refused
            .reason
            .contains("Function calling is not enabled for this model")
    );
    let week = polywright_core::clock::Duration::days(
        polywright_core::capability::tools_refused::HOLDS_DAYS,
    );
    assert!(refused.until >= before + week && refused.until <= Timestamp::now() + week);
    assert_eq!(
        message,
        format!(
            "tunesmith-1 refused the tools PolyWright's media stage sends; retried after {}. \
             Until then PolyWright tries the stage's other models first. Run the task again.",
            polywright_core::clock::date(refused.until.utc().date())
        )
    );
    let table = routing::load(&unit.rig.project.root.join(MARKER_DIR)).unwrap();
    assert!(table.unfit.is_empty(), "{table:?}");
    // A dispatch's graph tries the other model first.
    let need = polywright_core::capability::resolve::StageNeed {
        stage: "render".to_string(),
        writes: vec!["audio/*".to_string()],
        purpose: Some("music".to_string()),
        ..polywright_core::capability::resolve::StageNeed::default()
    };
    let unfit = unit.service.dispatch_unfit(std::slice::from_ref(&need));
    let mut graph = json!({"stages": [{"name": "render",
        "model": {"models": [{"model": "tunesmith-1"}, {"model": "lyria-3-pro-preview"}]}}]});
    let needs = std::slice::from_ref(&need);
    let dropped = crate::fallbacks::dropped_unfit(&mut graph, needs, &unfit);
    assert_eq!(
        dropped,
        [("render".to_string(), vec!["tunesmith-1".to_string()])]
    );
    // Once it lapses, the model is tried again.
    let mut settings = unit.rig.settings.inner.load().unwrap();
    let lapsed = Timestamp::now() - polywright_core::clock::Duration::seconds(1);
    settings.tools_refused.get_mut("tunesmith-1").unwrap().until = lapsed;
    unit.rig.settings.inner.save(&settings).unwrap();
    assert!(unit.service.dispatch_unfit(needs).unfit.is_empty());
    // Settings that can't be saved are warned about; the task still says
    // what happened.
    unit.rig.settings.fail.set("save");
    let said = unit
        .service
        .media_refusal((&record, Some("render")), failed(refusal.to_string()))
        .0;
    assert!(
        matches!(said, TaskStatus::Failed { message } if message.contains("refused the tools"))
    );
    let warned = unit.events().into_iter().any(|event| {
        matches!(event, Event::Notice { text, .. } if text.starts_with("Could not save your settings"))
    });
    assert!(warned);
}

#[test]
fn a_refused_request_with_another_model_set_up_says_to_run_again() {
    let (unit, record) = refusing();
    // A second unknown model is set up: it is next.
    unit.rig.backend.inner.on_models(Ok(vec![
        spark(),
        model("acme", "tunesmith-1", &["audio/*"], true),
        model("acme", "tunesmith-2", &["audio/*"], true),
    ]));
    let said = unit
        .service
        .media_refusal((&record, Some("render")), failed(BAD_REQUEST.to_string()))
        .0;
    let TaskStatus::Failed { message } = said else {
        unreachable!("{said:?}")
    };
    assert!(message.contains("Run the task again"), "{message}");
}

#[test]
fn only_a_refusal_of_media_by_a_project_agent_with_a_purpose_is_learned_from() {
    let (unit, record) = refusing();
    let unchanged = |record: &polywright_core::task::TaskRecord, status: TaskStatus| {
        assert_eq!(
            unit.service
                .media_refusal((record, Some("render")), status.clone())
                .0,
            status
        );
    };
    unchanged(&record, TaskStatus::Succeeded);
    unchanged(&record, failed("the API key was rejected: 401".to_string()));
    let mut elsewhere = record.clone();
    elsewhere.specialist = "coder".to_string();
    unchanged(&elsewhere, failed(BAD_REQUEST.to_string()));
    // A text agent has no media stage.
    let mut plain = agent("plain", &[], &[], "muse-spark-1.3");
    plain.graph =
        json!({"stages": [{"name": "plan", "model": {"models": [{"model": "muse-spark-1.3"}]}}]});
    unit.rig.store.inner.save_specialist(&plain).unwrap();
    let mut text = record.clone();
    text.specialist = "plain".to_string();
    unchanged(&text, failed(BAD_REQUEST.to_string()));
    // Nothing is recorded for any of them.
    let table = routing::load(&unit.rig.project.root.join(MARKER_DIR)).unwrap();
    assert!(table.unfit.is_empty());
}

#[test]
fn a_refusal_that_cannot_read_the_catalog_or_has_no_conversation_still_says_so() {
    let (unit, mut record) = refusing();
    record.conversation = None;
    let TaskStatus::Failed { message } = unit
        .service
        .media_refusal((&record, Some("render")), failed(BAD_REQUEST.to_string()))
        .0
    else {
        unreachable!()
    };
    assert!(message.contains("needs a provider for music"), "{message}");
    // The catalog can no longer be read after the mark.
    let (unit, record) = refusing();
    unit.rig
        .backend
        .inner
        .on_models(Err(polywright_backend::BackendError::Transport(
            "reset".to_owned(),
        )));
    let TaskStatus::Failed { message } = unit
        .service
        .media_refusal((&record, Some("render")), failed(BAD_REQUEST.to_string()))
        .0
    else {
        unreachable!()
    };
    assert!(message.ends_with("Run the task again."), "{message}");
}

#[test]
fn a_music_design_is_saved_with_its_purpose_a_brief_only_stage_and_no_edge_around_the_gate() {
    use super::media_routing::{asked, designing, game, saved};
    let rig = game(asked("music-maker", &[], &[]), AutonomyLevel::Autonomous);
    let maker = music_maker();
    let draft = json!({
        "id": "music-maker",
        "name": maker.name,
        "description": maker.description,
        "read_only": false,
        "needs": [{"mime": "audio/*", "direction": "write", "why": "it makes the tracks"}],
        "consumes": [],
        "produces": [],
        "model_reason": "Lyria is the declared music model.",
        "graph": maker.graph,
    });
    let mut h = designing(rig, &draft);
    let saved = saved(&mut h, "music-maker");
    // The purpose is inferred from the words and kept with the need.
    let made = saved
        .needs
        .iter()
        .find(|need| need.mime == "audio/*" && need.direction == Direction::Write)
        .unwrap();
    assert_eq!(made.purpose.as_deref(), Some("music"));
    assert_eq!(saved.model_reason, "Lyria is the declared music model.");
    let render = &saved.graph["stages"][1];
    assert_eq!(render["prompt_regions"], json!(["brief"]));
    assert!(render["hide"].as_array().unwrap().contains(&json!("items")));
    let edges = saved.graph["edges"].as_array().unwrap();
    assert_eq!(edges.len(), 2, "{edges:?}");
    assert!(edges[0].get("gate").is_some());
    // At its limit the planner hands on the seeded brief, ungated.
    assert_eq!(edges[1]["when"], "max_iterations");
    assert_eq!(edges[1].get("gate"), None);
    h.stop();
}

#[test]
fn only_wording_about_what_a_model_supports_counts_as_a_refusal() {
    use crate::media_refusal::{Refusal, refusal};
    for yes in [
        "[bad-request] this model does not support the requested modalities",
        "HTTP 400: audio output is not supported for this model",
        "400 Unsupported parameter: 'audio'",
        "the model doesn't support that",
    ] {
        assert_eq!(refusal(yes), Some(Refusal::Unsupported), "{yes}");
    }
    // A refusal of the tools is that, whatever else it says.
    for tools in [
        "HTTP 400 Function calling is not enabled for this model",
        "this model does not support tools: tools are not supported",
    ] {
        assert_eq!(refusal(tools), Some(Refusal::Tools), "{tools}");
    }
    for no in [
        "[bad-request] HTTP 413: request entity too large",
        "[bad-request] 422 unprocessable",
        "[bad-request] blocked by the safety policy; modalities were fine",
        "[bad-request] prompt too long for this model",
        "[bad-request] billing quota exceeded: does not support more",
        "[bad-request] status 400",
        "[bad-request] invalid request",
        "the API key was rejected: 401",
    ] {
        assert_eq!(refusal(no), None, "{no}");
    }
}

#[test]
fn only_a_media_stage_the_task_was_last_in_is_learned_from() {
    let (unit, record) = refusing();
    let said = |stage: Option<&str>| {
        unit.service
            .media_refusal((&record, stage), failed(BAD_REQUEST.to_string()))
            .0
    };
    // The planning stage, a stage that isn't there, or none known: no mark.
    for stage in [Some("compose"), Some("nowhere"), None] {
        assert_eq!(said(stage), failed(BAD_REQUEST.to_string()), "{stage:?}");
    }
    let table = routing::load(&unit.rig.project.root.join(MARKER_DIR)).unwrap();
    assert!(table.unfit.is_empty());
    // The render stage is.
    assert_ne!(said(Some("render")), failed(BAD_REQUEST.to_string()));
}

#[test]
fn an_unfit_model_does_not_silently_replace_the_graphs_declared_choice() {
    let rig = Rig::new(Vec::new());
    let mut maker = music_maker();
    maker.graph["stages"][1]["model"]["models"][0]["model"] = json!("tunesmith-2");
    rig.store.inner.save_specialist(&maker).unwrap();
    rig.backend.inner.on_models(Ok(vec![
        spark(),
        hearing(model("acme", "tunesmith-1", &["audio/*"], true)),
        hearing(model("acme", "tunesmith-2", &["audio/*"], true)),
    ]));
    rig.backend.inner.on_providers(Ok((
        vec![provider("meta", true), provider("acme", true)],
        vec!["meta".to_string(), "acme".to_string()],
    )));
    let unit = rig.unit();
    let mut record = super::records::task(1, TaskStatus::Succeeded, &[]);
    record.specialist = "music-maker".to_string();
    record.title = "Score level 1".to_string();
    // The saved model is available and remains exactly as named.
    assert_eq!(
        maker.graph["stages"][1]["model"]["models"][0]["model"],
        "tunesmith-2"
    );
    assert!(matches!(
        unit.service.ready(&maker).unwrap(),
        crate::designing::Ready::Run(_)
    ));
    let TaskStatus::Failed { message } = unit
        .service
        .media_refusal((&record, Some("render")), failed(BAD_REQUEST.to_string()))
        .0
    else {
        unreachable!()
    };
    assert!(
        message.starts_with("tunesmith-2 can't make music"),
        "{message}"
    );
    let table = routing::load(&unit.rig.project.root.join(MARKER_DIR)).unwrap();
    assert!(table.is_unfit("tunesmith-2", "music"));
    assert!(!table.is_unfit("tunesmith-1", "music"));
    // Once the chosen model is marked unfit, the graph needs an explicit
    // model-list update instead of an automatic replacement.
    let problem = unit.service.ready(&maker).unwrap_err();
    assert!(
        problem.contains("declares models that cannot handle its media"),
        "{problem}"
    );
    assert_eq!(
        maker.graph["stages"][1]["model"]["models"][0]["model"],
        "tunesmith-2"
    );
}

/// `model`, reading audio too, as a stage that sees a clip region needs.
fn hearing(mut model: ModelInfo) -> ModelInfo {
    model.input_types.push("audio/*".to_string());
    model
}

#[test]
fn a_project_whose_kinds_cannot_be_read_is_not_learned_from() {
    let (unit, record) = refusing();
    unit.rig.store.fail.set("load_kinds");
    let status = failed(BAD_REQUEST.to_string());
    assert_eq!(
        unit.service
            .media_refusal((&record, Some("render")), status.clone())
            .0,
        status
    );
}

#[test]
fn unfit_marks_that_cannot_be_saved_are_warned_about_and_the_refusal_still_told() {
    let (unit, record) = refusing();
    let marker = unit.rig.project.root.join(MARKER_DIR);
    std::fs::create_dir_all(&marker).unwrap();
    std::fs::write(marker.join(routing::UNFIT_FILE), "not [ toml").unwrap();
    let TaskStatus::Failed { message } = unit
        .service
        .media_refusal((&record, Some("render")), failed(BAD_REQUEST.to_string()))
        .0
    else {
        unreachable!()
    };
    assert!(message.contains("can't make music"), "{message}");
    // The broken file is left as the user has it.
    let kept = std::fs::read_to_string(marker.join(routing::UNFIT_FILE)).unwrap();
    assert_eq!(kept, "not [ toml");
}

#[test]
fn a_repaired_media_stage_passes_leviath_s_graph_checks_with_its_prompt_regions() {
    use leviath_runtime::spec::graph::RunGraph;
    use leviath_runtime::spec::issues::SpecPath;
    let registry = leviath_core::mime::MimeRegistry::builtin();
    let mut graph = music_maker().graph;
    graph["layout"]["total_budget_tokens"] = json!(100_000);
    assert!(crate::repair::media_stages(&mut graph, &registry));
    let render = &graph["stages"][1];
    assert_eq!(render["prompt_regions"], json!(["brief"]));
    let parsed: RunGraph = serde_json::from_value(graph.clone()).expect("Leviath reads the graph");
    let checked = parsed.validate(&SpecPath::root().field("graph"));
    assert!(checked.is_ok(), "{checked:?}");
    // The check has teeth: a prompt region the graph doesn't declare is refused.
    let mut ghost = graph;
    ghost["stages"][1]["prompt_regions"] = json!(["ghost"]);
    let parsed: RunGraph = serde_json::from_value(ghost).expect("Leviath reads the graph");
    assert!(parsed.validate(&SpecPath::root().field("graph")).is_err());
}

#[test]
fn a_design_whose_declared_purpose_is_not_what_its_stage_makes_goes_back() {
    // A stage's words ("Makes the music and sound effects") once decided
    // its purpose; now its declaration does, and one that says pictures for
    // a stage that makes audio goes back to be fixed.
    use super::media_routing::{asked, designing, game};
    let rig = game(asked("audio-maker", &[], &[]), AutonomyLevel::Autonomous);
    let maker = music_maker();
    let draft = json!({
        "id": "audio-maker",
        "name": "Audio maker",
        "description": "Makes the game's audio.",
        "read_only": false,
        "needs": [],
        "consumes": [],
        "produces": [],
        "model_reason": "Lyria makes music.",
        "stages": [
            {"name": "compose", "role": "plan", "purpose": "prose", "outputs": []},
            {"name": "render", "role": "make", "purpose": "sprite", "outputs": ["audio/*"]}
        ],
        "graph": maker.graph,
    });
    let h = designing(rig, &draft);
    let fix = h.rig.backend.wait_started(2)[1].clone();
    assert_eq!(fix.title, "Fix the agent design");
    assert!(
        fix.instructions.contains(
            "- Stage 'render' is for sprite, which is image/*, but it makes audio/*: one \
             purpose per stage, of the family it makes."
        ),
        "{}",
        fix.instructions
    );
    h.stop();
}
