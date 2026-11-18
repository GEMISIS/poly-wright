//! The agents a live run's creator designed (run 15's hop game, kept as
//! `polywright_testkit::projects::hop_run15`), each saved into a project
//! and dispatched the way the Project Agent dispatches one, through the
//! real launch: the fake backend resolves it as Leviath would, so a design
//! the launch sends something it does not take, or that Leviath's reader
//! does not take, fails to start here.

use polywright_backend::tools::DISPATCH_SPECIALIST;
use polywright_context::testing::Seed;
use polywright_core::capability::{ModelInfo, ProviderAuth, ProviderInfo};
use polywright_core::decision::AutonomyLevel;
use polywright_core::settings::UserSettings;
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::store::StateStore;
use polywright_testkit::projects::hop_run15;
use serde_json::json;

use super::support::*;

/// The five designs, as the run saved them: each agent's id and its
/// file, the composer first.
pub(crate) fn designs() -> Vec<(String, String)> {
    let dir = hop_run15().join(".polywright/agents");
    let mut designs: Vec<(String, String)> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .map(|path| {
            let id = path.file_stem().unwrap().to_string_lossy().into_owned();
            (id, std::fs::read_to_string(&path).unwrap())
        })
        .collect();
    designs.sort();
    assert_eq!(
        designs
            .iter()
            .map(|(id, _)| id.as_str())
            .collect::<Vec<_>>(),
        [
            "composer",
            "godot-developer",
            "level-designer",
            "sound-designer",
            "sprite-artist",
        ]
    );
    designs
}

/// A model `provider` serves that reads `inputs` and makes `outputs`.
fn model(provider: &str, id: &str, inputs: &[&str], outputs: &[&str], tools: bool) -> ModelInfo {
    ModelInfo {
        provider: provider.to_string(),
        model: id.to_string(),
        display_name: None,
        input_types: inputs.iter().map(|s| s.to_string()).collect(),
        output_types: outputs.iter().map(|s| s.to_string()).collect(),
        supports_tools: tools,
        context_window: None,
        configured: true,
        pricing: None,
    }
}

/// The models the designs name, as the run's machine had them: Meta's
/// Muse models and Google's music models.
fn models() -> Vec<ModelInfo> {
    let text = ["text/*"];
    vec![
        model(
            "meta",
            "muse-spark-1.3",
            &["text/*", "image/*"],
            &text,
            true,
        ),
        model(
            "meta",
            "muse-wonder-1.0",
            &["text/*", "image/*", "audio/*"],
            &text,
            true,
        ),
        model(
            "meta",
            "muse-image-1.0",
            &["text/*", "image/*"],
            &["image/*"],
            false,
        ),
        model("google", "lyria-3-clip-preview", &text, &["audio/*"], false),
        model("google", "lyria-3-pro-preview", &text, &["audio/*"], false),
        model("google", "lyria-3.5", &text, &["audio/*"], false),
    ]
}

/// Both providers, connected, Meta first.
fn providers() -> (Vec<ProviderInfo>, Vec<String>) {
    let provider = |id: &str| ProviderInfo {
        id: id.to_string(),
        name: id.to_uppercase(),
        auth: ProviderAuth::ApiKey,
        configured: true,
    };
    (
        vec![provider("meta"), provider("google")],
        vec!["meta".to_string(), "google".to_string()],
    )
}

/// Nothing of the run's machine came along with the designs.
#[test]
fn the_designs_carry_nothing_of_the_machine_they_were_made_on() {
    for (id, text) in designs() {
        for secret in ["/Users/", "api_key", "API_KEY", "token=", "sk-"] {
            assert!(!text.contains(secret), "{id} holds {secret}");
        }
    }
}

