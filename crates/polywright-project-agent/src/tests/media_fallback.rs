//! A media agent whose models a provider stopped serving: the marketing
//! project's Campaign Video Maker named only `sora-2` and `sora-2-pro`,
//! OpenAI retired both, and its run failed with every route
//! `model-unavailable` while three connected Grok video models sat unused.

use polywright_backend::TaskEvent;
use polywright_backend::tools::DISPATCH_SPECIALIST;
use polywright_core::capability::routing;
use polywright_core::capability::{
    CapabilityStatus, ContentNeed, Direction, ModelInfo, ProviderAuth, ProviderInfo,
};
use polywright_core::clock::Timestamp;
use polywright_core::conversation::MessageContent;
use polywright_core::decision::AutonomyLevel;
use polywright_core::settings::UserSettings;
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::store::StateStore;
use polywright_core::task::{TaskRecord, TaskStatus};
use polywright_core::{Event, MARKER_DIR, TaskId};
use serde_json::Value;

use super::support::*;
use crate::media::tests::agent;
use crate::retired::tests::{SORA_GONE, SORA_RETIRED};
use crate::tasks::failed;

fn model(provider: &str, id: &str, outputs: &[&str], configured: bool) -> ModelInfo {
    ModelInfo {
        provider: provider.to_string(),
        model: id.to_string(),
        display_name: None,
        input_types: vec!["text/*".to_string(), "image/*".to_string()],
        output_types: outputs.iter().map(|s| s.to_string()).collect(),
        supports_tools: false,
        context_window: None,
        configured,
        pricing: None,
    }
}

fn provider(id: &str, name: &str, configured: bool) -> ProviderInfo {
    ProviderInfo {
        id: id.to_string(),
        name: name.to_string(),
        auth: ProviderAuth::ApiKey,
        configured,
    }
}

fn spark() -> ModelInfo {
    let mut spark = model("meta", "muse-spark-1.3", &["text/*"], true);
    spark.supports_tools = true;
    spark.input_types.push("video/*".to_string());
    spark.input_types.push("application/pdf".to_string());
    spark
}

/// The user's catalog: Leviath still lists Sora; Grok's three video makers
/// are connected.
fn catalog(grok: bool) -> Vec<ModelInfo> {
    vec![
        spark(),
        model("openai", "sora-2", &["video/*"], true),
        model("openai", "sora-2-pro", &["video/*"], true),
        model("grok", "grok-imagine-video-1.5", &["video/*"], grok),
        model("grok", "grok-imagine-video-1.5-lite", &["video/*"], grok),
        model("grok", "grok-imagine-video", &["video/*"], grok),
    ]
}

/// The Campaign Video Maker as the agent creator saved it: its graph
/// exactly, its generate stage naming `sora-2`, then `sora-2-pro`.
fn video_maker() -> ProjectSpecialist {
    let mut maker = agent("campaign-video-maker", &[], &[], "sora-2");
    maker.name = "Campaign Video Maker".to_string();
    maker.description = "Generates one short vertical video for a social post.".to_string();
    maker.read_only = true;
    maker.model_reason = "sora-2 first with sora-2-pro fallback".to_string();
    maker.needs = vec![ContentNeed {
        mime: "video/*".to_string(),
        direction: Direction::Write,
        why: "its generate stage makes it".to_string(),
        purpose: Some("video".to_string()),
    }];
    maker.graph =
        serde_json::from_str(include_str!("fixtures/campaign_video_maker_graph.json")).unwrap();
    maker
}

/// A rig whose Project Agent dispatches the Campaign Video Maker, with
/// Grok's video makers connected when `grok`.
fn dispatching(grok: bool) -> Rig {
    let args = serde_json::json!({
        "specialist": "campaign-video-maker",
        "title": "Video for seattle-meet-honolulu",
        "task": "Make the post's video"
    });
    let rig = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
        reply("Started."),
    ])
    .settings(UserSettings {
        autonomy: AutonomyLevel::Autonomous,
        ..UserSettings::default()
    });
    rig.store.inner.save_specialist(&video_maker()).unwrap();
    rig.backend.inner.on_models(Ok(catalog(grok)));
    let providers = vec![
        provider("meta", "Meta", true),
        provider("openai", "OpenAI", true),
        provider("grok", "xAI Grok", grok),
    ];
    let order = ["meta", "openai", "grok"].map(String::from).to_vec();
    rig.backend.inner.on_providers(Ok((providers, order)));
    rig
}

