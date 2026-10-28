//! The smoke test where PolyWright runs it: on a builder's panel as it
//! comes in, in the builders' own check, and on the project as the
//! service knows it.

use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::Utc;
use polywright_backend::tools::ProposedAgent;
use polywright_core::ActivityId;
use polywright_core::TaskId;
use polywright_core::panel::PanelStorage;
use polywright_core::pipe_status::AgentState;
use polywright_core::task::{TaskDisposition, TaskRecord, TaskStatus};
use serde_json::{Value, json};

use super::runner;
use crate::fence::Scope;
use crate::panel_check::{CLEAN, CheckSite, NOT_CLEAN, check};
use crate::panel_smoke::{read_agents, write_agents};
use crate::panels::PANEL_DESIGNER;
use crate::pipeline::{Building, PanelTask, Phase};
use crate::tasks::LiveTask;
use crate::tests::designer::{answer, put};
use crate::tests::support::{Rig, Unit, validator};

/// A panel whose badge says the same thing forever.
fn stuck() -> Value {
    json!({
        "pipeui": 1,
        "ui": {"kind": "row", "children": [
            {"kind": "text", "text": "Cards"},
            {"kind": "badge", "text": "Being set up", "level": "pending"}
        ]}
    })
}

/// A panel with nothing to do but read.
fn plain() -> Value {
    json!({"pipeui": 1, "ui": {"kind": "text", "id": "t", "text": "Cards"}})
}

/// Make the panel designer task building in `unit`, in `workdir`.
fn building(unit: &Unit, workdir: &std::path::Path) {
    let record = TaskRecord {
        id: TaskId("task_p".to_owned()),
        conversation: None,
        specialist: PANEL_DESIGNER.to_owned(),
        title: "Make panels".to_owned(),
        instructions: String::new(),
        constraints: Vec::new(),
        workdir: workdir.to_path_buf(),
        branch: None,
        base: None,
        created_at: Utc::now(),
        status: TaskStatus::Running { stage: None },
        run_id: Some("run_build".to_owned()),
        result: None,
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
    };
    let mut state = unit.service.state();
    state.tasks.insert(
        record.id.clone(),
        LiveTask {
            record,
            activity: ActivityId(7),
            caller: None,
            scout: None,
            filing: false,
            interactions: BTreeMap::new(),
            stopping: false,
            doing: Default::default(),
            accepts: None,
            retry: crate::retired::Retry::Never,
        },
    );
    let scope = Scope {
        new: 4,
        ..Scope::default()
    };
    state.panel_tasks.insert(
        TaskId("task_p".to_owned()),
        PanelTask {
            phase: Phase::Building(Box::new(Building::new(2, PanelStorage::Committed, scope))),
            hold: false,
            asked: true,
        },
    );
}

#[test]
fn a_builder_s_panel_that_doesn_t_work_is_refused_and_one_that_does_is_built() {
    let unit = Rig::new(Vec::new()).unit();
    let dir = tempfile::tempdir().unwrap();
    building(&unit, dir.path());
    let outputs = vec![
        answer("stuck", "Stuck", stuck(), false),
        answer("cards", "Cards", plain(), false),
    ];
    unit.rig.backend.inner.set_worker_outputs(Ok(outputs));
    unit.service.pop_in(&TaskId("task_p".to_owned()));
    let state = unit.service.state();
    let Phase::Building(building) = &state.panel_tasks[&TaskId("task_p".to_owned())].phase else {
        panic!("still building");
    };
    let refused = building.refusals();
    assert_eq!(refused.len(), 1);
    assert_eq!(refused[0].0, "stuck");
    assert!(
        refused[0].1.contains("smoke test: static status"),
        "{}",
        refused[0].1
    );
    assert_eq!(building.built, [("cards".to_owned(), "Cards".to_owned())]);
}

#[test]
fn a_panel_whose_very_file_looked_wrong_is_refused_with_what_to_change() {
    use crate::look_desk::{Judged, LookVerdict, panel_hash, read_verdict, write_verdict};
    let unit = Rig::new(Vec::new()).unit();
    let dir = tempfile::tempdir().unwrap();
    building(&unit, dir.path());
    let text = plain().to_string();
    put(dir.path(), ".polywright/panels/cards.yaml", &text);
    let verdict = |hash: String| LookVerdict {
        hash,
        judged: Judged::Repair,
        problems: vec!["The text is clipped.".to_owned()],
        polish: Vec::new(),
        summary: "Cramped.".to_owned(),
    };
    write_verdict(dir.path(), "cards", &verdict(panel_hash(&text)));
    // A look its check asked for meanwhile is answered, here at once.
    put(
        dir.path(),
        ".polywright/local/panel-check/look/other.request.json",
        r#"{"hash": "h", "title": "Other"}"#,
    );
    let output = polywright_backend::WorkerOutput {
        run_id: "run_cards".to_owned(),
        stage: polywright_backend::tools::PANEL_BUILDER_STAGE.to_owned(),
        content: json!({"id": "cards", "title": "Cards", "description": "Every card."}).to_string(),
        running: false,
    };
    unit.rig
        .backend
        .inner
        .set_worker_outputs(Ok(vec![output.clone()]));
    let task = TaskId("task_p".to_owned());
    unit.service.pop_in(&task);
    let refused = {
        let state = unit.service.state();
        let Phase::Building(building) = &state.panel_tasks[&task].phase else {
            panic!("still building");
        };
        building.refusals()
    };
    assert_eq!(refused.len(), 1);
    assert!(
        refused[0].1.contains("its screenshot needs work: Cramped."),
        "{}",
        refused[0].1
    );
    assert_eq!(
        read_verdict(dir.path(), "other").unwrap().judged,
        Judged::Unjudged
    );
    // A verdict on an earlier file is no reason: the panel as it is now
    // is built.
    write_verdict(dir.path(), "cards", &verdict("earlier".to_owned()));
    let again = polywright_backend::WorkerOutput {
        run_id: "run_cards_again".to_owned(),
        ..output
    };
    unit.rig.backend.inner.set_worker_outputs(Ok(vec![again]));
    unit.service.pop_in(&task);
    let state = unit.service.state();
    let Phase::Building(building) = &state.panel_tasks[&task].phase else {
        panic!("still building");
    };
    assert_eq!(building.built, [("cards".to_owned(), "Cards".to_owned())]);
}