/// Each design reads as a saved agent, and dispatched by the Project Agent
/// with a brief (a task, constraints and acceptance), its launch starts on
/// the backend: Leviath's resolver takes what PolyWright sends it.
#[test]
fn every_agent_a_live_run_designed_starts_as_the_project_agent_dispatches_it() {
    for (id, text) in designs() {
        let design: ProjectSpecialist = toml::from_str(&text).expect(&id);
        assert_eq!(design.id, id);
        let args = json!({
            "specialist": id,
            "title": format!("Try the {id}"),
            "task": "Do one piece of its work on the first level.",
            "constraints": ["Keep it small."],
            "acceptance": ["It reports what it did."]
        });
        let rig = Rig::new(vec![
            calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
            reply("Started."),
        ])
        .settings(UserSettings {
            autonomy: AutonomyLevel::Autonomous,
            ..UserSettings::default()
        });
        rig.store.inner.save_specialist(&design).unwrap();
        rig.backend.inner.on_models(Ok(models()));
        rig.backend.inner.on_providers(Ok(providers()));
        let mut h = rig.start();
        let conversation = h.open();
        h.say(&conversation, &format!("Run the {id}"));
        let started = h.rig.backend.wait_started(1);
        assert_eq!(started[0].specialist, id);
        assert!(
            started[0].graph.get("entry").is_some(),
            "{id} launches its own design"
        );
        h.stop();
    }
}

/// The composer, submitted to the design check as the creator designed it:
/// its verify stage follows a stage that makes audio and lists none of the
/// store's tools, so it has check_made at launch with every other one, and
/// the check that refuses a check stage without it passes the design. The
/// repairs leave its tools as they are: listing check_made would narrow
/// it to that one.
#[test]
fn the_composer_s_design_has_check_made_at_launch_and_passes_the_design_check() {
    let (_, text) = &designs()[0];
    let design: ProjectSpecialist = toml::from_str(text).unwrap();
    let rig = Rig::new(Vec::new());
    for kind in crate::tests::wrong_files::hop_kinds() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    rig.backend.inner.on_models(Ok(models()));
    rig.backend.inner.on_providers(Ok(providers()));
    let unit = rig.unit();
    let submission = json!({
        "id": design.id,
        "name": design.name,
        "description": design.description,
        "read_only": false,
        "produces": design.produces,
        "needs": design.needs,
        "stages": design.stages,
        "graph": design.graph,
    });
    let args = serde_json::from_value(crate::tests::routing::creating(false, Vec::new())).unwrap();
    let drafted = unit
        .service
        .drafted(
            &args,
            None,
            &submission.to_string(),
            crate::designing::By::Creator("Compose the levels' tracks"),
        )
        .unwrap_or_else(|_| panic!("the design is read"));
    assert_eq!(drafted.issues, Vec::<String>::new());
    let verify = tools_of(&drafted.specialist.graph, "verify");
    assert_eq!(verify, tools_of(&design.graph, "verify"));
    assert!(!verify.iter().any(|tool| tool.starts_with("items__")));
    // A verify stage that narrowed itself to one store tool is given
    // check_made beside it, and passes.
    let mut narrowed = submission.clone();
    let graph: &mut serde_json::Value = &mut narrowed["graph"];
    let stage = graph["stages"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|stage| stage["name"] == "verify")
        .unwrap();
    stage["tools"]
        .as_array_mut()
        .unwrap()
        .push(json!("items__read_item"));
    let drafted = unit
        .service
        .drafted(
            &args,
            None,
            &narrowed.to_string(),
            crate::designing::By::Creator("Compose the levels' tracks"),
        )
        .unwrap_or_else(|_| panic!("the design is read"));
    assert_eq!(drafted.issues, Vec::<String>::new());
    assert_eq!(
        store_tools(&drafted.specialist.graph, "verify"),
        ["items__read_item", "items__check_made"]
    );
}

/// The store's tools the stage `name` of `graph` has.
fn store_tools(graph: &serde_json::Value, name: &str) -> Vec<String> {
    let tools = tools_of(graph, name).into_iter();
    tools.filter(|tool| tool.starts_with("items__")).collect()
}

/// Every store tool a run that proposes changes is granted.
fn every_store_tool() -> Vec<String> {
    use crate::context_mcp::{Access, tool_name, tool_names};
    tool_names(Access::Propose)
        .into_iter()
        .map(tool_name)
        .collect()
}

