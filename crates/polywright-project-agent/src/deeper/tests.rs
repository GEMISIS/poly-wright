use polywright_backend::fake::FakeBackendCall;
use polywright_backend::tools::DISPATCH_SPECIALIST;
use polywright_core::Event;
use polywright_core::capability::resolve::META;
use polywright_core::capability::{ModelInfo, ProviderAuth, ProviderInfo};
use polywright_core::settings::UserSettings;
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
        {"provider": META, "model": MUSE_WONDER},
        {"model": MUSE_WONDER},
        {"model": MUSE_SPARK},
    ])
}

#[test]
fn every_spelling_of_a_muse_model_gets_its_one_name() {
    let mut graph = json!({"stages": [
        {"name": "a", "model": {"models": [
            {"model": "muse-wonder"},
            {"provider": "meta", "model": "Muse-Spark"},
            {"model": "meta/muse-spark-1.3"},
            {"model": MUSE_SPARK},
            {"model": "claude-x"},
        ]}},
        {"name": "b"},
    ]});
    assert!(muse_names(&mut graph));
    assert_eq!(
        models_of(&graph, 0),
        json!([
            {"model": MUSE_WONDER},
            {"provider": "meta", "model": MUSE_SPARK},
            {"model": MUSE_SPARK},
            {"model": MUSE_SPARK},
            {"model": "claude-x"},
        ])
    );
    assert!(!muse_names(&mut graph), "already named");
}