#[test]
fn the_service_knows_its_agents_and_its_project_as_a_world() {
    let unit = Rig::new(Vec::new()).unit();
    let service = &unit.service;
    let artist: ProposedAgent = serde_json::from_value(json!({
        "id": "artist", "name": "Artist", "purpose": "Art.", "why": "Pictures."
    }))
    .unwrap();
    service
        .state()
        .starting_agents
        .insert("artist".to_owned(), artist);
    service.state().failed_agents.insert(
        "painter".to_owned(),
        ("Painter".to_owned(), "no".to_owned()),
    );
    let agents = service.known_agents();
    assert_eq!(agents["coder"], AgentState::Ready);
    assert_eq!(agents["artist"], AgentState::BeingSetUp);
    assert_eq!(agents["painter"], AgentState::Failed);
    let work = tempfile::tempdir().unwrap();
    put(work.path(), "notes.md", "from the workspace");
    put(&unit.rig.project.root, "notes.md", "from the project");
    put(&unit.rig.project.root, "only.md", "the project's");
    // A kind with items is read as it is; one with none gets samples.
    let card: polywright_core::kind::KindDef =
        toml::from_str("id = \"card\"\nname = \"Card\"\n").unwrap();
    let blank: polywright_core::kind::KindDef =
        toml::from_str("id = \"blank\"\nname = \"Blank\"\n").unwrap();
    let store = &unit.rig.store.inner;
    polywright_context::testing::Seed::save_kind(store, &card).unwrap();
    polywright_context::testing::Seed::save_kind(store, &blank).unwrap();
    let mut item = polywright_core::item::ItemRecord::new(
        polywright_core::kind::KindId::new("card").unwrap(),
        polywright_core::ItemId("real".to_owned()),
    );
    item.parts = vec![
        serde_json::from_value(json!({
            "slot": "picture", "path": "art/real.png", "sha256": "0".repeat(64),
            "mime_type": "image/png", "size": 3
        }))
        .unwrap(),
    ];
    polywright_context::testing::Seed::save_item(store, &item).unwrap();
    let world = service.smoke_world(Some(work.path()));
    let call = |of: &str| pipeui_core::host::HostCall {
        panel: "p".to_owned(),
        node: "n".to_owned(),
        kind: "items".to_owned(),
        config: json!({"of": of}).as_object().cloned().unwrap(),
        bound: Vec::new(),
        by_user: false,
    };
    let cards = world.subscribe(&call("card")).unwrap();
    assert_eq!(
        cards[0].payload.as_json().unwrap()["items"][0]["id"],
        "real"
    );
    let blanks = world.subscribe(&call("blank")).unwrap();
    assert_eq!(
        blanks[0].payload.as_json().unwrap()["items"][0]["id"],
        "sample-1"
    );
    assert_eq!(
        world.file("notes.md").as_deref(),
        Some(&b"from the workspace"[..])
    );
    assert_eq!(
        world.file("only.md").as_deref(),
        Some(&b"the project's"[..])
    );
    assert!(world.file("none.md").is_none());
    assert!(world.has_agent("artist"));
    assert!(!world.has_agent("painter"));
}

#[test]
fn the_agents_are_left_for_the_check_and_read_back() {
    let work = tempfile::tempdir().unwrap();
    assert_eq!(read_agents(work.path()), None);
    let agents = BTreeMap::from([("artist".to_owned(), AgentState::BeingSetUp)]);
    write_agents(work.path(), &agents);
    assert_eq!(read_agents(work.path()), Some(agents.clone()));
    // A workspace that can't hold them is only logged.
    let file = work.path().join("a-file");
    std::fs::write(&file, "").unwrap();
    write_agents(&file, &agents);
    assert_eq!(read_agents(&file), None);
}

#[test]
fn the_builders_check_uses_the_panel_when_it_has_a_runner() {
    let temp = tempfile::tempdir().unwrap();
    let site = CheckSite {
        work: temp.path().join("work"),
        project: temp.path().join("project"),
        storage: PanelStorage::Committed,
        look_wait: std::time::Duration::ZERO,
    };
    let file = crate::pipeline::panel_file(site.storage, "board");
    put(&site.work, &file, &stuck().to_string());
    let args = json!({"id": "board", "title": "Board"});
    let validate = validator();
    let (text, error) = check(&validate, Some(runner()), &site, &args);
    assert!(error, "{text}");
    assert!(
        text.contains(NOT_CLEAN) && text.contains("static status"),
        "{text}"
    );
    // Without a runner it is only checked, as before.
    let (text, error) = check(&validate, None, &site, &args);
    assert!(!error && text.contains(CLEAN), "{text}");
    put(&site.work, &file, &plain().to_string());
    let (text, error) = check(&validate, Some(runner()), &site, &args);
    assert!(!error && text.contains(CLEAN), "{text}");
    let _ = Arc::new(());
}
