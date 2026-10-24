use polywright_backend::fake::FakeBackendCall;
use polywright_backend::tools::DISPATCH_SPECIALIST;
use polywright_core::capability::resolve::META;
use polywright_core::capability::{ModelInfo, ProviderAuth, ProviderInfo};
use polywright_core::settings::UserSettings;
use polywright_core::store::StateStore;
use polywright_core::{ConversationId, Event};
use serde_json::json;

use super::*;
use crate::tests::support::*;

/// A text model of `provider`, set up, taking tools.
fn text(provider: &str, id: &str) -> ModelInfo {
    ModelInfo {
        provider: provider.to_string(),
        model: id.to_string(),
        display_name: None,
        input_types: vec!["text/*".to_string()],
        output_types: vec!["text/*".to_string()],
        supports_tools: true,
        context_window: None,
        configured: true,
        pricing: None,
    }
}

/// Meta, set up, serving Muse Spark and, when `wonder`, Muse Wonder.
fn muses(wonder: bool) -> Snapshot {
    let mut models = vec![text(META, MUSE_SPARK)];
    if wonder {
        models.push(text(META, MUSE_WONDER));
    }
    let meta = ProviderInfo {
        id: META.to_string(),
        name: "Meta".to_string(),
        auth: ProviderAuth::ApiKey,
        configured: true,
    };
    (models, vec![meta], vec![META.to_string()])
}

fn spark() -> Value {
    json!({"models": [{"model": MUSE_SPARK}], "allow_user_default": false})
}

/// A coder-like graph: an investigation, a plan open only by its task, a
/// defined build, and a stage on a model the user chose.
fn graph() -> Value {
    json!({"stages": [
        {"name": "investigate", "clarity": "open", "tools": ["read_file"], "model": spark()},
        {"name": "plan", "clarity": "by_task", "tools": ["read_file"], "model": spark()},
        {"name": "implement", "clarity": "defined", "tools": ["write_file"], "model": spark()},
        {"name": "consult", "clarity": "open", "model": {"models": [{"model": "claude-x"}]}},
    ]})
}

fn models_of(graph: &Value, stage: usize) -> Value {
    graph["stages"][stage]["model"]["models"].clone()
}

fn wonder_first() -> Value {
    json!([
        {"model": MUSE_WONDER},
        {"model": MUSE_SPARK},
    ])
}

#[test]
fn every_spelling_of_a_muse_model_gets_its_one_name() {
    let mut graph = json!({"stages": [
        {"name": "a", "model": {"models": [
            {"model": "muse-wonder"},
            {"provider": "openrouter", "model": "meta/muse-spark-1.3"},
            {"model": "meta/muse-spark-1.3"},
            {"model": MUSE_SPARK},
            {"model": "claude-x"},
        ]}},
        {"name": "b"},
    ]});
    assert!(muse_names(&mut graph));
    // A provider-pinned entry keeps the id its provider takes.
    assert_eq!(
        models_of(&graph, 0),
        json!([
            {"model": MUSE_WONDER},
            {"provider": "openrouter", "model": "meta/muse-spark-1.3"},
            {"model": MUSE_SPARK},
            {"model": "claude-x"},
        ])
    );
    assert!(!muse_names(&mut graph), "already named");
}

#[test]
fn a_wonder_an_agent_wrote_is_taken_out_wherever_a_stage_names_it() {
    let mut graph = json!({"stages": [
        {"name": "a", "model": {"models": [{"model": "muse-wonder"}, {"model": MUSE_SPARK}]}},
        {"name": "b", "model": {"models": [{"provider": "meta", "model": MUSE_WONDER}]}},
        {"name": "c", "model": {"models": []}},
        {"name": "d", "model": {"model": "meta/muse-wonder"}},
        {"name": "e", "model": {
            "models": [{"model": "claude-x"}],
            "compaction": {"provider": "meta", "model": "muse-wonder-1.0"},
            "fallback": [{"model": "muse-wonder"}, {"model": "gpt-x"}],
            "request_timeout_secs": 900,
        }},
        {"name": "f"},
    ]});
    no_wonder(&mut graph);
    assert_eq!(models_of(&graph, 0), json!([{"model": MUSE_SPARK}]));
    assert_eq!(models_of(&graph, 1), json!([{"model": MUSE_SPARK}]));
    assert_eq!(models_of(&graph, 2), json!([]));
    assert_eq!(graph["stages"][3]["model"], json!({"model": MUSE_SPARK}));
    assert_eq!(
        graph["stages"][4]["model"],
        json!({
            "models": [{"model": "claude-x"}],
            "compaction": {"provider": "meta", "model": MUSE_SPARK},
            "fallback": [{"model": "gpt-x"}],
            "request_timeout_secs": 900,
        })
    );
    assert_eq!(graph["stages"][5], json!({"name": "f"}));
}

