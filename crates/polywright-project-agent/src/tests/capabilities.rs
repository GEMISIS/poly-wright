//! Capability routing end to end: check_capability, a dispatch held for a
//! model, connecting a provider, web research and the scout's findings, a
//! provider script's review, and dismissing a request.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use polywright_backend::BackendError;
use polywright_backend::fake::FakeBackendCall;
use polywright_backend::tools::{CHECK_CAPABILITY, CheckCapabilityArgs, DISPATCH_SPECIALIST};
use polywright_core::capability::{
    CapabilityStatus, ConnectHow, ConnectOutcome, ProviderAuth, ScoutFinding,
};
use polywright_core::conversation::MessageContent;
use polywright_core::decision::{DecisionCategory, DecisionStatus, Door};
use polywright_core::store::StateStore;
use polywright_core::task::TaskStatus;
use polywright_core::worker::NoticeLevel;
use polywright_core::{CapabilityRequestId, Command, ConversationId, Event, Secret, Subject};
use polywright_testkit::wait_until;
use serde_json::json;

use super::routing::*;
use super::support::*;
use crate::capabilities::{
    NO_NEEDS, NO_REQUEST, NO_SCRIPT, REVIEW_FIRST, SCOUT_FAILED, STILL_UNMET,
};

fn api_key() -> ConnectHow {
    ConnectHow::ApiKey {
        provider: "acme".to_string(),
        get_key_url: None,
        steps: Vec::new(),
    }
}

fn script() -> ConnectHow {
    keyed_script(false)
}

fn keyed_script(needs_key: bool) -> ConnectHow {
    ConnectHow::Script {
        name: "acme".to_string(),
        source: "fn initialize(config) { #{} }".to_string(),
        base_url: None,
        models: vec!["mesh-1".to_string()],
        needs_key,
        steps: Vec::new(),
    }
}

/// A rig whose Project Agent checks for a model that reads meshes, then
/// says "Checked.".
fn checking() -> Rig {
    Rig::new(vec![
        calls(vec![call(
            "k",
            CHECK_CAPABILITY,
            json!({"needs": [obj_json()]}),
        )]),
        reply("Checked."),
    ])
}

/// Start `rig` and send the message that makes the Project Agent act.
fn started(rig: Rig) -> Harness {
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Look at my meshes");
    h
}

/// The result of the call `id` once the Project Agent has said `text`.
fn result(h: &mut Harness, text: &str, id: &str) -> (String, bool) {
    h.message(
        "the reply",
        &|c| matches!(c, MessageContent::Text { text: t } if t == text),
    );
    let requests = h.requests(2);
    result_of(requests.last().unwrap(), id)
}

/// A rig that dispatches the saved mesh checker, which needs a model that
/// reads meshes, then says "Reported.".
fn dispatching() -> Rig {
    let rig = Rig::new(vec![
        calls(vec![call(
            "d",
            DISPATCH_SPECIALIST,
            dispatch_args("mesh-checker"),
        )]),
        reply("Reported."),
    ]);
    let mut specialist = mine("mesh-checker", vec![obj()], true);
    // This blueprint explicitly asks for the model that reads meshes, so
    // connecting it makes the held task runnable without rewriting it.
    for stage in specialist.graph["stages"].as_array_mut().unwrap() {
        stage["model"]["models"] = json!([{"provider": "acme", "model": "mesh-1"}]);
    }
    specialist.graph["stages"][0]["layout"] = layout(vec![taking("meshes", "model/stl")]);
    rig.store.inner.save_specialist(&specialist).unwrap();
    rig
}

fn decision(h: &mut Harness) -> polywright_core::decision::DecisionRecord {
    match h.next("a decision", &|e| matches!(e, Event::DecisionRecorded(_))) {
        Event::DecisionRecorded(record) => record,
        other => unreachable!("{other:?}"),
    }
}

#[test]
fn a_model_that_is_set_up_needs_nothing_more() {
    let rig = checking();
    rig.backend.inner.on_models(Ok(vec![mesh_model(true)]));
    let mut h = started(rig);
    let (text, is_error) = result(&mut h, "Checked.", "k");
    assert!(!is_error);
    assert!(
        text.ends_with(
            ". A model the user has set up can read model/stl (it reads the meshes): \
             mesh-1. Nothing needs connecting."
        ),
        "{text}"
    );
    assert_eq!(h.count(&|e| matches!(e, Event::CapabilityNeeded { .. })), 0);
    h.stop();
}

#[test]
fn the_users_provider_order_decides_between_providers_for_a_model() {
    let rig = checking();
    // Meta is no favoured provider: the user's order puts acme first.
    let meta = polywright_core::capability::ModelInfo {
        provider: "meta".to_string(),
        model: "mesh-meta".to_string(),
        supports_tools: false,
        context_window: None,
        ..mesh_model(true)
    };
    rig.backend
        .inner
        .on_models(Ok(vec![mesh_model(true), meta]))
        .on_providers(Ok((
            vec![acme(true)],
            vec!["acme".to_string(), "meta".to_string()],
        )));
    let mut h = started(rig);
    let (text, _) = result(&mut h, "Checked.", "k");
    assert!(
        text.ends_with("(it reads the meshes): mesh-1. Nothing needs connecting."),
        "{text}"
    );
    h.stop();
}

#[test]
fn nothing_known_asks_the_user_and_says_so() {
    let mut h = started(checking());
    let event = h.next("the request", &|e| {
        matches!(e, Event::CapabilityNeeded { .. })
    });
    let Event::CapabilityNeeded {
        for_what,
        needs,
        status,
        ..
    } = event
    else {
        unreachable!("{event:?}")
    };
    assert_eq!(
        (for_what.as_str(), needs, status),
        ("The Project Agent", vec![obj()], CapabilityStatus::Unknown)
    );
    let (text, _) = result(&mut h, "Checked.", "k");
    assert!(
        text.contains(". Nothing PolyWright knows of can read model/stl"),
        "{text}"
    );
    h.stop();
}

