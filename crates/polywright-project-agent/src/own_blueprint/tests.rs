//! A project agent's own blueprint: its name, how it renders, the blocks
//! it hands work to, and Leviath's offline check of it. The whole flow is
//! in `crate::tests::own_blueprints`.

use polywright_agents::agent_maker::{EXAMPLE, EXAMPLE_PREFIX};
use polywright_backend::fake::FakeBackendCall;
use polywright_backend::{BackendError, BlueprintRef};
use polywright_core::hookup::Hookup;
use polywright_core::store::StateStore;
use serde_json::json;

use super::*;
use crate::tests::hooked_agents::{image_maker, meta};
use crate::tests::kinds::{kind, muse, with_story};
use crate::tests::support::{Rig, Unit};

const PREFIX: &str = "polywright-demo-3fa9c1-";
const AGENT: &str = "frame-checker";

/// The example blueprint, named under [`PREFIX`].
fn manifest() -> String {
    EXAMPLE.replace(EXAMPLE_PREFIX, PREFIX)
}

/// The frame checker's hookup, under `prefix`.
fn hookup(id: &str) -> Hookup {
    let mut hookup = Hookup::new(id, "Frame checker", &format!("{PREFIX}{id}"), kind("shot"));
    hookup
        .outputs
        .insert("image".to_owned(), "shot.frame".parse().unwrap());
    hookup
}

/// The service on the story's kinds, with a text and a picture model
/// connected, on a backend that keeps blueprints, the frame checker saved
/// with `manifest` as its blueprint.
fn unit(manifest: &str) -> Unit {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    rig.backend.inner.on_models(Ok(vec![muse(), image_maker()]));
    rig.backend.inner.on_providers(Ok(meta()));
    rig.backend.inner.keep_blueprints();
    let store = &rig.store.inner;
    store.save_hookup(&hookup(AGENT)).unwrap();
    store.save_agent_manifest(AGENT, manifest).unwrap();
    rig.unit()
}

/// A start of a task whose graph is still the one read at dispatch.
fn request() -> TaskRequest {
    TaskRequest {
        task: TaskId("task_own".to_owned()),
        specialist: AGENT.to_owned(),
        title: "Draw".to_owned(),
        instructions: "Draw the frame".to_owned(),
        constraints: Vec::new(),
        acceptance: Vec::new(),
        workdir: std::path::PathBuf::from("."),
        graph: json!({"entry": "read"}),
        context: Vec::new(),
        attachments: Vec::new(),
        metadata: Default::default(),
        unattended: true,
        run_without_asking: false,
        allow: Vec::new(),
        blueprint: None,
        inputs: Vec::new(),
    }
}

/// The example rendered as the frame checker installs it.
fn rendered() -> ShippedBlueprint {
    render(&manifest(), (AGENT, "Frame checker")).unwrap()
}

#[test]
fn a_prefix_is_the_project_s_name_and_a_digest() {
    assert_eq!(
        new_prefix("Movie demo!", "seed"),
        format!(
            "polywright-movie-demo-{}-",
            blueprints::digest("seed")
                .chars()
                .take(6)
                .collect::<String>()
        )
    );
    assert!(new_prefix("--A__B--", "s").starts_with("polywright-a-b-"));
    assert!(new_prefix("日本", "s").starts_with("polywright-project-"));
    let long = new_prefix(&"a".repeat(40), "s");
    assert!(
        long.starts_with(&format!("polywright-{}-", "a".repeat(24))),
        "{long}"
    );
    // Cut where a dash would end it, it ends on a letter.
    let cut = new_prefix(&format!("{}-b", "a".repeat(23)), "s");
    assert!(
        cut.starts_with(&format!("polywright-{}-", "a".repeat(23))),
        "{cut}"
    );
    // Two projects of one name have two prefixes.
    assert_ne!(new_prefix("demo", "/a"), new_prefix("demo", "/b"));
    // Every one is a name Leviath takes, as the maker's schema says.
    let pattern = polywright_agents::agent_maker::OWN_NAME;
    assert!(pattern.starts_with("^polywright-"));
    let name = format!("{}{AGENT}", new_prefix("demo", "s"));
    assert!(
        name.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    );
}

