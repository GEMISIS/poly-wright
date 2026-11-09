//! Registering a type the agent creator worked out, under the autonomy
//! setting, as a recorded decision.

use polywright_backend::BackendError;
use polywright_backend::fake::FakeBackendCall;
use polywright_core::capability::lookup::ModelSnapshot;
use polywright_core::decision::{AutonomyLevel, Preferences};
use polywright_core::manifest::ProjectManifest;
use polywright_core::store::StateStore;
use serde_json::json;

use super::*;
use crate::tests::support::*;

fn registration(mime: &str, confirmed: bool) -> Registration {
    serde_json::from_value(json!({
        "mime": mime,
        "family": "Text",
        "is_text": true,
        "extensions": [".PDB", " "],
        "why": "protein structures",
        "user_confirmed": confirmed,
    }))
    .unwrap()
}

fn guide_me() -> ProjectManifest {
    ProjectManifest {
        preferences: Preferences {
            autonomy: Some(AutonomyLevel::GuideMe),
            ..Default::default()
        },
        ..ProjectManifest::named("demo")
    }
}

fn talk() -> ConversationId {
    ConversationId("c1".to_string())
}

fn written(rig: &Rig) -> Vec<(String, MimeRow)> {
    rig.backend
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            FakeBackendCall::UpsertMimeRow { mime_type, row } => Some((mime_type, row)),
            _ => None,
        })
        .collect()
}

#[test]
fn balanced_registers_it_records_the_assumption_and_updates_the_snapshot() {
    let unit = Rig::new(Vec::new()).unit();
    let dir = tempfile::tempdir().unwrap();
    let desk = ModelDesk {
        dir: dir.path().join("desk"),
    };
    desk.write_snapshot(&ModelSnapshot::default()).unwrap();
    let open = unit.service.open_conversation();
    let answer =
        unit.service
            .register_mime_type(&desk, &open, &registration("Chemical/X-PDB", false));
    assert!(!answer.error, "{}", answer.text);
    assert!(
        answer
            .text
            .starts_with("Registered chemical/x-pdb (family text, text, files .pdb)"),
        "{}",
        answer.text
    );
    let row = MimeRow {
        family: Some("text".to_string()),
        text: Some(true),
        extensions: Some(vec!["pdb".to_string()]),
        ..MimeRow::default()
    };
    assert_eq!(
        written(&unit.rig),
        vec![("chemical/x-pdb".to_string(), row.clone())]
    );
    assert_eq!(
        desk.snapshot().unwrap().mime_rows.get("chemical/x-pdb"),
        Some(&row)
    );
    let ledger = unit.rig.store.inner.load_decisions().unwrap();
    assert_eq!(ledger.len(), 1);
    assert_eq!(ledger[0].summary, "Registered the type chemical/x-pdb");
    assert_eq!(ledger[0].decided_by, DecidedBy::Agent);
    assert_eq!(ledger[0].door, Door::TwoWay);
    assert_eq!(ledger[0].revert.as_deref(), Some(REMOVE_ROW));
    // The assumption is shown in the conversation.
    let shown = unit.rig.store.transcript(&open).iter().any(|record| {
        format!("{record:?}").contains("Add chemical/x-pdb (family text, text, files .pdb)")
    });
    assert!(shown);
}

#[test]
fn guide_me_has_the_agent_ask_first_then_records_the_users_yes() {
    let unit = Rig::new(Vec::new()).manifest(guide_me()).unit();
    let dir = tempfile::tempdir().unwrap();
    let desk = ModelDesk {
        dir: dir.path().join("desk"),
    };
    let asked =
        unit.service
            .register_mime_type(&desk, &talk(), &registration("chemical/x-pdb", false));
    assert!(asked.error);
    assert!(asked.text.contains("ask_user_confirm"), "{}", asked.text);
    assert!(asked.text.contains("Guide me"), "{}", asked.text);
    assert!(written(&unit.rig).is_empty());
    // With the user's yes it is registered, decided by the user; a desk
    // with no snapshot is left as it is.
    let yes =
        unit.service
            .register_mime_type(&desk, &talk(), &registration("chemical/x-pdb", true));
    assert!(!yes.error, "{}", yes.text);
    let ledger = unit.rig.store.inner.load_decisions().unwrap();
    assert_eq!(ledger.len(), 1);
    assert_eq!(ledger[0].decided_by, DecidedBy::User);
    assert!(ledger[0].rationale.contains("The user said yes"));
}

