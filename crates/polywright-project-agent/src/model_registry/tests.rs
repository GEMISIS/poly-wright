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
    assert!(
        asked.text.contains("naming chemical/x-pdb in the question"),
        "{}",
        asked.text
    );
    assert!(written(&unit.rig).is_empty());
    // The agent's word that the user said yes registers nothing, and the
    // answer says to stop rather than to try again.
    let claimed =
        unit.service
            .register_mime_type(&desk, &talk(), &registration("chemical/x-pdb", true));
    assert!(claimed.error);
    assert!(
        claimed.text.contains("PolyWright saw no yes from the user"),
        "{}",
        claimed.text
    );
    assert!(claimed.text.contains("Leave it unregistered"));
    assert!(written(&unit.rig).is_empty());
    assert!(unit.rig.store.inner.load_decisions().unwrap().is_empty());
    // The user's yes, passed on to the agent creator's task here, registers
    // it, decided by the user; a desk with no snapshot is left as it is.
    let creator = unit.service.catalog.agent_creator.id.clone();
    let task = running(&unit, "t-asking", &creator, Some(talk()));
    let question = polywright_backend::Interaction {
        id: "q1".to_string(),
        kind: InteractionKind::Confirm,
        prompt: "Register chemical/x-pdb as a text type for .pdb files?".to_string(),
        options: Vec::new(),
        tool: None,
        answer_options: Vec::new(),
    };
    unit.service
        .state()
        .tasks
        .get_mut(&task)
        .unwrap()
        .interactions
        .insert("q1".to_string(), question);
    let allow = polywright_core::TaskAnswer::Allow { note: None };
    unit.service
        .answer_task(task.clone(), "q1".to_string(), allow);
    polywright_testkit::wait_until("the answer to be kept", &mut || {
        let state = unit.service.state();
        !state.tasks[&task].confirmed.is_empty()
    });
    let yes =
        unit.service
            .register_mime_type(&desk, &talk(), &registration("chemical/x-pdb", false));
    assert!(!yes.error, "{}", yes.text);
    assert_eq!(written(&unit.rig).len(), 1);
    let ledger = unit.rig.store.inner.load_decisions().unwrap();
    assert_eq!(ledger.len(), 1);
    assert_eq!(ledger[0].decided_by, DecidedBy::User);
    assert!(ledger[0].rationale.contains("The user said yes"));
}

/// Keep `yes` as the user's answer, at `second`, to `question`, asked by
/// the task `task`.
fn answered(unit: &Unit, task: &polywright_core::TaskId, question: &str, yes: bool, second: i64) {
    let at = chrono::DateTime::from_timestamp(second, 0).unwrap();
    let seen = Confirmed {
        question: question.to_string(),
        yes,
        at,
    };
    let mut state = unit.service.state();
    state.tasks.get_mut(task).unwrap().confirmed.push(seen);
}

#[test]
fn a_seen_no_refuses_until_a_later_yes() {
    let unit = Rig::new(Vec::new()).manifest(guide_me()).unit();
    let dir = tempfile::tempdir().unwrap();
    let desk = ModelDesk {
        dir: dir.path().join("desk"),
    };
    let creator = unit.service.catalog.agent_creator.id.clone();
    let task = running(&unit, "t-asking", &creator, Some(talk()));
    answered(&unit, &task, "Register chemical/x-pdb?", false, 10);
    for confirmed in [false, true] {
        let no = unit.service.register_mime_type(
            &desk,
            &talk(),
            &registration("chemical/x-pdb", confirmed),
        );
        assert!(no.error);
        assert!(no.text.contains("the user said no"), "{}", no.text);
        assert!(no.text.contains("don't ask again"), "{}", no.text);
    }
    assert!(written(&unit.rig).is_empty());
    assert!(unit.rig.store.inner.load_decisions().unwrap().is_empty());
    // An earlier yes doesn't outweigh the no; a later one does.
    answered(&unit, &task, "Add chemical/x-pdb to the registry?", true, 5);
    let still =
        unit.service
            .register_mime_type(&desk, &talk(), &registration("chemical/x-pdb", true));
    assert!(still.text.contains("the user said no"), "{}", still.text);
    answered(
        &unit,
        &task,
        "So, register chemical/x-pdb after all?",
        true,
        20,
    );
    let yes =
        unit.service
            .register_mime_type(&desk, &talk(), &registration("chemical/x-pdb", true));
    assert!(!yes.error, "{}", yes.text);
}