#[test]
fn open_stages_go_to_wonder_first_and_by_task_ones_only_for_an_ambiguous_task() {
    let (models, providers, order) = muses(true);
    let catalog = Catalog {
        models: &models,
        providers: &providers,
        order: &order,
    };
    // Not ambiguous: only the investigation moves; the stage on a model the
    // user chose is left alone.
    let mut plain = graph();
    let marks = clarity::take(&mut plain);
    let said = deepen(&mut plain, &marks, false, &catalog);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].starts_with("investigate runs on Muse Wonder"));
    assert_eq!(models_of(&plain, 0), wonder_first());
    assert_eq!(models_of(&plain, 1), json!([{"model": MUSE_SPARK}]));
    assert_eq!(models_of(&plain, 2), json!([{"model": MUSE_SPARK}]));
    assert_eq!(models_of(&plain, 3), json!([{"model": "claude-x"}]));
    // Ambiguous: the plan moves too; the defined build never does.
    let mut ambiguous = graph();
    let marks = clarity::take(&mut ambiguous);
    let said = deepen(&mut ambiguous, &marks, true, &catalog);
    assert_eq!(said.len(), 2, "{said:?}");
    assert_eq!(models_of(&ambiguous, 1), wonder_first());
    assert_eq!(models_of(&ambiguous, 2), json!([{"model": MUSE_SPARK}]));
    // Without Muse Wonder set up, nothing moves.
    let (models, providers, order) = muses(false);
    let catalog = Catalog {
        models: &models,
        providers: &providers,
        order: &order,
    };
    let mut without = graph();
    let marks = clarity::take(&mut without);
    assert_eq!(
        deepen(&mut without, &marks, true, &catalog),
        Vec::<String>::new()
    );
    assert_eq!(models_of(&without, 0), json!([{"model": MUSE_SPARK}]));
}

#[test]
fn a_stage_with_no_model_list_or_name_is_not_moved() {
    let pick = StagePick::Model {
        route: polywright_core::capability::ModelRoute {
            provider: META.to_string(),
            model: MUSE_WONDER.to_string(),
        },
        bare: true,
    };
    let mut graph = json!({"stages": [{"name": "a"}]});
    assert!(!put_first(&mut graph, "a", &pick));
    assert!(!put_first(&mut graph, "missing", &pick));
    let mut empty = json!({"stages": [{"name": "a", "model": {"models": []}}]});
    assert!(!put_first(&mut empty, "a", &pick));
}

/// A rig whose task runner reports `snapshot`.
fn rig(snapshot: Snapshot) -> Rig {
    let (models, providers, order) = snapshot;
    let rig = Rig::new(Vec::new());
    rig.backend.inner.on_models(Ok(models));
    rig.backend.inner.on_providers(Ok((providers, order)));
    rig
}

#[test]
fn a_launch_takes_the_markings_out_and_moves_open_stages_when_wonder_is_available() {
    // No Muse Wonder set up: everything stays on Muse Spark, named bare;
    // Leviath never sees a marking.
    let unit = rig(muses(false)).unit();
    let mut off = graph();
    assert_eq!(
        unit.service.launch_graph(&mut off, true),
        Vec::<String>::new()
    );
    assert!(off["stages"][0].get("clarity").is_none());
    assert_eq!(models_of(&off, 0), json!([{"model": MUSE_SPARK}]));
    drop(unit);
    // With Muse Wonder set up: the open stages lead with it.
    let unit = rig(muses(true)).unit();
    let mut on = graph();
    let said = unit.service.launch_graph(&mut on, true);
    assert_eq!(said.len(), 2, "{said:?}");
    assert_eq!(
        models_of(&on, 1),
        json!([
            {"model": MUSE_WONDER},
            {"model": MUSE_SPARK},
        ])
    );
    drop(unit);
    // What the task runner offers can't be read: the markings still go.
    let rig = Rig::new(Vec::new());
    rig.backend
        .inner
        .on_models(Err(polywright_backend::BackendError::Transport(
            "reset".to_owned(),
        )));
    let unit = rig.unit();
    let mut unread = graph();
    assert_eq!(
        unit.service.launch_graph(&mut unread, true),
        Vec::<String>::new()
    );
    assert!(unread["stages"][1].get("clarity").is_none());
    assert_eq!(models_of(&unread, 1), json!([{"model": MUSE_SPARK}]));
}