#[test]
fn a_bad_type_or_family_or_a_leviath_refusal_registers_nothing() {
    let unit = Rig::new(Vec::new()).unit();
    let dir = tempfile::tempdir().unwrap();
    let desk = ModelDesk {
        dir: dir.path().join("desk"),
    };
    for mime in ["audio/*", "not a type"] {
        let answer = unit
            .service
            .register_mime_type(&desk, &talk(), &registration(mime, false));
        assert!(answer.error);
        assert!(answer.text.contains("is not one type"), "{}", answer.text);
    }
    let mut nameless = registration("chemical/x-pdb", false);
    nameless.family = " ".to_string();
    let answer = unit.service.register_mime_type(&desk, &talk(), &nameless);
    assert!(answer.text.contains("Name its family"), "{}", answer.text);
    unit.rig
        .backend
        .inner
        .on_upsert_mime_row(Err(BackendError::Rejected("bad row".to_string())));
    let refused =
        unit.service
            .register_mime_type(&desk, &talk(), &registration("chemical/x-pdb", false));
    assert!(refused.error);
    assert!(
        refused
            .text
            .starts_with("Leviath didn't register chemical/x-pdb"),
        "{}",
        refused.text
    );
    assert!(unit.rig.store.inner.load_decisions().unwrap().is_empty());
}

#[test]
fn a_binary_type_with_no_extensions_says_so() {
    let unit = Rig::new(Vec::new()).unit();
    let dir = tempfile::tempdir().unwrap();
    let desk = ModelDesk {
        dir: dir.path().join("desk"),
    };
    let mut binary = registration("chemical/x-blob", false);
    binary.is_text = false;
    binary.extensions.clear();
    let answer = unit.service.register_mime_type(&desk, &talk(), &binary);
    assert!(
        answer
            .text
            .starts_with("Registered chemical/x-blob (family text, not text) in"),
        "{}",
        answer.text
    );
}

#[test]
fn every_request_on_the_desk_is_answered() {
    let unit = Rig::new(Vec::new()).unit();
    let dir = tempfile::tempdir().unwrap();
    let desk = ModelDesk {
        dir: dir.path().join("desk"),
    };
    std::fs::create_dir_all(desk.dir.join(crate::model_tools::REQUESTS_DIR)).unwrap();
    let request = serde_json::to_string(&registration("chemical/x-pdb", false)).unwrap();
    std::fs::write(
        desk.dir
            .join(crate::model_tools::REQUESTS_DIR)
            .join("1.request.json"),
        request,
    )
    .unwrap();
    unit.service.answer_registrations(&desk, &talk());
    assert!(crate::model_tools::requests(&desk).is_empty());
    assert_eq!(written(&unit.rig).len(), 1);
}