#[test]
fn the_workers_a_graph_names_are_listed_once_each() {
    let graph = json!({"stages": [
        {"mode": {"fan_out": {"workers_available": [
            {"blueprint": "polywright-make-image"},
            {"stage": "inside"},
            {"blueprint": "polywright-check@1a2b"},
        ]}}},
        {"mode": "output"},
        {"mode": {"fan_out": {"workers_available": [{"blueprint": "polywright-make-image"}]}}},
    ]});
    assert_eq!(
        worker_names(&graph),
        ["polywright-make-image", "polywright-check"]
    );
    assert_eq!(worker_names(&json!({})), Vec::<String>::new());
}

#[test]
fn a_blueprint_renders_its_roles_under_polywright_s_header() {
    let shipped = rendered();
    assert_eq!(shipped.name, format!("{PREFIX}{AGENT}"));
    assert_eq!(
        (shipped.specialist.as_str(), shipped.agent.as_str()),
        (AGENT, "Frame checker")
    );
    assert!(blueprints::is_project_manifest(&shipped.manifest));
    assert_eq!(shipped.digest, blueprints::digest(&shipped.manifest));
    assert_eq!(shipped.stages.len(), 4);
    let stage = &shipped.graph["stages"][0];
    assert_eq!(stage.get("model_role"), None);
    assert!(!stage["model"]["models"].as_array().unwrap().is_empty());
    // The same file renders the same; a version it doesn't say is 1.
    assert_eq!(rendered(), shipped);
    let unversioned = manifest().replace("version = \"1\"\n", "");
    assert_eq!(
        render(&unversioned, (AGENT, "Frame checker"))
            .unwrap()
            .digest,
        shipped.digest
    );
    // What can't be rendered says why.
    let why = render("not [toml", (AGENT, "x")).unwrap_err();
    assert!(
        why.starts_with("the blueprint doesn't read as TOML: "),
        "{why}"
    );
    let why = render("[blueprint]\nname = \"x\"\n", (AGENT, "x")).unwrap_err();
    assert_eq!(why, "the blueprint has no `[graph]` table");
    let why = render("graph = 1\n", (AGENT, "x")).unwrap_err();
    assert_eq!(why, "the blueprint has no `[graph]` table");
    let both = "[graph]\nstages = [{ name = \"a\", model_role = \"fast\", model = { models = \
                [\"x\"] } }]\n";
    let why = render(both, (AGENT, "x")).unwrap_err();
    assert!(why.starts_with("its stages' roles: "), "{why}");
}

#[test]
fn a_block_is_checked_offline_as_it_is_written() {
    let block = polywright_agents::blocks::block("check").unwrap();
    let offline = offline_block(block);
    assert_eq!(offline.name, "polywright-check");
    let stages = offline.graph["stages"].as_array().unwrap();
    for stage in stages {
        for key in TEMPLATE_KEYS {
            assert_eq!(stage.get(key), None, "{key}");
        }
    }
    // A start gives its task and every required input a stand-in.
    let request = stand_in(&rendered(), Path::new("/project"));
    let given: Vec<(&str, &InputValue)> = request
        .inputs
        .iter()
        .map(|input| (input.name.as_str(), &input.value))
        .collect();
    assert_eq!(given, [("task", &InputValue::text("the task input"))]);
    let mut graph = rendered();
    graph.graph["inputs"] = json!([
        {"name": "shots", "type": {"kind": "list", "item": "text"}, "required": true},
        {"name": "made_path", "type": {"kind": "path", "names": "file"}, "required": true},
    ]);
    let request = stand_in(&graph, Path::new("/project"));
    assert_eq!(
        request.inputs,
        [
            TaskInput::new("shots", InputValue::List(Vec::new())),
            TaskInput::new("made_path", InputValue::Path("made_path".to_owned())),
        ]
    );
}