/// The models the generate stage of a started run names, in order.
fn generate_models(graph: &Value) -> Vec<String> {
    let stages = graph["stages"].as_array().unwrap();
    let generate = stages.iter().find(|stage| stage["name"] == "generate");
    generate.unwrap()["model"]["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["model"].as_str().unwrap().to_string())
        .collect()
}

fn finish(h: &Harness, task: &TaskId, status: TaskStatus) {
    h.rig.backend.emit(
        task,
        TaskEvent::Finished {
            task: task.clone(),
            status,
            result: None,
        },
    );
}

fn record_of(h: &Harness, task: &TaskId) -> TaskRecord {
    let tasks = h.rig.store.inner.load_tasks().unwrap();
    tasks.into_iter().find(|record| record.id == *task).unwrap()
}

fn failure(record: &TaskRecord) -> String {
    match &record.status {
        TaskStatus::Failed { message } => message.clone(),
        other => unreachable!("{other:?}"),
    }
}

fn wait_failed(h: &mut Harness) {
    h.message("the task's card", &|content| {
        matches!(
            content,
            MessageContent::TaskFinished {
                status: TaskStatus::Failed { .. },
                ..
            }
        )
    });
}

#[test]
fn the_saved_sora_only_video_maker_runs_with_grok_fallbacks_without_a_redesign() {
    let mut h = dispatching(true).start();
    let conversation = h.open();
    h.say(&conversation, "Make the post's video");
    let request = h.rig.backend.wait_started(1)[0].clone();
    assert_eq!(
        generate_models(&request.graph),
        [
            "sora-2",
            "sora-2-pro",
            "grok-imagine-video-1.5",
            "grok-imagine-video-1.5-lite",
            "grok-imagine-video",
        ]
    );
    // The saved agent is left as the creator made it.
    let saved = h.rig.store.inner.load_specialists().unwrap();
    assert_eq!(generate_models(&saved[0].graph), ["sora-2", "sora-2-pro"]);
    h.stop();
}

#[test]
fn a_run_whose_every_model_is_gone_marks_them_unfit_and_starts_again_once_on_grok() {
    let mut h = dispatching(true).start();
    let conversation = h.open();
    h.say(&conversation, "Make the post's video");
    let first = h.task_started();
    finish(&h, &first, failed(SORA_GONE.to_string()));
    let second = h.rig.backend.wait_started(2)[1].clone();
    // The second try runs on Grok, the retired models gone from its list.
    assert_eq!(
        generate_models(&second.graph),
        [
            "grok-imagine-video-1.5",
            "grok-imagine-video-1.5-lite",
            "grok-imagine-video",
        ]
    );
    assert_eq!(second.instructions, "Make the post's video");
    wait_failed(&mut h);
    // The models OpenAI couldn't serve are marked for a day, with why: Leviath
    // reports a short outage the same way.
    let marks = routing::load(&h.rig.project.root.join(MARKER_DIR)).unwrap();
    assert!(marks.is_unfit("sora-2", "video"));
    assert!(marks.is_unfit("sora-2-pro", "video"));
    let mark = &marks.unfit[0];
    assert!(
        mark.reason.starts_with("OpenAI couldn't serve it"),
        "{}",
        mark.reason
    );
    let lasts = mark.until.unwrap() - mark.decided_at;
    assert!(
        (lasts - polywright_core::clock::Duration::hours(24))
            .whole_seconds()
            .abs()
            < 60,
        "{lasts}"
    );
    // A day later the mark has lapsed: Sora is tried again.
    let mut later = marks.clone();
    for mark in &mut later.unfit {
        mark.until = Some(Timestamp::now() - polywright_core::clock::Duration::seconds(1));
    }
    assert!(!later.is_unfit("sora-2", "video"));
    // The first task says plainly what happened.
    let message = failure(&record_of(&h, &first));
    assert!(
        message.starts_with(
            "sora-2 and sora-2-pro aren't being served by OpenAI right now (tried again in a \
             day). PolyWright will pass them over for video for a day"
        ),
        "{message}"
    );
    assert!(
        message.contains("started the task again on grok-imagine-video-1.5."),
        "{message}"
    );
    assert!(!message.contains("Muse"), "{message}");
    // The second try fails the same way: it is not started a third time,
    // and its notes say what happened to the first.
    let gone = "[every route failed: grok/grok-imagine-video-1.5 (model-unavailable)]";
    finish(&h, &second.task, failed(gone.to_string()));
    wait_failed(&mut h);
    h.sync();
    assert_eq!(h.rig.backend.started().len(), 2);
    let record = record_of(&h, &second.task);
    assert_eq!(
        record.result.unwrap().notes,
        [
            "sora-2 and sora-2-pro aren't being served by OpenAI right now (tried again in a \
             day); retried with grok-imagine-video-1.5."
        ]
    );
    let message = failure(&record_of(&h, &second.task));
    assert!(
        message.starts_with(
            "grok-imagine-video-1.5 isn't being served by xAI Grok right now (tried again in \
             a day)."
        ),
        "{message}"
    );
    assert!(message.contains("second try"), "{message}");
    h.stop();
}

#[test]
fn a_run_whose_models_were_retired_marks_them_for_good_and_starts_again_on_grok() {
    let mut h = dispatching(true).start();
    let conversation = h.open();
    h.say(&conversation, "Make the post's video");
    let first = h.task_started();
    finish(&h, &first, failed(SORA_RETIRED.to_string()));
    let second = h.rig.backend.wait_started(2)[1].clone();
    assert_eq!(generate_models(&second.graph)[0], "grok-imagine-video-1.5");
    wait_failed(&mut h);
    let marks = routing::load(&h.rig.project.root.join(MARKER_DIR)).unwrap();
    assert!(marks.is_unfit("sora-2", "video"));
    assert!(marks.is_unfit("sora-2-pro", "video"));
    assert!(marks.unfit.iter().all(|mark| mark.until.is_none()));
    assert_eq!(marks.unfit[0].reason, "OpenAI retired it");
    let message = failure(&record_of(&h, &first));
    assert!(
        message.starts_with(
            "sora-2 and sora-2-pro were retired by OpenAI. PolyWright won't use them for video \
             again"
        ),
        "{message}"
    );
    assert!(
        message.ends_with("started the task again on grok-imagine-video-1.5."),
        "{message}"
    );
    h.stop();
}

#[test]
fn a_run_whose_models_are_gone_with_nothing_else_connected_asks_for_a_model() {
    let mut h = dispatching(false).start();
    let conversation = h.open();
    h.say(&conversation, "Make the post's video");
    let first = h.task_started();
    finish(&h, &first, failed(SORA_GONE.to_string()));
    let needed = h.next("a capability request", &|event| {
        matches!(event, Event::CapabilityNeeded { .. })
    });
    let Event::CapabilityNeeded {
        for_what, status, ..
    } = needed
    else {
        unreachable!()
    };
    assert_eq!(for_what, "Video for seattle-meet-honolulu (generate stage)");
    // Grok is known, not connected: it is offered.
    let CapabilityStatus::NeedsProvider { offer } = status else {
        unreachable!("{status:?}")
    };
    assert_eq!(offer.provider.id, "grok");
    wait_failed(&mut h);
    h.sync();
    assert_eq!(h.rig.backend.started().len(), 1);
    let message = failure(&record_of(&h, &first));
    assert!(
        message.contains("no other connected model makes video"),
        "{message}"
    );
    h.stop();
}

#[test]
fn a_failure_that_is_not_every_route_gone_is_left_as_it_is() {
    let mut h = dispatching(true).start();
    let conversation = h.open();
    h.say(&conversation, "Make the post's video");
    let first = h.task_started();
    let other = "[every route failed: openai/sora-2 (rate-limited)]";
    finish(&h, &first, failed(other.to_string()));
    wait_failed(&mut h);
    h.sync();
    assert_eq!(h.rig.backend.started().len(), 1);
    let marks = routing::load(&h.rig.project.root.join(MARKER_DIR)).unwrap();
    assert!(marks.unfit.is_empty());
    h.stop();
}

#[test]
fn a_new_sora_only_design_is_saved_with_grok_fallbacks_and_says_so() {
    use super::media_routing::{asked, designing, game, saved};
    let rig = game(asked("video-maker", &[], &[]), AutonomyLevel::Autonomous);
    rig.backend.inner.on_models(Ok(catalog(true)));
    let providers = vec![
        provider("meta", "Meta", true),
        provider("openai", "OpenAI", true),
        provider("grok", "xAI Grok", true),
    ];
    let order = ["meta", "openai", "grok"].map(String::from).to_vec();
    rig.backend.inner.on_providers(Ok((providers, order)));
    let maker = video_maker();
    let draft = serde_json::json!({
        "id": "video-maker",
        "name": maker.name,
        "description": maker.description,
        "read_only": false,
        "needs": maker.needs,
        "model_reason": maker.model_reason,
        "graph": maker.graph,
    });
    let mut h = designing(rig, &draft);
    let saved = saved(&mut h, "video-maker");
    assert_eq!(
        generate_models(&saved.graph),
        [
            "sora-2",
            "sora-2-pro",
            "grok-imagine-video-1.5",
            "grok-imagine-video-1.5-lite",
            "grok-imagine-video",
        ]
    );
    assert!(
        saved.model_reason.ends_with(
            "PolyWright added grok-imagine-video-1.5, grok-imagine-video-1.5-lite, \
             grok-imagine-video to the generate stage as fallbacks from another provider."
        ),
        "{}",
        saved.model_reason
    );
    h.stop();
}

/// [`dispatching`] with Grok, where OpenAI shows no name.
fn nameless_openai() -> Rig {
    let rig = dispatching(true);
    let providers = vec![
        provider("meta", "Meta", true),
        provider("openai", "", true),
        provider("grok", "xAI Grok", true),
    ];
    let order = ["meta", "openai", "grok"].map(String::from).to_vec();
    rig.backend.inner.on_providers(Ok((providers, order)));
    rig
}

#[test]
fn gone_models_of_a_nameless_provider_start_again() {
    let mut h = nameless_openai().start();
    let conversation = h.open();
    h.say(&conversation, "Make the post's video");
    let first = h.task_started();
    finish(&h, &first, failed(SORA_GONE.to_string()));
    let second = h.rig.backend.wait_started(2)[1].clone();
    assert_eq!(generate_models(&second.graph)[0], "grok-imagine-video-1.5");
    wait_failed(&mut h);
    let marks = routing::load(&h.rig.project.root.join(MARKER_DIR)).unwrap();
    assert!(
        marks.unfit[0]
            .reason
            .starts_with("Its provider couldn't serve it")
    );
    h.stop();
}

#[test]
fn gone_models_that_cant_be_marked_still_fail_with_why() {
    let rig = dispatching(true);
    let marks = rig
        .project
        .root
        .join(MARKER_DIR)
        .join(polywright_core::capability::routing::UNFIT_FILE);
    std::fs::create_dir_all(&marks).unwrap();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Make the post's video");
    let first = h.task_started();
    finish(&h, &first, failed(SORA_GONE.to_string()));
    wait_failed(&mut h);
    assert!(marks.is_dir(), "nothing was written over the folder");
    let message = failure(&record_of(&h, &first));
    assert!(message.starts_with("sora-2 and sora-2-pro"), "{message}");
    h.stop();
}

#[test]
fn gone_models_whose_agent_cant_be_read_leave_the_failure_as_it_is() {
    let mut h = dispatching(true).start();
    let conversation = h.open();
    h.say(&conversation, "Make the post's video");
    let first = h.task_started();
    h.rig.store.fail.set("load_kinds");
    finish(&h, &first, failed(SORA_GONE.to_string()));
    wait_failed(&mut h);
    h.sync();
    assert_eq!(h.rig.backend.started().len(), 1);
    assert!(failure(&record_of(&h, &first)).starts_with(SORA_GONE));
    h.stop();
}

#[test]
fn gone_models_of_a_task_in_no_conversation_cant_start_again_and_say_why() {
    let unit = dispatching(true).unit();
    unit.service.snapshot().unwrap();
    let mut record = super::records::task(1, TaskStatus::Running { stage: None }, &[]);
    record.specialist = "campaign-video-maker".to_string();
    record.conversation = None;
    let args = crate::setup_flow::setup_args(
        "campaign-video-maker",
        "Video",
        "Make the post's video".to_string(),
    );
    let mut live = crate::tasks::LiveTask {
        record,
        activity: polywright_core::ActivityId(1),
        caller: None,
        scout: None,
        filing: false,
        interactions: std::collections::BTreeMap::new(),
        doing: Default::default(),
        stopping: false,
        accepts: None,
        blueprint: None,
        waiting: None,
        resolving: false,
        confirmed: Vec::new(),
        asked: false,
        retry: crate::retired::Retry::Once(Box::new(crate::retired::Again {
            args,
            context: Vec::new(),
            allow: Vec::new(),
        })),
    };
    let status = unit
        .service
        .gone_models(&mut live, failed(SORA_GONE.to_string()));
    let TaskStatus::Failed { message } = status else {
        unreachable!("{status:?}")
    };
    assert!(
        message.contains(
            "Starting the task again on grok-imagine-video-1.5 failed: its task belongs to no \
             conversation"
        ),
        "{message}"
    );
}

#[test]
fn gone_models_whose_agent_cant_be_made_ready_wait_for_a_model() {
    let unit = dispatching(true).unit();
    // The models are read once to say what went; then the task runner
    // can't be asked again, so the agent can't be made ready to run.
    unit.rig
        .backend
        .inner
        .on_models(Err(polywright_backend::BackendError::Unavailable(
            "down".to_string(),
        )));
    let mut record = super::records::task(1, TaskStatus::Running { stage: None }, &[]);
    record.specialist = "campaign-video-maker".to_string();
    record.conversation = None;
    let args = crate::setup_flow::setup_args(
        "campaign-video-maker",
        "Video",
        "Make the post's video".to_string(),
    );
    let mut live = crate::tasks::LiveTask {
        record,
        activity: polywright_core::ActivityId(1),
        caller: None,
        scout: None,
        filing: false,
        interactions: std::collections::BTreeMap::new(),
        doing: Default::default(),
        stopping: false,
        accepts: None,
        blueprint: None,
        waiting: None,
        resolving: false,
        confirmed: Vec::new(),
        asked: false,
        retry: crate::retired::Retry::Once(Box::new(crate::retired::Again {
            args,
            context: Vec::new(),
            allow: Vec::new(),
        })),
    };
    let status = unit
        .service
        .gone_models(&mut live, failed(SORA_GONE.to_string()));
    let TaskStatus::Failed { message } = status else {
        unreachable!("{status:?}")
    };
    assert!(
        message.contains("no other connected model makes video"),
        "{message}"
    );
    assert!(
        unit.rig.backend.started().is_empty(),
        "nothing started again"
    );
}

/// A failure whose models are gone and that asks the user for one speaks
/// through the request's card, which opens unless the user declined that
/// need before: then no card shows, and the Project Agent is owed the news.
#[test]
fn gone_models_that_open_a_request_note_it_and_a_declined_need_does_not() {
    let unit = dispatching(false).unit();
    let home = unit.service.open_conversation();
    let mut record = super::records::task(1, TaskStatus::Running { stage: None }, &[]);
    record.specialist = "campaign-video-maker".to_string();
    record.conversation = Some(home);
    let mut live = crate::tasks::LiveTask {
        record,
        activity: polywright_core::ActivityId(1),
        caller: None,
        scout: None,
        filing: false,
        interactions: std::collections::BTreeMap::new(),
        doing: Default::default(),
        stopping: false,
        accepts: None,
        blueprint: None,
        waiting: None,
        resolving: false,
        confirmed: Vec::new(),
        asked: false,
        retry: crate::retired::Retry::Once(Box::new(crate::retired::Again {
            args: crate::setup_flow::setup_args(
                "campaign-video-maker",
                "Video",
                "Make the post's video".to_string(),
            ),
            context: Vec::new(),
            allow: Vec::new(),
        })),
    };
    let status = unit
        .service
        .gone_models(&mut live, failed(SORA_GONE.to_string()));
    assert!(matches!(status, TaskStatus::Failed { .. }), "{status:?}");
    assert!(live.asked);
    let needs = unit
        .events()
        .into_iter()
        .find_map(|event| match event {
            Event::CapabilityNeeded { needs, .. } => Some(needs),
            _ => None,
        })
        .unwrap();
    unit.service.remember_declined(needs);
    live.asked = false;
    unit.service
        .gone_models(&mut live, failed(SORA_GONE.to_string()));
    assert!(!live.asked);
}