#[test]
fn the_agent_creator_s_launch_gets_the_model_tools_on_a_desk_with_a_snapshot() {
    use polywright_agents::model_tools::{FIND_MODELS, REGISTER_MIME_TYPE, model_tool_name};
    let unit = Rig::new(Vec::new()).unit();
    let mut launch = crate::tasks::Launch {
        args: crate::tests::kinds::handing("agent-creator", &[], None),
        // The real graph, whose stages are the agent creator's.
        definition: polywright_agents::catalog().agent_creator,
        conversation: talk(),
        caller: None,
        scout: None,
        context: Vec::new(),
        allow: Vec::new(),
        filing: false,
        resolving: None,
    };
    unit.service.creator_inputs(&mut launch);
    let graph = &launch.definition.graph;
    let server = &graph["mcp_servers"][0];
    assert_eq!(server["name"], "polywright");
    let args: Vec<&str> = server["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|arg| arg.as_str().unwrap())
        .collect();
    assert_eq!(args[..2], [model_tools::COMMAND, "--desk"]);
    let desk = ModelDesk {
        dir: args[2].into(),
    };
    assert!(desk.dir.starts_with(&unit.rig.project.root));
    let snapshot = desk.snapshot().unwrap();
    assert!(snapshot.mime_rows.contains_key("image/png"));
    for stage in ["study", "plan", "review"] {
        let tools = graph["stages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|found| found["name"] == stage)
            .unwrap()["tools"]
            .to_string();
        assert!(tools.contains(&model_tool_name(FIND_MODELS)), "{stage}");
        assert!(
            tools.contains(&model_tool_name(REGISTER_MIME_TYPE)),
            "{stage}"
        );
    }
}

#[test]
fn a_desk_is_answered_while_its_run_may_still_start() {
    let unit = Rig::new(Vec::new()).unit();
    unit.service
        .model_desk_poll_ms
        .store(5, std::sync::atomic::Ordering::SeqCst);
    let dir = tempfile::tempdir().unwrap();
    let desk = ModelDesk {
        dir: dir.path().join("desk"),
    };
    std::fs::create_dir_all(desk.dir.join(model_tools::REQUESTS_DIR)).unwrap();
    let request = serde_json::to_string(&registration("chemical/x-pdb", false)).unwrap();
    let file = desk.dir.join(model_tools::REQUESTS_DIR);
    std::fs::write(file.join("1.request.json"), request).unwrap();
    unit.service.watch_model_desk(desk.clone(), talk(), None);
    polywright_testkit::wait_until("the registration's answer", &mut || {
        file.join("1.answer.json").exists()
    });
    assert_eq!(written(&unit.rig).len(), 1);
}

/// An agent creator task, running.
fn creating(unit: &Unit) -> polywright_core::TaskId {
    use polywright_core::task::{TaskDisposition, TaskRecord, TaskStatus};
    let task = polywright_core::TaskId("t-creator".to_string());
    let record = TaskRecord {
        id: task.clone(),
        conversation: None,
        specialist: unit.service.catalog.agent_creator.id.clone(),
        title: "Design an agent".to_string(),
        instructions: "Design it".to_string(),
        constraints: Vec::new(),
        workdir: std::path::PathBuf::from("/w/creator"),
        branch: None,
        base: None,
        created_at: chrono::Utc::now(),
        status: TaskStatus::Running { stage: None },
        run_id: None,
        result: None,
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
        runs_as: None,
        inputs: Default::default(),
    };
    unit.service.state().tasks.insert(
        task.clone(),
        crate::tasks::LiveTask {
            record,
            activity: polywright_core::ActivityId(1),
            caller: None,
            scout: None,
            filing: false,
            interactions: std::collections::BTreeMap::new(),
            doing: Default::default(),
            stopping: false,
            accepts: None,
            refused: crate::refusals::Refused::default(),
            blueprint: None,
            waiting: None,
            resolving: false,
            retry: crate::retired::Retry::Never,
        },
    );
    task
}

#[test]
fn a_desk_goes_once_the_agent_creator_it_served_is_done() {
    let unit = Rig::new(Vec::new()).unit();
    unit.service
        .model_desk_poll_ms
        .store(5, std::sync::atomic::Ordering::SeqCst);
    let task = creating(&unit);
    let dir = tempfile::tempdir().unwrap();
    let desk = ModelDesk {
        dir: dir.path().join("desk"),
    };
    let requests = desk.dir.join(model_tools::REQUESTS_DIR);
    std::fs::create_dir_all(&requests).unwrap();
    let request = serde_json::to_string(&registration("chemical/x-pdb", false)).unwrap();
    std::fs::write(requests.join("1.request.json"), request).unwrap();
    unit.service.watch_model_desk(desk.clone(), talk(), None);
    // Answered while the creator runs.
    polywright_testkit::wait_until("the registration's answer", &mut || {
        requests.join("1.answer.json").exists()
    });
    unit.service.state().tasks.remove(&task);
    polywright_testkit::wait_until("the desk to go", &mut || !desk.dir.exists());
}

#[test]
fn a_desk_that_cant_be_written_leaves_the_launch_as_it_is() {
    let unit = Rig::new(Vec::new()).unit();
    // Where the desks go is a file, so no desk can be made.
    let desks = unit.rig.project.root.join(model_tools::DESKS_DIR);
    std::fs::create_dir_all(desks.parent().unwrap()).unwrap();
    std::fs::write(&desks, "not a folder").unwrap();
    let mut launch = crate::tasks::Launch {
        args: crate::tests::kinds::handing("agent-creator", &[], None),
        definition: polywright_agents::catalog().agent_creator,
        conversation: talk(),
        caller: None,
        scout: None,
        context: Vec::new(),
        allow: Vec::new(),
        filing: false,
        resolving: None,
    };
    let before = launch.definition.graph.clone();
    unit.service.model_tools_for(&mut launch, None);
    assert_eq!(launch.definition.graph, before);
}

#[cfg(unix)]
#[test]
fn a_snapshot_that_cant_be_updated_still_registers_the_type() {
    use std::os::unix::fs::PermissionsExt;
    let unit = Rig::new(Vec::new()).unit();
    let dir = tempfile::tempdir().unwrap();
    let desk = ModelDesk {
        dir: dir.path().join("desk"),
    };
    desk.write_snapshot(&ModelSnapshot::default()).unwrap();
    // The snapshot reads, but nothing new can be written beside it.
    std::fs::set_permissions(&desk.dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    let open = unit.service.open_conversation();
    let answer =
        unit.service
            .register_mime_type(&desk, &open, &registration("chemical/x-pdb", false));
    std::fs::set_permissions(&desk.dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!answer.error, "{}", answer.text);
    assert_eq!(written(&unit.rig).len(), 1);
    assert!(desk.snapshot().unwrap().mime_rows.is_empty(), "not updated");
}