/// The tools of the stage `name` of `graph`.
fn tools_of(graph: &serde_json::Value, name: &str) -> Vec<String> {
    graph["stages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|stage| stage["name"] == name)
        .and_then(|stage| stage["tools"].as_array())
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_str)
        .map(str::to_owned)
        .collect()
}

/// The composer, saved before check stages had a measure, has one as it
/// launches, with every other store tool; and its verify stage, asking
/// check_made about
/// the 61 s track its compose stage made against the level's 60 s music,
/// gets back exactly what landing will refuse it for.
#[test]
fn the_composer_s_verify_stage_measures_the_track_its_run_made() {
    use crate::tests::wrong_files::{hop_items, hop_kinds, wav, wrong_files};
    let (id, text) = &designs()[0];
    let design: ProjectSpecialist = toml::from_str(text).unwrap();
    assert!(
        !tools_of(&design.graph, "verify").contains(&"items__check_made".to_owned()),
        "the saved design predates the tool"
    );
    let args = json!({
        "specialist": id,
        "title": "Compose level one's track",
        "task": "Compose the track for level one.",
        "items": ["level/one"]
    });
    let rig = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
        reply("Started."),
    ])
    .settings(UserSettings {
        autonomy: AutonomyLevel::Autonomous,
        ..UserSettings::default()
    });
    // The context tools read the project on disk, as the real server does.
    let on_disk = polywright_context::backend::FsItems::new(&rig.project.root);
    std::fs::create_dir_all(on_disk.dir()).unwrap();
    for kind in hop_kinds() {
        rig.store.inner.save_kind(&kind).unwrap();
        on_disk.save_kind(&kind).unwrap();
    }
    for item in hop_items() {
        rig.store.inner.save_item(&item).unwrap();
        on_disk.save_item(&item).unwrap();
    }
    rig.store.inner.save_specialist(&design).unwrap();
    rig.backend.inner.on_models(Ok(models()));
    rig.backend.inner.on_providers(Ok(providers()));
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Compose level one's track");
    let started = h.rig.backend.wait_started(1);
    let verify = store_tools(&started[0].graph, "verify");
    assert_eq!(verify, every_store_tool());
    assert!(
        verify.contains(&"items__check_made".to_owned()),
        "{verify:?}"
    );
    // The run's verify stage asks for the track; the service, reading the
    // task's desk while it runs, fetches it from the run as landing would,
    // and the tool holds it to the music's contract.
    let task = started[0].task.clone();
    h.rig.backend.inner.on_run_file(Ok(wav(70.0)));
    h.rig.backend.emit(
        &task,
        polywright_backend::TaskEvent::Accepted {
            task: task.clone(),
            run_id: "run_15".to_owned(),
        },
    );
    let site = crate::context_mcp::ContextSite {
        project: h.rig.project.root.clone(),
        run: task.0.clone(),
    };
    let asker = std::thread::spawn(move || {
        let args = json!({"made": "level-one.wav", "item": "level/one", "slot": "music"});
        crate::context_mcp::call(&site, "check_made", &args)
    });
    let checked = asker.join().unwrap();
    let text = checked["content"][0]["text"].as_str().unwrap();
    let checked: serde_json::Value = serde_json::from_str(text).unwrap();
    assert_eq!(checked["holds"], false, "{checked}");
    let errors: Vec<panel_spec::contract::ContractError> =
        serde_json::from_value(checked["errors"].clone()).unwrap();
    assert_eq!(errors, [wrong_files()[1].error.clone()]);
    h.stop();
}