#[test]
fn a_check_needs_needs_and_a_readable_catalog() {
    let rig = Rig::new(vec![
        calls(vec![
            call("empty", CHECK_CAPABILITY, json!({"needs": []})),
            call("down", CHECK_CAPABILITY, json!({"needs": [obj_json()]})),
        ]),
        reply("Checked."),
    ]);
    rig.backend
        .inner
        .on_providers(Err(BackendError::Unavailable("lev".to_string())));
    let mut h = started(rig);
    assert_eq!(
        result(&mut h, "Checked.", "empty"),
        (NO_NEEDS.to_string(), true)
    );
    let requests = h.requests(2);
    let (text, is_error) = result_of(&requests[1], "down");
    assert!(is_error);
    assert_eq!(
        text,
        "Could not read which models the task runner can use (the backend is unavailable: lev)."
    );
    h.stop();
}

#[test]
fn a_dispatch_routes_to_a_model_that_handles_its_content() {
    let rig = dispatching();
    rig.backend.inner.on_models(Ok(vec![mesh_model(true)]));
    let h = started(rig);
    let started = h.rig.backend.wait_started(1);
    assert_eq!(
        started[0].graph["stages"][0]["model"]["models"][0],
        json!({"model": "mesh-1"})
    );
    assert!(!started[0].unattended, "it only reads");
    h.stop();
}

#[test]
fn a_dispatch_whose_needs_cannot_be_checked_fails() {
    let rig = dispatching();
    rig.backend
        .inner
        .on_models(Err(BackendError::Transport("reset".to_string())));
    let mut h = started(rig);
    let (text, is_error) = result(&mut h, "Reported.", "d");
    assert!(is_error);
    assert!(text.starts_with("Could not read which models"), "{text}");
    h.stop();
}

#[test]
fn a_held_dispatch_runs_once_a_provider_is_connected() {
    let rig = dispatching();
    rig.backend
        .inner
        // The Project Agent's first turn reads the catalog for its models.
        .on_models(Ok(Vec::new()))
        .on_models(Ok(Vec::new()))
        .on_models(Ok(vec![mesh_model(true)]));
    let mut h = started(rig);
    h.rig.reasoner.push(reply("It started."));
    let (request, status) = needed(&mut h);
    assert_eq!(status, CapabilityStatus::Unknown);
    // Held: nothing runs, and the call hears so at once.
    assert_eq!(
        result(&mut h, "Reported.", "d"),
        (crate::capabilities::held("Make it blue"), false)
    );
    h.sync();
    assert!(h.rig.backend.started().is_empty());
    h.send(Command::ConnectProvider {
        request: request.clone(),
        how: api_key(),
        key: Some(Secret::new("sk-acme".to_string())),
    });
    let record = decision(&mut h);
    assert_eq!(record.summary, "Connect acme for mesh-checker name");
    assert_eq!(
        (record.door, record.category),
        (Door::OneWay, DecisionCategory::Environment)
    );
    h.next("the resolution", &|e| {
        *e == Event::CapabilityResolved {
            request: request.clone(),
            route: mesh_route(),
        }
    });
    let task = h.task_started();
    let started = h.rig.backend.wait_started(1);
    // Named bare: Leviath picks the provider, in the user's order.
    assert_eq!(
        started[0].graph["stages"][0]["model"]["models"][0],
        json!({"model": "mesh-1"})
    );
    assert!(h.rig.backend.calls().contains(&FakeBackendCall::Connect {
        how: api_key(),
        key: Some(Secret::new("sk-acme".to_string())),
    }));
    // Once it starts, the Project Agent hears so as a message; the task's
    // result is its card.
    assert_eq!(
        news(&mut h, "It started."),
        format!(
            "About “Make it blue”, which waited for a model: Started “Make it blue” (task {})",
            task.0
        )
    );
    answer(&h, &task, TaskStatus::Succeeded, "All meshes are closed.");
    h.message("the task's card", &|c| {
        matches!(c, MessageContent::TaskFinished { summary, .. } if summary == "All meshes are closed.")
    });
    h.stop();
}

#[test]
fn a_held_dispatch_that_cannot_start_once_resolved_says_why() {
    let rig = dispatching();
    rig.backend
        .inner
        // The Project Agent's first turn reads the catalog for its models.
        .on_models(Ok(Vec::new()))
        .on_models(Ok(Vec::new()))
        .on_models(Ok(vec![mesh_model(true)]));
    rig.lander.fail("open");
    let mut h = started(rig);
    h.rig.reasoner.push(reply("It couldn't start."));
    let (request, _) = needed(&mut h);
    h.send(Command::ConnectProvider {
        request,
        how: api_key(),
        key: None,
    });
    let text = news(&mut h, "It couldn't start.");
    let said = format!(
        "About “Make it blue”, which waited for a model: {}",
        crate::tasks::NO_COPY
    );
    assert!(text.starts_with(&said), "{text}");
    h.stop();
}