#[test]
fn the_catalog_is_kept_once_read_and_never_read_for_a_reroute() {
    let unit = rig(muses(true)).unit();
    assert!(unit.service.cached_snapshot().is_none());
    // No catalog yet: a browsing stage on a model nobody knows is left
    // alone, and nothing is asked of the task runner.
    let needs = vec![StageNeed {
        stage: "explore".to_string(),
        tools: true,
        ..StageNeed::default()
    }];
    let pinned = json!({"stages": [
        {"name": "explore", "model": {"models": [{"model": "tiny-1"}]}},
    ]});
    let mut graph = pinned.clone();
    let before = unit.rig.backend.calls().len();
    unit.service.reroute_browsing(&mut graph, &needs);
    assert_eq!(graph, pinned);
    assert_eq!(unit.rig.backend.calls().len(), before);
    // Read once, it is kept.
    let read = unit.service.snapshot().unwrap();
    assert_eq!(unit.service.cached_snapshot().as_deref(), Some(&read));
    let reads = unit.rig.backend.calls().len();
    unit.service.reroute_browsing(&mut graph, &needs);
    assert_eq!(graph, pinned, "a model the catalog doesn't know stays");
    assert_eq!(unit.rig.backend.calls().len(), reads, "read from the cache");
}

#[test]
fn a_browsing_stage_pinned_to_a_model_known_not_to_browse_is_rerouted() {
    let (mut models, providers, order) = muses(false);
    let small = ModelInfo {
        context_window: Some(8_000),
        ..text("small", "tiny-1")
    };
    let toolless = ModelInfo {
        supports_tools: false,
        ..text("small", "mute-1")
    };
    models.extend([small, toolless, text("small", "roomy-1")]);
    let unit = rig((models, providers, order)).unit();
    unit.service.snapshot().unwrap();
    let browse = |stage: &str| StageNeed {
        stage: stage.to_string(),
        tools: true,
        ..StageNeed::default()
    };
    let quiet = StageNeed {
        stage: "write".to_string(),
        ..StageNeed::default()
    };
    let needs = vec![
        browse("a"),
        browse("b"),
        browse("c"),
        browse("d"),
        quiet.clone(),
    ];
    let mut graph = json!({"stages": [
        {"name": "a", "model": {"models": [{"model": "tiny-1"}]}},
        {"name": "b", "model": {"models": [{"provider": "small", "model": "mute-1"}]}},
        {"name": "c", "model": {"models": [{"model": "roomy-1"}]}},
        {"name": "d"},
        {"name": "write", "model": {"models": [{"model": "tiny-1"}]}},
    ]});
    unit.service.reroute_browsing(&mut graph, &needs);
    let rerouted = json!([{"model": MUSE_SPARK}]);
    assert_eq!(models_of(&graph, 0), rerouted);
    assert_eq!(models_of(&graph, 1), rerouted);
    assert_eq!(models_of(&graph, 2), json!([{"model": "roomy-1"}]));
    assert_eq!(graph["stages"][3].get("model"), None);
    assert_eq!(models_of(&graph, 4), json!([{"model": "tiny-1"}]));
}

#[test]
fn a_known_bad_model_with_nothing_better_is_left_alone() {
    let small = ModelInfo {
        context_window: Some(8_000),
        ..text("small", "tiny-1")
    };
    let unit = rig((vec![small], Vec::new(), Vec::new())).unit();
    unit.service.snapshot().unwrap();
    let needs = vec![StageNeed {
        stage: "a".to_string(),
        tools: true,
        ..StageNeed::default()
    }];
    let pinned = json!({"stages": [{"name": "a", "model": {"models": [{"model": "tiny-1"}]}}]});
    let mut graph = pinned.clone();
    unit.service.reroute_browsing(&mut graph, &needs);
    assert_eq!(graph, pinned);
}

/// A conversation id for an interview.
fn talk(id: &str) -> ConversationId {
    ConversationId(id.to_string())
}