#[test]
fn a_yes_to_another_question_or_from_another_task_does_not_register_it() {
    let unit = Rig::new(Vec::new()).manifest(guide_me()).unit();
    let dir = tempfile::tempdir().unwrap();
    let desk = ModelDesk {
        dir: dir.path().join("desk"),
    };
    let creator = unit.service.catalog.agent_creator.id.clone();
    let task = running(&unit, "t-asking", &creator, Some(talk()));
    for question in [
        "Use the bundled font?",
        "Register chemical/x-pdb2?",
        "Register chemical/x-pdb.v2?",
        "Register vnd.chemical/x-pdb?",
    ] {
        answered(&unit, &task, question, true, 1);
    }
    // A yes to the very question, but in another conversation's creator
    // task, or in a task of another agent's.
    let elsewhere = running(
        &unit,
        "t-elsewhere",
        &creator,
        Some(ConversationId("c2".to_string())),
    );
    answered(&unit, &elsewhere, "Register chemical/x-pdb?", true, 2);
    let coder = running(&unit, "t-coder", "coder", Some(talk()));
    answered(&unit, &coder, "Register chemical/x-pdb?", true, 3);
    let answer =
        unit.service
            .register_mime_type(&desk, &talk(), &registration("chemical/x-pdb", true));
    assert!(answer.error);
    assert!(answer.text.contains("saw no yes"), "{}", answer.text);
    assert!(written(&unit.rig).is_empty());
}

#[test]
fn a_question_names_a_type_only_whole() {
    let mime = "chemical/x-pdb";
    for question in [
        "Register chemical/x-pdb?",
        "Register Chemical/X-PDB.",
        "chemical/x-pdb",
        "Register `chemical/x-pdb` (.pdb files)",
        "Add chemical/x-pdb. It is text.",
    ] {
        assert!(names(question, mime), "{question}");
    }
    for question in [
        "Register chemical/x-pdb2?",
        "Register chemical/x-pdb.v2?",
        "Register vnd.chemical/x-pdb?",
        "Register chemical/x-pd?",
        "Use the font?",
    ] {
        assert!(!names(question, mime), "{question}");
    }
}

#[test]
fn only_a_yes_or_no_question_s_answer_is_kept() {
    let ask = |kind| polywright_backend::Interaction {
        id: "q".to_string(),
        kind,
        prompt: "Register chemical/x-pdb?".to_string(),
        options: Vec::new(),
        tool: None,
        answer_options: Vec::new(),
    };
    let confirm = ask(InteractionKind::Confirm);
    let yes = |answer: InteractionAnswer| confirmed(Some(&confirm), &answer).map(|seen| seen.yes);
    assert_eq!(yes(InteractionAnswer::Approve), Some(true));
    let option = |id: &str| InteractionAnswer::Option {
        id: id.to_string(),
        feedback: None,
    };
    assert_eq!(yes(option("allow")), Some(true));
    assert_eq!(yes(option("deny-feedback")), Some(false));
    assert_eq!(yes(InteractionAnswer::Deny { feedback: None }), Some(false));
    assert_eq!(yes(InteractionAnswer::Text("yes".to_string())), Some(false));
    let seen = confirmed(Some(&confirm), &InteractionAnswer::Approve).unwrap();
    assert_eq!(seen.question, "Register chemical/x-pdb?");
    let approval = ask(InteractionKind::ToolApproval);
    assert_eq!(
        confirmed(Some(&approval), &InteractionAnswer::Approve),
        None
    );
    assert_eq!(confirmed(None, &InteractionAnswer::Approve), None);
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
    let creator = unit.service.catalog.agent_creator.id.clone();
    running(unit, "t-creator", &creator, None)
}

/// A task `id` of `specialist`'s, running for the conversation `talk`.
fn running(
    unit: &Unit,
    id: &str,
    specialist: &str,
    talk: Option<ConversationId>,
) -> polywright_core::TaskId {
    use polywright_core::task::{TaskDisposition, TaskRecord, TaskStatus};
    let task = polywright_core::TaskId(id.to_string());
    let record = TaskRecord {
        id: task.clone(),
        conversation: talk,
        specialist: specialist.to_string(),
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
        refused: Default::default(),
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
            blueprint: None,
            waiting: None,
            resolving: false,
            confirmed: Vec::new(),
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