/// The level designer, submitted to the design check with its validate
/// stage listing check_part beside the contract it reads, passes as it is;
/// submitted listing none of the store's tools, it passes with its tools
/// left as they are: each stage has every store tool at launch.
#[test]
fn the_level_designer_s_check_stage_that_holds_its_map_passes_the_design_check() {
    let (_, text) = &designs()[2];
    let design: ProjectSpecialist = toml::from_str(text).unwrap();
    let rig = Rig::new(Vec::new());
    for kind in crate::tests::wrong_files::hop_kinds() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    rig.backend.inner.on_models(Ok(models()));
    rig.backend.inner.on_providers(Ok(providers()));
    let unit = rig.unit();
    let tool = "items__check_part".to_owned();
    let submitted = |graph: &serde_json::Value| {
        json!({
            "id": design.id,
            "name": design.name,
            "description": design.description,
            "read_only": false,
            "produces": design.produces,
            "needs": design.needs,
            "stages": design.stages,
            "graph": graph,
        })
    };
    let args = serde_json::from_value(crate::tests::routing::creating(false, Vec::new())).unwrap();
    let draft = |graph: &serde_json::Value| {
        unit.service
            .drafted(
                &args,
                None,
                &submitted(graph).to_string(),
                crate::designing::By::Creator("Lay out the levels"),
            )
            .unwrap_or_else(|_| panic!("the design is read"))
    };
    let mut using = design.graph.clone();
    let validate = using["stages"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|stage| stage["name"] == "validate")
        .unwrap();
    let listed = validate["tools"].as_array_mut().unwrap();
    listed.extend([json!("items__describe_part"), json!(tool)]);
    let drafted = draft(&using);
    assert_eq!(drafted.issues, Vec::<String>::new());
    assert_eq!(
        store_tools(&drafted.specialist.graph, "validate"),
        ["items__describe_part", "items__check_part"]
    );
    // Narrowed to describe_part alone, the repairs give it check_part too.
    let mut narrowed = using.clone();
    for stage in narrowed["stages"].as_array_mut().unwrap() {
        if stage["name"] == "validate" {
            stage["tools"].as_array_mut().unwrap().pop();
        }
    }
    let drafted = draft(&narrowed);
    assert_eq!(drafted.issues, Vec::<String>::new());
    assert_eq!(
        store_tools(&drafted.specialist.graph, "validate"),
        ["items__describe_part", "items__check_part"]
    );
    let drafted = draft(&design.graph);
    assert_eq!(drafted.issues, Vec::<String>::new());
    for stage in ["inspect", "design", "validate"] {
        let tools = tools_of(&drafted.specialist.graph, stage);
        assert_eq!(tools, tools_of(&design.graph, stage), "{stage}");
    }
}

/// The level designer, saved before data stages could hold their file to
/// its part's contract, launches with check_part on each stage that writes
/// or checks the map, and keeps every other store tool: a stage that lists
/// none has them all, one that lists two has those two and check_part.
#[test]
fn the_saved_level_designer_launches_with_check_part_and_keeps_its_other_tools() {
    use crate::tests::wrong_files::{hop_items, hop_kinds};
    let (id, text) = &designs()[2];
    let mut design: ProjectSpecialist = toml::from_str(text).unwrap();
    let tool = "items__check_part".to_owned();
    assert!(!tools_of(&design.graph, "validate").contains(&tool));
    let inspect = design.graph["stages"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|stage| stage["name"] == "inspect")
        .unwrap();
    inspect["tools"] = json!(["read_file", "items__read_item", "items__describe_part"]);
    let args = json!({
        "specialist": id,
        "title": "Lay out level one",
        "task": "Lay out level one's map.",
        "items": ["level/one"]
    });
    let rig = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
        reply("Started."),
    ])
    .settings(UserSettings {
        autonomy: AutonomyLevel::Autonomous,
        ..UserSettings::default()
    });
    for kind in hop_kinds() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    for item in hop_items() {
        rig.store.inner.save_item(&item).unwrap();
    }
    rig.store.inner.save_specialist(&design).unwrap();
    rig.backend.inner.on_models(Ok(models()));
    rig.backend.inner.on_providers(Ok(providers()));
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Lay out level one");
    let started = h.rig.backend.wait_started(1);
    let graph = &started[0].graph;
    for stage in ["design", "validate"] {
        assert_eq!(store_tools(graph, stage), every_store_tool(), "{stage}");
    }
    assert!(every_store_tool().contains(&tool));
    assert_eq!(
        store_tools(graph, "inspect"),
        [
            "items__read_item",
            "items__describe_part",
            "items__check_part"
        ]
    );
    assert!(store_tools(graph, "report").is_empty());
    h.stop();
}