#[test]
fn the_setup_interview_runs_on_wonder_when_able_and_keeps_it() {
    let on = UserSettings::default();
    // Nothing read yet: the catalog is read once, then kept.
    let unit = rig(muses(true)).unit();
    assert_eq!(unit.service.interview_model(&talk("a"), &on), MUSE_WONDER);
    assert!(unit.service.cached_snapshot().is_some());
    // Chosen once per interview: it is kept for the interview even if the
    // catalog changes.
    assert_eq!(unit.service.interview_model(&talk("a"), &on), MUSE_WONDER);
    assert_eq!(unit.service.interview_model(&talk("b"), &on), MUSE_WONDER);
    let chosen = UserSettings {
        model: "muse-spark-1.3-contributor".to_string(),
        ..on.clone()
    };
    assert_eq!(
        unit.service.interview_model(&talk("c"), &chosen),
        chosen.model
    );
    drop(unit);
    // Muse Wonder not set up, without tools, or with too small a window:
    // Muse Spark.
    let (mut models, providers, order) = muses(false);
    models.push(ModelInfo {
        configured: false,
        ..text(META, MUSE_WONDER)
    });
    models.push(ModelInfo {
        supports_tools: false,
        ..text(META, MUSE_WONDER)
    });
    models.push(ModelInfo {
        context_window: Some(8_000),
        ..text(META, MUSE_WONDER)
    });
    let unit = rig((models, providers, order)).unit();
    assert_eq!(unit.service.interview_model(&talk("a"), &on), MUSE_SPARK);
    drop(unit);
    // What the task runner offers can't be read: Muse Spark.
    let rig = Rig::new(Vec::new());
    rig.backend
        .inner
        .on_models(Err(polywright_backend::BackendError::Transport(
            "reset".to_owned(),
        )));
    let unit = rig.unit();
    assert_eq!(unit.service.interview_model(&talk("a"), &on), MUSE_SPARK);
}

#[test]
fn an_interview_turn_runs_on_the_chosen_model_and_asks_it_what_it_reads() {
    let unit = rig(muses(true)).unit();
    let creator = unit
        .service
        .agent(polywright_core::conversation::ConversationKind::Creator(
            polywright_core::conversation::CreatorMode::NewProject,
        ));
    let mut text_only = crate::context::request(
        &unit.service,
        creator,
        &[],
        polywright_backend::CancelToken::new(),
    );
    unit.service.interview(&talk("a"), &mut text_only);
    assert_eq!(text_only.model, MUSE_WONDER);
    assert!(text_only.input_types.is_empty());
    let mut with_media = crate::context::request(
        &unit.service,
        creator,
        &[],
        polywright_backend::CancelToken::new(),
    );
    with_media.input_types = vec!["image/*".to_string()];
    unit.service.interview(&talk("b"), &mut with_media);
    assert_eq!(with_media.model, MUSE_WONDER);
    assert_eq!(with_media.input_types, vec!["text/*".to_string()]);
    drop(unit);
    // No Muse Wonder to be had: the turn is left as it was built.
    let unit = rig(muses(false)).unit();
    let mut plain = crate::context::request(
        &unit.service,
        creator_of(&unit),
        &[],
        polywright_backend::CancelToken::new(),
    );
    unit.service.interview(&talk("a"), &mut plain);
    assert_eq!(plain.model, MUSE_SPARK);
}

/// The Project Creator `unit` runs.
fn creator_of(unit: &Unit) -> &polywright_backend::AgentDefinition {
    unit.service
        .agent(polywright_core::conversation::ConversationKind::Creator(
            polywright_core::conversation::CreatorMode::NewProject,
        ))
}

#[test]
fn an_ambiguous_dispatch_runs_its_plan_on_wonder_and_says_why() {
    let args = json!({
        "specialist": "coder",
        "title": "Find the crash",
        "task": "Something crashes on save; find out why and fix it",
        "ambiguous": true,
    });
    let mut rig = rig(muses(true));
    rig.reasoner
        .push(calls(vec![call("d", DISPATCH_SPECIALIST, args)]));
    rig.reasoner.push(reply("Started."));
    rig.catalog.specialists[0].graph = graph();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "it crashes when I save");
    h.task_started();
    let request = &h.rig.backend.wait_started(1)[0];
    assert_eq!(models_of(&request.graph, 1)[0]["model"], MUSE_WONDER);
    assert_eq!(models_of(&request.graph, 2)[0]["model"], MUSE_SPARK);
    assert!(request.graph["stages"][1].get("clarity").is_none());
    assert!(request.metadata["polywright.models"].contains("plan runs on Muse Wonder"));
    assert!(!h.all().iter().any(|event| {
        matches!(event, Event::Notice { text, .. } if text.contains("Muse Wonder"))
    }));
    assert!(h.rig.backend.calls().contains(&FakeBackendCall::Models));
    h.stop();
}