#[test]
fn the_example_passes_leviath_s_own_check_with_its_blocks_installed() {
    let unit = unit(&manifest());
    assert_eq!(
        unit.service.leviath_problems(&rendered()),
        Vec::<String>::new()
    );
    // A worker Leviath has no blueprint for is refused, in its words.
    let mut nowhere = rendered();
    nowhere.graph["stages"][1]["mode"]["fan_out"]["workers_available"][0]["blueprint"] =
        json!("polywright-nowhere");
    let problems = unit.service.leviath_problems(&nowhere);
    assert_eq!(problems.len(), 1);
    assert!(
        problems[0].starts_with("Leviath refuses it: ")
            && problems[0].contains("polywright-nowhere"),
        "{problems:?}"
    );
}

#[test]
fn another_of_the_project_s_agents_is_a_worker_leviath_reads() {
    let unit = unit(&manifest());
    // A second agent hands its work to the frame checker.
    let mut caller = rendered();
    caller.name = format!("{PREFIX}framer");
    caller.graph["stages"][0]["mode"]["fan_out"]["workers_available"][0]["blueprint"] =
        json!(format!("{PREFIX}{AGENT}"));
    assert_eq!(unit.service.leviath_problems(&caller), Vec::<String>::new());
    // One whose blueprint Leviath can't read is said.
    let broken = manifest().replace("entry = \"draw\"", "entry = \"draw\"\nbudget = \"lots\"");
    let store = &unit.rig.store.inner;
    store.save_agent_manifest(AGENT, &broken).unwrap();
    let problems = unit.service.leviath_problems(&caller);
    assert_eq!(problems.len(), 1);
    assert!(
        problems[0].starts_with(
            "the agent \"frame-checker\" it hands work to can't be read as a blueprint: "
        ),
        "{problems:?}"
    );
    // One whose file no longer renders is said too.
    store.save_agent_manifest(AGENT, "not [toml").unwrap();
    let problems = unit.service.leviath_problems(&caller);
    assert!(problems[0].contains("doesn't read as TOML"), "{problems:?}");
}

#[test]
fn a_project_keeps_one_prefix_once_an_agent_is_saved_with_it() {
    let unit = unit(&manifest());
    let service = &unit.service;
    // None kept: a new one, until one is.
    assert!(service.agent_prefix().starts_with("polywright-demo-"));
    service.keep_own(&hookup(AGENT), &manifest()).unwrap();
    assert_eq!(service.agent_prefix(), PREFIX);
    // A second agent under another prefix keeps the project's.
    let mut other = hookup("poster-maker");
    other.blueprint = "polywright-x-000000-poster-maker".to_owned();
    service.keep_own(&other, "[graph]").unwrap();
    assert_eq!(service.agent_prefix(), PREFIX);
    let store = &unit.rig.store;
    assert_eq!(
        store
            .inner
            .load_agent_manifest("poster-maker")
            .unwrap()
            .as_deref(),
        Some("[graph]")
    );
    // What can't be read or written is an error.
    for op in ["load_manifest", "save_agent_manifest"] {
        store.fail.set(op);
        assert!(service.keep_own(&other, "[graph]").is_err(), "{op}");
        store.fail.clear(op);
    }
}

#[test]
fn a_prefix_that_can_t_be_kept_fails_the_save() {
    let unit = unit(&manifest());
    let store = &unit.rig.store;
    store.fail.set("save_manifest");
    assert!(unit.service.keep_own(&hookup(AGENT), &manifest()).is_err());
}