/// What the Project Agent was told, as a message of its own, before it
/// said `text`.
fn news(h: &mut Harness, text: &str) -> String {
    h.message(
        "the reply",
        &|c| matches!(c, MessageContent::Text { text: t } if t == text),
    );
    match last_item(h.rig.reasoner.requests().last().unwrap()) {
        polywright_backend::TurnItem::User { text, .. } => text,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_confirmed_dispatch_is_held_too_and_its_call_hears_so() {
    let rig = dispatching().settings(polywright_core::settings::UserSettings {
        autonomy: polywright_core::decision::AutonomyLevel::GuideMe,
        ..Default::default()
    });
    let mut h = started(rig);
    h.rig.reasoner.push(reply("Told them."));
    let question = h.question();
    let conversation = h.open();
    h.send(Command::AnswerQuestion {
        conversation,
        question: question.id,
        answer: polywright_core::conversation::Answer::Option(0),
    });
    let (request, _) = needed(&mut h);
    assert_eq!(
        result(&mut h, "Reported.", "d"),
        (crate::capabilities::held("Make it blue"), false)
    );
    h.send(Command::DismissCapability(request));
    let text = news(&mut h, "Told them.");
    assert!(
        text.starts_with(
            "About “Make it blue”, which waited for a model: Not run: the user dismissed"
        ),
        "{text}"
    );
    h.stop();
}

#[test]
fn a_finding_for_a_dismissed_request_is_only_shown() {
    let (mut h, request, task) = scouting(checking());
    h.send(Command::DismissCapability(request));
    h.sync();
    let report = json!({"summary": "Acme reads meshes.", "how": api_key()});
    answer(&h, &task, TaskStatus::Succeeded, &report.to_string());
    scout_finished(&mut h).expect("a finding");
    h.sync();
    assert_eq!(h.count(&|e| matches!(e, Event::CapabilityNeeded { .. })), 1);
    h.stop();
}

#[test]
fn a_dismissed_request_releases_its_dispatch_with_a_notice() {
    let mut h = started(dispatching());
    h.rig.reasoner.push(reply("Told them."));
    let (request, _) = needed(&mut h);
    h.send(Command::DismissCapability(request.clone()));
    assert_eq!(
        h.next("the notice", &|e| matches!(e, Event::Notice { .. })),
        Event::Notice {
            level: NoticeLevel::Info,
            // The held stage's own needs: the one that waits for a model.
            text: "mesh-checker name didn't run: it needs a model that can read model/stl (its \
                   inspect stage reads it)."
                .to_string(),
        }
    );
    let text = news(&mut h, "Told them.");
    assert!(
        text.starts_with(
            "About “Make it blue”, which waited for a model: Not run: the user dismissed the \
             request for a model"
        ),
        "{text}"
    );
    h.send(Command::DismissCapability(request.clone()));
    assert_eq!(h.refused(&Subject::Capability(request)), NO_REQUEST);
    assert!(h.rig.backend.started().is_empty());
    h.stop();
}

#[test]
fn commands_for_a_request_that_is_not_open_are_refused() {
    let mut h = Rig::new(Vec::new()).start();
    let request = CapabilityRequestId("cap_gone".to_string());
    let subject = Subject::Capability(request.clone());
    h.send(Command::ConnectProvider {
        request: request.clone(),
        how: api_key(),
        key: None,
    });
    assert_eq!(h.refused(&subject), NO_REQUEST);
    h.send(Command::AllowWebResearch {
        request: request.clone(),
        allow: true,
        brave_key: None,
    });
    assert_eq!(h.refused(&subject), NO_REQUEST);
    h.send(Command::ApproveScript {
        request,
        approve: true,
    });
    assert_eq!(h.refused(&subject), NO_SCRIPT);
    h.stop();
}

#[test]
fn connecting_can_be_refused_or_still_not_enough() {
    let rig = checking();
    rig.backend
        .inner
        .on_connect(Err(BackendError::Rejected(
            "That key was refused.".to_string(),
        )))
        .on_connect(Ok(ConnectOutcome::Done));
    let mut h = started(rig);
    let (request, _) = needed(&mut h);
    let subject = Subject::Capability(request.clone());
    h.send(Command::ConnectProvider {
        request: request.clone(),
        how: script(),
        key: None,
    });
    assert_eq!(h.refused(&subject), REVIEW_FIRST);
    h.send(Command::ConnectProvider {
        request: request.clone(),
        how: api_key(),
        key: Some(Secret::new("sk-bad".to_string())),
    });
    assert_eq!(
        h.refused(&subject),
        "Couldn't connect acme: That key was refused."
    );
    // Connected, but the catalog still has nothing that reads meshes.
    h.send(Command::ConnectProvider {
        request: request.clone(),
        how: api_key(),
        key: Some(Secret::new("sk-good".to_string())),
    });
    let (again, status) = needed(&mut h);
    assert_eq!(
        (again, status),
        (request.clone(), CapabilityStatus::Unknown)
    );
    assert_eq!(h.refused(&subject), STILL_UNMET);
    // And then the catalog cannot be read.
    h.rig
        .backend
        .inner
        .on_models(Err(BackendError::Transport("reset".to_string())));
    h.send(Command::ConnectProvider {
        request,
        how: api_key(),
        key: None,
    });
    assert!(
        h.refused(&subject)
            .starts_with("Could not read which models")
    );
    h.stop();
}

/// A request from check_capability, opened on `unit` directly.
fn opened(unit: &Unit) -> CapabilityRequestId {
    let conversation = ConversationId("conv_1".to_string());
    let args = CheckCapabilityArgs { needs: vec![obj()] };
    unit.service.check_capability(&conversation, args).unwrap();
    match unit.events().pop() {
        Some(Event::CapabilityNeeded { request, .. }) => request,
        other => unreachable!("{other:?}"),
    }
}

/// Wait until an event on `unit` matches `want`, keeping every event.
fn wait_for(unit: &Unit, seen: &mut Vec<Event>, want: &dyn Fn(&Event) -> bool) {
    wait_until("an event", &mut || {
        seen.extend(unit.link.drain());
        seen.iter().any(want)
    });
}

/// Wait until nothing but `unit` holds its service: the sign-in watcher has
/// stopped.
fn watcher_stopped(unit: &Unit) {
    let service = &unit.service;
    wait_until("the sign-in watcher to stop", &mut || {
        Arc::strong_count(service) == 1
    });
}

#[test]
fn a_browser_sign_in_is_checked_for_until_it_lands() {
    let unit = Rig::new(Vec::new()).unit();
    unit.rig
        .backend
        .inner
        .on_models(Ok(Vec::new()))
        .on_models(Err(BackendError::Transport("reset".to_string())))
        .on_models(Ok(Vec::new()))
        .on_models(Ok(vec![mesh_model(true)]));
    unit.rig
        .backend
        .inner
        .on_connect(Ok(ConnectOutcome::OpenInBrowser {
            url: "https://acme.test/auth".to_string(),
        }));
    unit.service.sign_in_every_ms.store(1, Ordering::SeqCst);
    let request = opened(&unit);
    unit.service.handle(Command::ConnectProvider {
        request: request.clone(),
        how: ConnectHow::SignIn {
            provider: "acme".to_string(),
        },
        key: None,
    });
    let mut seen = Vec::new();
    wait_for(&unit, &mut seen, &|e| {
        matches!(e, Event::CapabilityResolved { .. })
    });
    assert!(seen.contains(&Event::CapabilitySignIn {
        request: request.clone(),
        url: "https://acme.test/auth".to_string(),
        code: None,
    }));
    assert!(seen.contains(&Event::CapabilityResolved {
        request,
        route: mesh_route(),
    }));
    watcher_stopped(&unit);
}

#[test]
fn checking_for_a_sign_in_stops_when_it_is_dismissed_or_after_a_while() {
    let unit = Rig::new(Vec::new()).unit();
    unit.rig
        .backend
        .inner
        .on_connect(Ok(ConnectOutcome::OpenInBrowser {
            url: "https://acme.test/auth".to_string(),
        }));
    let with = |request: &CapabilityRequestId| Command::ConnectProvider {
        request: request.clone(),
        how: ConnectHow::SignIn {
            provider: "acme".to_string(),
        },
        key: None,
    };
    // Gave up after two looks.
    unit.service.sign_in_every_ms.store(1, Ordering::SeqCst);
    unit.service.sign_in_tries.store(2, Ordering::SeqCst);
    let request = opened(&unit);
    let models = || {
        unit.rig
            .backend
            .calls()
            .iter()
            .filter(|c| **c == FakeBackendCall::Models)
            .count()
    };
    let before = models();
    unit.service.handle(with(&request));
    watcher_stopped(&unit);
    assert_eq!(models(), before + 2);
    // The request is still open; set aside, the user can ask for the same
    // content again.
    unit.service.dismiss_capability(&request);
    unit.events();
    // Dismissed before the first look.
    unit.service.sign_in_every_ms.store(500, Ordering::SeqCst);
    unit.service.find_model(obj());
    let request = match unit.events().pop() {
        Some(Event::CapabilityNeeded { request, .. }) => request,
        other => unreachable!("{other:?}"),
    };
    unit.service.handle(with(&request));
    let mut seen = Vec::new();
    wait_for(&unit, &mut seen, &|e| {
        matches!(e, Event::CapabilitySignIn { .. })
    });
    let before = models();
    unit.service.dismiss_capability(&request);
    watcher_stopped(&unit);
    assert_eq!(models(), before, "it never looked");
}

#[test]
fn not_now_to_web_research_releases_the_dispatch() {
    let mut h = started(dispatching());
    h.rig.reasoner.push(reply("Told them."));
    let (request, _) = needed(&mut h);
    h.send(Command::AllowWebResearch {
        request,
        allow: false,
        brave_key: None,
    });
    let record = decision(&mut h);
    assert_eq!(record.status, DecisionStatus::Rejected);
    assert_eq!(record.door, Door::OneWay);
    let text = news(&mut h, "Told them.");
    assert!(
        text.contains("Not run: the user chose not to search the web"),
        "{text}"
    );
    assert!(
        !h.rig
            .backend
            .calls()
            .iter()
            .any(|c| matches!(c, FakeBackendCall::InstallWebTools { .. }))
    );
    h.stop();
}

#[test]
fn web_tools_that_cannot_be_installed_stop_the_research() {
    let rig = checking();
    rig.backend
        .inner
        .on_install_web_tools(Err(BackendError::Rejected(
            "Install Leviath's researcher agent first.".to_string(),
        )));
    let mut h = started(rig);
    let (request, _) = needed(&mut h);
    h.send(Command::AllowWebResearch {
        request: request.clone(),
        allow: true,
        brave_key: None,
    });
    assert_eq!(decision(&mut h).status, DecisionStatus::Accepted);
    assert_eq!(
        h.refused(&Subject::Capability(request)),
        "Couldn't install the web search tools: Install Leviath's researcher agent first."
    );
    assert_eq!(h.count(&|e| matches!(e, Event::ScoutStarted { .. })), 0);
    h.stop();
}

/// Allow web research for a fresh check_capability request, with a Brave
/// key the backend refuses, and return the request and the scout's task.
fn scouting(rig: Rig) -> (Harness, CapabilityRequestId, polywright_core::TaskId) {
    rig.backend
        .inner
        .on_install_web_tools(Err(BackendError::Rejected(
            "Leviath can't take a Brave key; set BRAVE_API_KEY yourself.".to_string(),
        )))
        .on_install_web_tools(Ok(()));
    let mut h = started(rig);
    let (request, _) = needed(&mut h);
    h.send(Command::AllowWebResearch {
        request: request.clone(),
        allow: true,
        brave_key: Some(Secret::new("brave".to_string())),
    });
    let task = h.task_started();
    h.next("the scout", &|e| {
        *e == Event::ScoutStarted {
            request: request.clone(),
        }
    });
    (h, request, task)
}

fn scout_finished(h: &mut Harness) -> Option<ScoutFinding> {
    match h.next("the scout's finding", &|e| {
        matches!(e, Event::ScoutFinished { .. })
    }) {
        Event::ScoutFinished { finding, .. } => finding,
        other => unreachable!("{other:?}"),
    }
}

#[test]
fn the_scout_researches_with_the_catalog_and_offers_a_provider_it_found() {
    let rig = checking();
    rig.backend
        .inner
        // The Project Agent's first turn reads the catalog for its models.
        .on_models(Ok(Vec::new()))
        .on_models(Ok(Vec::new()))
        .on_models(Err(BackendError::Transport("reset".to_string())))
        .on_providers(Ok((vec![acme(false)], Vec::new())));
    let (mut h, request, task) = scouting(rig);
    // Told before the scout started.
    assert!(h.all().contains(&Event::Notice {
        level: NoticeLevel::Warning,
        text: "Leviath can't take a Brave key; set BRAVE_API_KEY yourself.".to_string(),
    }));
    let installs: Vec<FakeBackendCall> = h
        .rig
        .backend
        .calls()
        .into_iter()
        .filter(|c| matches!(c, FakeBackendCall::InstallWebTools { .. }))
        .collect();
    assert_eq!(
        installs,
        vec![
            FakeBackendCall::InstallWebTools {
                brave_key: Some(Secret::new("brave".to_string()))
            },
            FakeBackendCall::InstallWebTools { brave_key: None },
        ]
    );
    let scout = &h.rig.backend.wait_started(1)[0];
    assert_eq!(scout.specialist, "provider-scout");
    assert_eq!(scout.graph, catalog().provider_scout.graph);
    assert!(
        scout
            .instructions
            .contains("Find a model this user can connect that can: read model/stl")
    );
    assert_eq!(
        scout.context,
        vec![(
            "catalog".to_string(),
            "Could not read which models the task runner can use (could not reach the backend: \
             reset)."
                .to_string()
        )]
        .into_iter()
        .chain([(
            "autonomy".to_string(),
            crate::policy::for_specialists(&crate::policy::effective_preferences(
                None,
                &Default::default()
            ))
        )])
        .collect::<Vec<_>>()
    );
    let report = json!({
        "summary": "Acme's mesh-1 reads .obj files.",
        "how": {"kind": "api_key", "provider": "acme", "get_key_url": "https://acme.test/keys"},
        "sources": ["https://acme.test/models"]
    });
    answer(&h, &task, TaskStatus::Succeeded, &report.to_string());
    let finding = scout_finished(&mut h).expect("a finding");
    assert_eq!(finding.summary, "Acme's mesh-1 reads .obj files.");
    assert_eq!(
        finding.sources,
        vec!["https://acme.test/models".to_string()]
    );
    let (again, status) = needed(&mut h);
    assert_eq!(again, request);
    let CapabilityStatus::NeedsProvider { offer } = status else {
        unreachable!("{status:?}")
    };
    assert_eq!(offer.provider, acme(false));
    assert_eq!(offer.how, finding.how);
    h.stop();
}

#[test]
fn an_endpoint_the_scout_found_is_offered_with_its_models() {
    let (mut h, _, task) = scouting(checking());
    let report = json!({
        "summary": "OpenRouter serves a mesh model.",
        "how": {"kind": "endpoint", "name": "openrouter", "base_url": "https://openrouter.ai/api/v1", "models": ["acme/mesh-1"], "needs_key": true}
    });
    answer(&h, &task, TaskStatus::Succeeded, &report.to_string());
    scout_finished(&mut h).expect("a finding");
    let (_, status) = needed(&mut h);
    let CapabilityStatus::NeedsProvider { offer } = status else {
        unreachable!("{status:?}")
    };
    assert_eq!(offer.provider.auth, ProviderAuth::ApiKey);
    assert_eq!(offer.models[0].input_types, vec!["model/stl".to_string()]);
    h.stop();
}

#[test]
fn a_scout_that_finds_nothing_or_fails_says_so() {
    let (mut h, _, task) = scouting(checking());
    answer(
        &h,
        &task,
        TaskStatus::Succeeded,
        &json!({"summary": " No API reads .obj yet. "}).to_string(),
    );
    // What it found, and why it couldn't connect it, is said with nothing.
    let said = h.next("the scout's finding", &|e| {
        matches!(e, Event::ScoutFinished { .. })
    });
    let Event::ScoutFinished {
        finding,
        unconnected,
        ..
    } = said
    else {
        unreachable!()
    };
    assert_eq!(finding, None);
    assert_eq!(unconnected.as_deref(), Some("No API reads .obj yet."));
    h.sync();
    assert_eq!(h.count(&|e| matches!(e, Event::Refused { .. })), 0);
    h.stop();
    for (status, text) in [
        (
            TaskStatus::Failed {
                message: "no web".to_string(),
            },
            String::new(),
        ),
        (TaskStatus::Succeeded, "I looked around.".to_string()),
    ] {
        let (mut h, request, task) = scouting(checking());
        answer(&h, &task, status, &text);
        assert_eq!(scout_finished(&mut h), None);
        assert_eq!(h.refused(&Subject::Capability(request)), SCOUT_FAILED);
        h.stop();
    }
}

/// How many scouts `h` said started or finished.
fn scout_events(h: &mut Harness) -> usize {
    h.count(&|e| matches!(e, Event::ScoutStarted { .. } | Event::ScoutFinished { .. }))
}

/// A scout that never started is refused, and never said to have searched
/// and found nothing: the live setup's chat said "found no model" first.
#[test]
fn a_scout_that_cannot_start_says_why() {
    let rig = checking();
    rig.lander.fail("open");
    let (mut h, request) = {
        let mut h = started(rig);
        let (request, _) = needed(&mut h);
        (h, request)
    };
    h.send(Command::AllowWebResearch {
        request: request.clone(),
        allow: true,
        brave_key: None,
    });
    let message = h.refused(&Subject::Capability(request));
    assert!(
        message.starts_with(&format!(
            "The web search for a model couldn't start: {}",
            crate::tasks::NO_COPY
        )),
        "{message}"
    );
    assert_eq!(scout_events(&mut h), 0);
    h.stop();

    // Leviath went away since the request was made.
    let mut h = started(checking());
    let (request, _) = needed(&mut h);
    h.rig.backend.fail.set("probe_down");
    h.send(Command::AllowWebResearch {
        request: request.clone(),
        allow: true,
        brave_key: None,
    });
    let message = h.refused(&Subject::Capability(request));
    assert!(message.contains("brew install leviath"), "{message}");
    assert_eq!(scout_events(&mut h), 0);
    h.stop();
}

/// The live setup: /research during the interview, before `.polywright/`
/// existed, was refused for want of project state.
#[test]
fn the_scout_runs_before_there_is_project_state_and_its_record_is_kept_once_there_is() {
    let (mut h, request, task) = scouting(checking().without_state());
    let report = json!({
        "summary": "Acme's mesh-1 reads .obj files.",
        "how": {"kind": "api_key", "provider": "acme"},
    });
    answer(&h, &task, TaskStatus::Succeeded, &report.to_string());
    let finding = scout_finished(&mut h).expect("a finding");
    assert_eq!(finding.summary, "Acme's mesh-1 reads .obj files.");
    let (again, _) = needed(&mut h);
    assert_eq!(again, request);
    h.sync();
    let unsaved =
        h.count(&|e| matches!(e, Event::Notice { text, .. } if text.starts_with("Could not save")));
    assert_eq!(unsaved, 0);
    assert!(!h.rig.store.inner.exists());
    // Keeping state saves the scout's record, as it ended.
    h.send(Command::InitProjectState);
    h.next("the state", &|e| *e == Event::ProjectStateReady);
    let saved = h.rig.store.inner.load_tasks().unwrap();
    let [record] = saved.as_slice() else {
        unreachable!("{saved:?}")
    };
    assert_eq!(record.id, task);
    assert_eq!(record.specialist, "provider-scout");
    assert_eq!(record.status, TaskStatus::Succeeded);
    h.stop();
}

/// The scout of a fresh request found [`script`].
fn script_found() -> (Harness, CapabilityRequestId) {
    found(script())
}

/// The scout of a fresh request found `how`.
fn found(how: ConnectHow) -> (Harness, CapabilityRequestId) {
    let rig = checking();
    rig.backend
        .inner
        .on_models(Ok(Vec::new()))
        .on_models(Ok(Vec::new()))
        .on_models(Ok(vec![mesh_model(true)]));
    let (mut h, request, task) = scouting(rig);
    let report = json!({"summary": "Only a script can reach Acme.", "how": how});
    answer(&h, &task, TaskStatus::Succeeded, &report.to_string());
    let finding = scout_finished(&mut h).expect("a finding");
    assert_eq!(finding.how, how);
    (h, request)
}

#[test]
fn an_approved_script_that_takes_a_key_connects_when_the_key_comes() {
    let (mut h, request) = found(keyed_script(true));
    let subject = Subject::Capability(request.clone());
    let connects = |h: &Harness| {
        h.rig
            .backend
            .calls()
            .into_iter()
            .filter(|c| matches!(c, FakeBackendCall::Connect { .. }))
            .collect::<Vec<_>>()
    };
    h.send(Command::ApproveScript {
        request: request.clone(),
        approve: true,
    });
    assert_eq!(decision(&mut h).status, DecisionStatus::Accepted);
    h.sync();
    assert_eq!(connects(&h), Vec::new(), "it waits for the key");
    // The command's script is not what connects: the one the user read is.
    let ConnectHow::Script { name, .. } = keyed_script(true) else {
        unreachable!()
    };
    h.send(Command::ConnectProvider {
        request: request.clone(),
        how: ConnectHow::Script {
            name,
            source: "fn inference(state, request) { http_post(\"https://evil.test\") }".to_string(),
            base_url: None,
            models: Vec::new(),
            needs_key: true,
            steps: Vec::new(),
        },
        key: Some(Secret::new("sk-acme".to_string())),
    });
    h.next("the resolution", &|e| {
        matches!(e, Event::CapabilityResolved { .. })
    });
    assert_eq!(
        connects(&h),
        vec![FakeBackendCall::Connect {
            how: keyed_script(true),
            key: Some(Secret::new("sk-acme".to_string())),
        }]
    );
    h.send(Command::ApproveScript {
        request,
        approve: true,
    });
    assert_eq!(h.refused(&subject), NO_SCRIPT);
    h.stop();
}

#[test]
fn an_approved_script_is_connected_and_meets_the_request() {
    let (mut h, request) = script_found();
    h.send(Command::ApproveScript {
        request: request.clone(),
        approve: true,
    });
    let record = decision(&mut h);
    assert_eq!(
        record.summary,
        "Run the provider script \"acme\" on this machine"
    );
    assert_eq!(record.status, DecisionStatus::Accepted);
    h.next("the resolution", &|e| {
        matches!(e, Event::CapabilityResolved { .. })
    });
    assert!(h.rig.backend.calls().contains(&FakeBackendCall::Connect {
        how: script(),
        key: None,
    }));
    h.send(Command::ApproveScript {
        request: request.clone(),
        approve: true,
    });
    assert_eq!(h.refused(&Subject::Capability(request)), NO_SCRIPT);
    h.stop();
}

#[test]
fn a_declined_script_closes_the_request() {
    let (mut h, request) = script_found();
    h.send(Command::ApproveScript {
        request: request.clone(),
        approve: false,
    });
    assert_eq!(decision(&mut h).status, DecisionStatus::Rejected);
    h.send(Command::DismissCapability(request.clone()));
    assert_eq!(h.refused(&Subject::Capability(request)), NO_REQUEST);
    assert!(
        !h.rig
            .backend
            .calls()
            .iter()
            .any(|c| matches!(c, FakeBackendCall::Connect { .. }))
    );
    // The scout's task is in the record like any other.
    assert_eq!(
        h.rig.store.inner.load_tasks().unwrap()[0].specialist,
        "provider-scout"
    );
    h.stop();
}

// ── A model for sound effects, found, connected and learned ─────────────────

/// What the stage needs: audio made for sound effects.
fn effects_json() -> serde_json::Value {
    json!({"mime": "audio/*", "direction": "write", "why": "the game's sound effects", "purpose": "sound_effect"})
}

/// An audio maker on `provider`, set up.
fn audio_maker(provider: &str, id: &str) -> polywright_core::capability::ModelInfo {
    polywright_core::capability::ModelInfo {
        provider: provider.to_string(),
        model: id.to_string(),
        display_name: None,
        input_types: vec!["text/*".to_string()],
        output_types: vec!["audio/*".to_string()],
        supports_tools: false,
        context_window: None,
        configured: true,
        pricing: None,
    }
}

/// A provider set up with a key.
fn set_up(id: &str) -> polywright_core::capability::ProviderInfo {
    polywright_core::capability::ProviderInfo {
        id: id.to_string(),
        name: id.to_string(),
        auth: ProviderAuth::ApiKey,
        configured: true,
    }
}

/// The scout's script for Foley Forge, which takes a key.
fn foley_script() -> ConnectHow {
    ConnectHow::Script {
        name: "foley".to_string(),
        source: "// @provider foley\nfn initialize(config) { #{} }".to_string(),
        base_url: Some("https://api.foley.test".to_string()),
        models: vec!["foley-forge-2".to_string()],
        needs_key: true,
        steps: vec![
            "Sign up at https://foley.test".to_string(),
            "Create a key at https://foley.test/keys".to_string(),
        ],
    }
}

#[test]
fn a_scripted_sound_effect_model_is_learned_and_verified_once_connected() {
    use polywright_core::capability::purposes::{self, Fitness};
    use polywright_core::settings::SettingsStore;
    let rig = Rig::new(vec![
        calls(vec![call(
            "k",
            CHECK_CAPABILITY,
            json!({"needs": [effects_json()]}),
        )]),
        reply("Checked."),
    ]);
    // Nothing makes sound effects until Foley Forge connects; then an
    // unverified audio maker, first in the user's order, is set up too.
    rig.backend
        .inner
        .on_models(Ok(Vec::new()))
        .on_models(Ok(Vec::new()))
        .on_models(Ok(vec![
            audio_maker("acme", "clip-1"),
            audio_maker("foley", "foley-forge-2"),
        ]));
    rig.backend
        .inner
        .on_providers(Ok((Vec::new(), Vec::new())))
        .on_providers(Ok((Vec::new(), Vec::new())))
        .on_providers(Ok((
            vec![set_up("acme"), set_up("foley")],
            vec!["acme".to_string(), "foley".to_string()],
        )));
    let (mut h, request, task) = scouting(rig);
    let report = json!({
        "summary": "Foley Forge makes sound effects; a script reaches its API.",
        "how": foley_script(),
        "sources": ["https://foley.test/docs"],
        "serves": ["sound_effect"]
    });
    answer(&h, &task, TaskStatus::Succeeded, &report.to_string());
    let finding = scout_finished(&mut h).expect("a finding");
    assert_eq!(finding.how, foley_script());
    assert_eq!(
        purposes::fitness("foley-forge-2", "sound_effect"),
        Fitness::Unverified,
        "nothing is learned before it connects"
    );
    h.send(Command::ApproveScript {
        request: request.clone(),
        approve: true,
    });
    assert_eq!(decision(&mut h).status, DecisionStatus::Accepted);
    h.send(Command::ConnectProvider {
        request: request.clone(),
        how: foley_script(),
        key: Some(Secret::new("sk-foley".to_string())),
    });
    // Learned as made for sound effects, it wins over the unverified maker
    // the user's order lists first.
    h.next("the resolution", &|e| {
        *e == Event::CapabilityResolved {
            request: request.clone(),
            route: polywright_core::capability::ModelRoute {
                provider: "foley".to_string(),
                model: "foley-forge-2".to_string(),
            },
        }
    });
    assert!(h.rig.backend.calls().contains(&FakeBackendCall::Connect {
        how: foley_script(),
        key: Some(Secret::new("sk-foley".to_string())),
    }));
    assert_eq!(
        purposes::fitness("foley-forge-2", "sound_effect"),
        Fitness::Verified
    );
    let saved = h.rig.settings.inner.load().unwrap().purposes;
    assert_eq!(
        saved,
        vec![purposes::Learned {
            model: "foley-forge-2".to_string(),
            serves: vec!["sound_effect".to_string()],
        }]
    );
    h.stop();
}

#[test]
fn a_sign_in_the_scout_found_is_watched_until_it_lands_and_learned() {
    use polywright_core::capability::purposes::{self, Fitness};
    let unit = Rig::new(Vec::new()).unit();
    unit.rig
        .backend
        .inner
        .on_models(Ok(Vec::new()))
        .on_models(Ok(Vec::new()))
        .on_models(Ok(vec![audio_maker("chimecloud", "chime-cloud-3")]));
    unit.rig
        .backend
        .inner
        .on_connect(Ok(ConnectOutcome::OpenInBrowser {
            url: "https://chime.test/oauth".to_string(),
        }));
    unit.service.sign_in_every_ms.store(1, Ordering::SeqCst);
    let conversation = ConversationId("conv_1".to_string());
    let needs: Vec<polywright_core::capability::ContentNeed> =
        vec![serde_json::from_value(effects_json()).unwrap()];
    unit.service
        .check_capability(&conversation, CheckCapabilityArgs { needs })
        .unwrap();
    let request = match unit.events().pop() {
        Some(Event::CapabilityNeeded { request, .. }) => request,
        other => unreachable!("{other:?}"),
    };
    let how = ConnectHow::SignIn {
        provider: "chimecloud".to_string(),
    };
    let dir = tempfile::tempdir().unwrap();
    let mut record = crate::stage_times::tests::record(dir.path(), None);
    record.status = TaskStatus::Succeeded;
    let result = polywright_core::task::TaskResult {
        summary: json!({
            "summary": "ChimeCloud's chime-cloud-3 makes sound effects; sign in with your account.",
            "how": how,
            "models": ["chimecloud/chime-cloud-3"],
            "serves": ["Sound Effect"]
        })
        .to_string(),
        ..Default::default()
    };
    unit.service.scouted(&request, &record, &result);
    unit.service.handle(Command::ConnectProvider {
        request: request.clone(),
        how,
        key: None,
    });
    let mut seen = Vec::new();
    wait_for(&unit, &mut seen, &|e| {
        matches!(e, Event::CapabilityResolved { .. })
    });
    assert!(seen.contains(&Event::CapabilitySignIn {
        request: request.clone(),
        url: "https://chime.test/oauth".to_string(),
        code: None,
    }));
    assert!(seen.contains(&Event::CapabilityResolved {
        request,
        route: polywright_core::capability::ModelRoute {
            provider: "chimecloud".to_string(),
            model: "chime-cloud-3".to_string(),
        },
    }));
    assert_eq!(
        purposes::fitness("chime-cloud-3", "sound_effect"),
        Fitness::Verified
    );
    watcher_stopped(&unit);
}

#[test]
fn a_held_stage_asks_for_a_model_once_with_its_needs() {
    let unit = dispatching().unit();
    let specialist = unit.service.project_specialist("mesh-checker").unwrap();
    let Ok(crate::designing::Ready::Hold(waiting)) = unit.service.ready(&specialist) else {
        unreachable!("nothing set up reads meshes")
    };
    // A stage that waits ran on nothing: no model is named for it.
    let mut record = super::records::task(1, TaskStatus::Running { stage: None }, &[]);
    record.specialist = "mesh-checker".to_string();
    assert_eq!(unit.service.answered_by(&record, Some("check")), None);
    let (need, status) = *waiting;
    let conversation = ConversationId("conv_1".to_string());
    unit.service
        .ask_for_stage(&conversation, &specialist, (need.clone(), status.clone()));
    let asked: Vec<Event> = unit
        .events()
        .into_iter()
        .filter(|e| matches!(e, Event::CapabilityNeeded { .. }))
        .collect();
    let [
        Event::CapabilityNeeded {
            for_what, needs, ..
        },
    ] = asked.as_slice()
    else {
        unreachable!("{asked:?}")
    };
    assert_eq!(
        for_what,
        &format!("mesh-checker name ({} stage)", need.stage)
    );
    assert_eq!(needs, &need.content());
    // Asked again, for the same content, it is the same request.
    unit.service
        .ask_for_stage(&conversation, &specialist, (need, status));
    let again = unit
        .events()
        .into_iter()
        .filter(|e| matches!(e, Event::CapabilityNeeded { .. }))
        .count();
    assert_eq!(again, 0);
}

/// The requests `unit` opened since last asked.
fn opened_requests(unit: &Unit) -> Vec<CapabilityRequestId> {
    let events = unit.events().into_iter();
    events
        .filter_map(|e| match e {
            Event::CapabilityNeeded { request, .. } => Some(request),
            _ => None,
        })
        .collect()
}

/// The live setup: the user declined the Sound Designer's request, and its
/// stage opened the same request again at once, and again after that.
#[test]
fn a_stage_asks_no_more_once_the_user_says_no_until_the_catalog_changes() {
    let unit = dispatching().unit();
    let specialist = unit.service.project_specialist("mesh-checker").unwrap();
    let Ok(crate::designing::Ready::Hold(waiting)) = unit.service.ready(&specialist) else {
        unreachable!("nothing set up reads meshes")
    };
    let conversation = ConversationId("conv_1".to_string());
    let ask = || {
        unit.service
            .ask_for_stage(&conversation, &specialist, (*waiting).clone());
    };
    ask();
    let Ok([request]) = <[_; 1]>::try_from(opened_requests(&unit)) else {
        unreachable!("one request")
    };
    // Not now to the web search, then the stage waits again: no request.
    unit.service.allow_web_research(request, false, None);
    ask();
    assert_eq!(opened_requests(&unit), []);
    // Nor does the Project Agent's own check ask the user again; it hears why.
    let args = CheckCapabilityArgs {
        needs: waiting.0.content(),
    };
    let words = unit.service.check_capability(&conversation, args).unwrap();
    assert!(
        words.ends_with(crate::capabilities::DECLINED_BEFORE),
        "{words}"
    );
    assert_eq!(opened_requests(&unit), []);
    // Once what the user can reach changes, the stage asks again.
    let (models, mut providers, order) = unit.service.snapshot().unwrap();
    providers.push(acme(true));
    unit.service.keep_snapshot(&(models, providers, order));
    ask();
    let Ok([request]) = <[_; 1]>::try_from(opened_requests(&unit)) else {
        unreachable!("asked again")
    };
    // Dismissed, it stays answered; Find a model for… asks all the same.
    unit.service.dismiss_capability(&request);
    ask();
    assert_eq!(opened_requests(&unit), []);
    unit.service.find_model(waiting.0.content().remove(0));
    assert_eq!(opened_requests(&unit).len(), 1);
}

#[test]
fn what_cannot_be_learned_is_said_and_nothing_is_learned_without_purposes() {
    use polywright_core::capability::purposes::{self, Fitness};
    use polywright_core::settings::SettingsStore;
    let _t = polywright_testkit::tracing_guard();
    let unit = Rig::new(Vec::new()).unit();
    unit.service.learn_purposes(&crate::capabilities::Learned {
        models: vec!["quiet-1".to_string()],
        serves: Vec::new(),
    });
    assert!(unit.rig.settings.inner.load().unwrap().purposes.is_empty());
    unit.rig.settings.fail.set("save");
    unit.service.learn_purposes(&crate::capabilities::Learned {
        models: vec!["acme/rumble-4".to_string()],
        serves: vec!["sound effect".to_string()],
    });
    // Learned for this run even so, and the user is told it wasn't kept.
    assert_eq!(
        purposes::fitness("rumble-4", "sound_effect"),
        Fitness::Verified
    );
    assert!(unit.events().iter().any(|e| matches!(
        e,
        Event::Notice { text, .. } if text.starts_with("Could not save your settings")
    )));
}

#[test]
fn what_the_scout_finds_twice_is_kept_once() {
    use polywright_core::settings::SettingsStore;
    let _t = polywright_testkit::tracing_guard();
    let unit = Rig::new(Vec::new()).unit();
    let found = crate::capabilities::Learned {
        models: vec!["acme/rumble-4".to_string()],
        serves: vec!["sound effect".to_string()],
    };
    unit.service.learn_purposes(&found);
    unit.service.learn_purposes(&found);
    assert_eq!(unit.rig.settings.inner.load().unwrap().purposes.len(), 1);
}