#[test]
fn a_wonder_an_agent_wrote_is_taken_out_and_an_emptied_list_names_spark() {
    let mut graph = json!({"stages": [
        {"name": "a", "model": {"models": [{"model": "muse-wonder"}, {"model": MUSE_SPARK}]}},
        {"name": "b", "model": {"models": [{"provider": "meta", "model": MUSE_WONDER}]}},
        {"name": "c", "model": {"models": []}},
    ]});
    no_wonder(&mut graph);
    assert_eq!(models_of(&graph, 0), json!([{"model": MUSE_SPARK}]));
    assert_eq!(models_of(&graph, 1), json!([{"model": MUSE_SPARK}]));
    assert_eq!(models_of(&graph, 2), json!([]));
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
    assert!(said[0].starts_with("investigate runs on Meta's Muse Wonder"));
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

/// A rig whose task runner reports `snapshot`, with the deeper model `on`
/// or not.
fn rig(snapshot: Snapshot, on: bool) -> Rig {
    let (models, providers, order) = snapshot;
    let rig = Rig::new(Vec::new()).settings(UserSettings {
        deeper_model: on,
        ..UserSettings::default()
    });
    rig.backend.inner.on_models(Ok(models));
    rig.backend.inner.on_providers(Ok((providers, order)));
    rig
}

#[test]
fn a_launch_takes_the_markings_out_and_moves_open_stages_only_when_allowed() {
    // Off: everything stays on Muse Spark, Meta's own API first; Leviath
    // never sees a marking.
    let unit = rig(muses(true), false).unit();
    let mut off = graph();
    assert_eq!(
        unit.service.launch_graph(&mut off, true),
        Vec::<String>::new()
    );
    assert!(off["stages"][0].get("clarity").is_none());
    assert_eq!(
        models_of(&off, 0),
        json!([{"provider": META, "model": MUSE_SPARK}, {"model": MUSE_SPARK}])
    );
    drop(unit);
    // On, with Muse Wonder set up: the open stages lead with it.
    let unit = rig(muses(true), true).unit();
    let mut on = graph();
    let said = unit.service.launch_graph(&mut on, true);
    assert_eq!(said.len(), 2, "{said:?}");
    assert_eq!(
        models_of(&on, 1),
        json!([
            {"provider": META, "model": MUSE_WONDER},
            {"model": MUSE_WONDER},
            {"provider": META, "model": MUSE_SPARK},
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
    let unit = rig(muses(true), false).unit();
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
    let unit = rig((models, providers, order), false).unit();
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
    let rerouted = json!([{"provider": META, "model": MUSE_SPARK}, {"model": MUSE_SPARK}]);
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
    let unit = rig((vec![small], Vec::new(), Vec::new()), false).unit();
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

#[test]
fn the_setup_interview_runs_on_wonder_only_when_allowed_and_available() {
    let on = UserSettings {
        deeper_model: true,
        ..UserSettings::default()
    };
    let unit = rig(muses(true), true).unit();
    // Nothing read yet: the user's model.
    assert_eq!(unit.service.turn_model(&on, true), MUSE_SPARK);
    unit.service.snapshot().unwrap();
    assert_eq!(unit.service.turn_model(&on, true), MUSE_WONDER);
    // The Project Agent itself, the setting off, or a model the user chose
    // keep the user's model.
    assert_eq!(unit.service.turn_model(&on, false), MUSE_SPARK);
    let off = UserSettings::default();
    assert_eq!(unit.service.turn_model(&off, true), MUSE_SPARK);
    let chosen = UserSettings {
        model: "muse-spark-1.3-contributor".to_string(),
        ..on.clone()
    };
    assert_eq!(unit.service.turn_model(&chosen, true), chosen.model);
    drop(unit);
    // Muse Wonder known but not on Meta, or not set up: Muse Spark.
    let (mut models, providers, order) = muses(false);
    models.push(text("openrouter", MUSE_WONDER));
    models.push(ModelInfo {
        configured: false,
        ..text(META, MUSE_WONDER)
    });
    let unit = rig((models, providers, order), true).unit();
    unit.service.snapshot().unwrap();
    assert_eq!(unit.service.turn_model(&on, true), MUSE_SPARK);
}

#[test]
fn an_ambiguous_dispatch_runs_its_plan_on_wonder_and_says_why() {
    let args = json!({
        "specialist": "coder",
        "title": "Find the crash",
        "task": "Something crashes on save; find out why and fix it",
        "ambiguous": true,
    });
    let mut rig = rig(muses(true), true);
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
    h.until("the reason", &|events| {
        events.iter().any(|event| {
            matches!(event, Event::Notice { text, .. } if text.contains("plan runs on Meta's Muse Wonder"))
        })
    });
    assert!(h.rig.backend.calls().contains(&FakeBackendCall::Models));
    h.stop();
}

#[test]
fn a_saved_agent_is_marked_from_its_words_and_its_muse_names_mended_at_dispatch() {
    let mut saved = crate::media::tests::agent("checker", &[], &[], MUSE_SPARK);
    saved.graph = json!({"stages": [
        {"name": "investigate", "description": "Find out what breaks",
         "tools": ["read_file"], "model": {"models": [{"model": "muse-spark"}]}},
        {"name": "report", "mode": "output", "tools": ["submit_output"],
         "model": {"models": [{"model": "muse-wonder"}]}},
    ]});
    let unit = rig(muses(true), true).unit();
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
    assert_eq!(
        models_of(&graph, 1),
        json!([{"provider": META, "model": MUSE_SPARK}, {"model": MUSE_SPARK}])
    );
}

#[test]
fn the_deeper_model_setting_is_saved_and_reported() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(polywright_core::Command::SetDeeperModel(true));
    h.until("the setup to report it", &|events| {
        events
            .iter()
            .any(|event| matches!(event, Event::Setup(report) if report.deeper_model))
    });
    let saved = polywright_core::settings::SettingsStore::load(&h.rig.settings.inner).unwrap();
    assert!(saved.deeper_model);
    h.send(polywright_core::Command::SetDeeperModel(false));
    let settings = Arc::clone(&h.rig.settings);
    polywright_testkit::wait_until("the setting to be turned off", &mut || {
        polywright_core::settings::SettingsStore::load(&settings.inner)
            .is_ok_and(|saved| !saved.deeper_model)
    });
    h.stop();
}