#[test]
fn an_agent_s_own_blueprint_is_read_beside_its_hookup() {
    let unit = unit(&manifest());
    let service = &unit.service;
    assert_eq!(service.own_manifest(&hookup(AGENT)), Some(manifest()));
    // A hookup of a block has none, whatever its folder holds.
    let mut block = hookup(AGENT);
    block.blueprint = "polywright-make-image".to_owned();
    assert_eq!(service.own_manifest(&block), None);
    assert!(service.own_shipped(&block).is_none());
    // A file that names another blueprint than the hookup runs is said.
    let mut renamed = hookup(AGENT);
    renamed.blueprint = format!("{PREFIX}other");
    assert_eq!(
        service.own_shipped(&renamed).unwrap().unwrap_err(),
        format!(
            "its blueprint is named `{PREFIX}{AGENT}`, and its hookup runs `{PREFIX}other`: set \
             it up again"
        )
    );
    // A file that can't be read is said, and read as none.
    unit.rig.store.fail.set("load_agent_manifest");
    assert_eq!(service.own_manifest(&hookup(AGENT)), None);
    let warned = unit.events().into_iter().any(|event| {
        matches!(event, polywright_core::Event::Notice { text, .. }
            if text.starts_with("Could not read the blueprint of the agent \"frame-checker\""))
    });
    assert!(warned);
}

#[test]
fn an_agent_whose_blueprint_or_workers_can_t_run_says_why() {
    let unit = unit(&manifest());
    let service = &unit.service;
    let start = service.own_start(&hookup(AGENT)).unwrap().unwrap();
    assert_eq!(start.shape.name, format!("{PREFIX}{AGENT}"));
    assert_eq!(start.digest, None);
    let refused = |text: &str| {
        unit.rig
            .store
            .inner
            .save_agent_manifest(AGENT, text)
            .unwrap();
        service.own_start(&hookup(AGENT)).unwrap().unwrap_err()
    };
    assert!(
        refused("not [toml").starts_with("The agent \"frame-checker\" can't run: the blueprint")
    );
    let elsewhere = manifest().replace("blueprint = \"polywright-check\"", "blueprint = \"tidy\"");
    assert_eq!(
        refused(&elsewhere),
        "The agent \"frame-checker\" can't run: it hands work to `tidy`, which is none of \
         PolyWright's blocks and none of this project's agents"
    );
    // A block no connected model can make for.
    let music = manifest().replace("polywright-check", "polywright-make-music");
    assert!(
        refused(&music).starts_with("The agent \"frame-checker\" can't run: No connected model"),
        "{}",
        refused(&music)
    );
    // Another agent of the project it hands work to, that can't render.
    let store = &unit.rig.store.inner;
    store.save_hookup(&hookup("helper")).unwrap();
    store.save_agent_manifest("helper", "not [toml").unwrap();
    let calling = manifest().replace(
        "blueprint = \"polywright-check\"",
        &format!("blueprint = \"{PREFIX}helper\""),
    );
    assert!(
        refused(&calling).starts_with(
            "The agent \"frame-checker\" can't run: the agent \"helper\" it hands work to: the \
             blueprint doesn't read as TOML"
        ),
        "{}",
        refused(&calling)
    );
}