#[test]
fn a_saved_agent_is_marked_from_its_words_and_its_muse_names_mended_at_dispatch() {
    let mut saved = crate::media::tests::agent("checker", &[], &[], MUSE_SPARK);
    saved.graph = json!({"entry": "investigate", "edges": [{"from": "investigate", "to": "report"}], "stages": [
        {"name": "investigate", "description": "Find out what breaks",
         "tools": ["read_file"], "model": {"models": [{"model": "muse-spark"}]}},
        {"name": "report", "mode": "output", "require_output": true, "allow_complete": true, "tools": ["submit_output"],
         "model": {"models": [{"model": "muse-wonder"}]}},
    ]});
    let unit = rig(muses(true)).unit();
    let crate::designing::Ready::Run(run) = unit.service.ready(&saved).unwrap() else {
        unreachable!("text alone runs")
    };
    assert_eq!(run.graph["stages"][0]["clarity"], "open");
    assert_eq!(run.graph["stages"][1]["clarity"], "defined");
    assert_eq!(models_of(&run.graph, 0), json!([{"model": MUSE_SPARK}]));
    assert_eq!(models_of(&run.graph, 1), json!([{"model": MUSE_WONDER}]));
    // At launch the code alone decides: the written Wonder goes, and the
    // open stage leads with it.
    let mut graph = run.graph.clone();
    unit.service.launch_graph(&mut graph, false);
    assert_eq!(models_of(&graph, 0)[0]["model"], MUSE_WONDER);
    assert_eq!(models_of(&graph, 1), json!([{"model": MUSE_SPARK}]));
}

#[test]
fn an_old_settings_file_with_the_retired_switch_still_loads() {
    let settings: UserSettings = toml::from_str("deeper_model = true").unwrap();
    assert_eq!(settings, UserSettings::default());
}

#[test]
fn wonder_on_a_gateway_alone_leads_bare_and_meta_is_pinned_when_it_serves_it() {
    let (mut models, providers, order) = muses(false);
    models.push(text("openrouter", "meta/muse-wonder-1.0"));
    let unit = rig((models.clone(), providers.clone(), order.clone())).unit();
    let mut gateway = graph();
    let said = unit.service.launch_graph(&mut gateway, true);
    assert_eq!(said.len(), 2, "{said:?}");
    assert_eq!(
        models_of(&gateway, 1),
        json!([
            {"model": MUSE_WONDER},
            {"model": MUSE_SPARK},
        ])
    );
    assert_eq!(
        unit.service
            .interview_model(&talk("a"), &UserSettings::default()),
        MUSE_WONDER
    );
    drop(unit);
    models.push(text(META, MUSE_WONDER));
    let unit = rig((models, providers, order)).unit();
    let mut both = graph();
    unit.service.launch_graph(&mut both, true);
    assert_eq!(
        models_of(&both, 1),
        json!([
            {"model": MUSE_WONDER},
            {"model": MUSE_SPARK},
        ])
    );
}

#[test]
fn a_saved_agent_loses_the_meta_pins_an_earlier_version_wrote() {
    let mut graph = json!({"stages": [{"name": "a", "model": {"models": [
        {"provider": META, "model": MUSE_SPARK},
        {"model": MUSE_SPARK},
        {"provider": META, "model": "gpt-x"},
    ]}}]});
    assert!(muse_names(&mut graph));
    assert_eq!(
        models_of(&graph, 0),
        json!([{"model": MUSE_SPARK}, {"provider": META, "model": "gpt-x"}])
    );
}

#[test]
fn a_reroute_changes_the_run_and_never_the_saved_agent() {
    let (mut models, providers, order) = muses(false);
    models.push(ModelInfo {
        context_window: Some(8_000),
        ..text("small", "tiny-1")
    });
    let mut saved = crate::media::tests::agent("checker", &[], &[], MUSE_SPARK);
    saved.graph = json!({"stages": [
        {"name": "explore_code", "description": "Look through the code",
         "tools": ["read_file"], "model": {"models": [{"model": "tiny-1"}]}},
    ]});
    let unit = rig((models, providers, order)).unit();
    unit.rig.store.inner.save_specialist(&saved).unwrap();
    unit.service.snapshot().unwrap();
    let crate::designing::Ready::Run(run) = unit.service.ready(&saved).unwrap() else {
        unreachable!("text alone runs")
    };
    assert_eq!(models_of(&run.graph, 0)[0]["model"], MUSE_SPARK);
    let kept = unit.rig.store.inner.load_specialists().unwrap();
    assert_eq!(models_of(&kept[0].graph, 0), json!([{"model": "tiny-1"}]));
}