#[test]
fn the_blocks_and_agents_it_hands_work_to_are_installed_or_brought_up_to_date() {
    let unit = unit(&manifest());
    let service = &unit.service;
    let fake = &unit.rig.backend.inner;
    // A second agent of the project, itself handing work to the checker.
    let store = &unit.rig.store.inner;
    let helper = manifest().replace(
        &format!("name = \"{PREFIX}{AGENT}\""),
        &format!("name = \"{PREFIX}helper\""),
    );
    store.save_hookup(&hookup("helper")).unwrap();
    store.save_agent_manifest("helper", &helper).unwrap();
    let mut caller = rendered().graph;
    caller["stages"][1]["mode"]["fan_out"]["workers_available"][0]["blueprint"] =
        json!(format!("{PREFIX}helper"));
    service.settle_workers(&caller);
    let names: Vec<String> = fake
        .installed_blueprints()
        .into_iter()
        .map(|b| b.name)
        .collect();
    assert_eq!(
        names,
        [
            "polywright-check".to_owned(),
            format!("{PREFIX}helper"),
            "polywright-make-image".to_owned(),
        ]
    );
    // A copy PolyWright wrote that is out of date is replaced; one
    // changed outside it is left as it is.
    let changed = helper.replace("max_attempts = 2", "max_attempts = 3");
    store.save_agent_manifest("helper", &changed).unwrap();
    let mine = fake.seed_blueprint("polywright-check", "# mine\n");
    service.settle_workers(&caller);
    let calls = unit.rig.backend.calls();
    let updated: Vec<&str> = calls
        .iter()
        .filter_map(|call| match call {
            FakeBackendCall::UpdateBlueprint { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(updated, [format!("{PREFIX}helper")]);
    let check = fake
        .installed_blueprints()
        .into_iter()
        .find(|b| b.name == "polywright-check");
    assert_eq!(check.unwrap().digest, mine.digest);
    // A graph that hands work to nothing installs nothing, and a Leviath
    // that can't say what it has is said.
    service.settle_workers(&json!({}));
    fake.on_blueprints(Err(BackendError::Transport("offline".to_owned())));
    service.settle_workers(&caller);
    let warned = unit.events().into_iter().any(|event| {
        matches!(event, polywright_core::Event::Notice { text, .. }
            if text.starts_with("PolyWright couldn't read the blocks installed in Leviath"))
    });
    assert!(warned);
}

#[test]
fn a_run_names_its_blueprint_only_on_a_leviath_that_keeps_them() {
    let unit = unit(&manifest());
    let service = &unit.service;
    let task = TaskId("task_own".to_owned());
    let request = request();
    // One that no longer renders runs as it was read, and says so.
    let kept = service.name_own(&task, request.clone(), Err("gone".to_owned()));
    assert_eq!(kept, request);
    let warned = unit.events().into_iter().any(|event| {
        matches!(event, polywright_core::Event::Notice { text, .. }
            if text.starts_with("An agent's blueprint can no longer be read (gone)"))
    });
    assert!(warned);
    // Here, its graph is the rendered one, and its workers are installed.
    let named = service.name_own(&task, request.clone(), Ok(rendered()));
    assert_eq!(named.graph, rendered().graph);
    assert_eq!(named.blueprint, None::<BlueprintRef>);
    assert_eq!(unit.rig.backend.inner.installed_blueprints().len(), 2);
}

#[test]
fn on_a_leviath_that_keeps_no_blueprints_a_run_is_sent_as_it_was_read() {
    let rig = Rig::new(Vec::new());
    let unit = rig.unit();
    let task = TaskId("task_own".to_owned());
    let request = request();
    let sent = unit
        .service
        .name_own(&task, request.clone(), Ok(rendered()));
    assert_eq!(sent, request);
    assert_eq!(unit.rig.backend.inner.installed_blueprints(), Vec::new());
}

#[test]
fn a_machine_that_can_t_be_read_or_a_worker_that_is_none_installs_nothing() {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    rig.backend.inner.keep_blueprints();
    let unavailable = BackendError::Transport("offline".to_owned());
    rig.backend.inner.on_models(Err(unavailable));
    rig.store.inner.save_hookup(&hookup(AGENT)).unwrap();
    rig.store
        .inner
        .save_agent_manifest(AGENT, &manifest())
        .unwrap();
    let unit = rig.unit();
    // Its blocks can't be rendered when what is connected can't be read.
    let why = unit.service.own_start(&hookup(AGENT)).unwrap().unwrap_err();
    assert!(
        why.starts_with("The agent \"frame-checker\" can't run: "),
        "{why}"
    );
    // A worker that is no block and no agent is left to Leviath to refuse.
    let graph = json!({"stages": [{"mode": {"fan_out": {"workers_available": [
        {"blueprint": "tidy"},
    ]}}}]});
    unit.service.settle_workers(&graph);
    assert_eq!(unit.rig.backend.inner.installed_blueprints(), Vec::new());
}
