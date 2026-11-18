//! Registering a type the agent creator worked out, under the autonomy
//! setting, as a recorded decision.

use polywright_backend::BackendError;
use polywright_backend::fake::FakeBackendCall;
use polywright_backend::{InteractionAnswer, InteractionKind};
use polywright_core::capability::lookup::ModelSnapshot;
use polywright_core::clock::Timestamp;
use polywright_core::decision::{AutonomyLevel, Preferences};
use polywright_core::manifest::ProjectManifest;
use polywright_core::store::StateStore;
use serde_json::json;

use super::*;
use crate::tests::support::*;

fn registration(mime: &str) -> Registration {
    serde_json::from_value(json!({
        "mime": mime,
        "family": "Text",
        "is_text": true,
        "extensions": [".PDB", " "],
        "why": "protein structures",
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
    let answer = unit
        .service
        .register_mime_type(&desk, &open, &registration("Chemical/X-PDB"));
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

fn desk_in(dir: &tempfile::TempDir) -> ModelDesk {
    ModelDesk {
        dir: dir.path().join("desk"),
    }
}

/// The row [`registration`] adds, and PolyWright's question for it.
fn pdb_question() -> String {
    asked::question_for("chemical/x-pdb", &row_of(&registration("chemical/x-pdb")))
}

/// A yes-or-no question `id` asking `prompt`, listing Leviath's answers.
fn confirm(id: &str, prompt: &str) -> polywright_backend::Interaction {
    polywright_backend::Interaction {
        id: id.to_string(),
        kind: InteractionKind::Confirm,
        prompt: prompt.to_string(),
        options: Vec::new(),
        tool: None,
        call: None,
        answer_options: vec![
            polywright_core::task::AnswerChoice::new("yes", "Yes"),
            polywright_core::task::AnswerChoice::new("no", "No"),
        ],
    }
}

/// Keep `yes` as the user's answer to `question`, asked by `task`.
fn answered(unit: &Unit, task: &polywright_core::TaskId, question: &str, yes: bool) {
    let answer = match yes {
        true => InteractionAnswer::Approve,
        false => InteractionAnswer::Deny { feedback: None },
    };
    let asked = confirm("q", question);
    unit.service.keep_answer(task, Some(&asked), &answer);
}

/// An agent creator task working for [`talk`].
fn creating_for_talk(unit: &Unit) -> polywright_core::TaskId {
    let creator = unit.service.catalog.agent_creator.id.clone();
    running(unit, "t-asking", &creator, Some(talk()))
}

#[test]
fn guide_me_asks_its_own_question_and_registers_on_a_yes_to_it() {
    let unit = Rig::new(Vec::new()).manifest(guide_me()).unit();
    let dir = tempfile::tempdir().unwrap();
    let desk = desk_in(&dir);
    let question = pdb_question();
    assert_eq!(
        question,
        "Add the file type chemical/x-pdb (family text, read as text, files .pdb) to \
         Leviath's list of file types? The list is shared by every project on this computer, \
         and the type can be taken out again."
    );
    let asked = unit
        .service
        .register_mime_type(&desk, &talk(), &registration("chemical/x-pdb"));
    assert!(asked.error);
    assert!(
        asked.text.starts_with("Not registered yet: "),
        "{}",
        asked.text
    );
    assert!(asked.text.contains("Guide me"), "{}", asked.text);
    assert!(
        asked
            .text
            .contains(&format!("ask_user_confirm, word for word: \"{question}\"")),
        "{}",
        asked.text
    );
    assert!(written(&unit.rig).is_empty());
    // Asked again, it asks the same.
    let again = unit
        .service
        .register_mime_type(&desk, &talk(), &registration("chemical/x-pdb"));
    assert_eq!(again, asked);
    // The user's yes to that question, as the agent asked it (its spacing
    // aside), passed on to the agent creator's task here, registers it,
    // decided by the user; a desk with no snapshot is left as it is.
    let task = creating_for_talk(&unit);
    let spaced = format!("  {}", question.replace(' ', "\n "));
    let mut state = unit.service.state();
    let live = state.tasks.get_mut(&task).unwrap();
    live.interactions
        .insert("q1".to_string(), confirm("q1", &spaced));
    drop(state);
    let allow = polywright_core::TaskAnswer::Allow { note: None };
    unit.service
        .answer_task(task.clone(), "q1".to_string(), allow);
    let yes = unit
        .service
        .register_mime_type(&desk, &talk(), &registration("chemical/x-pdb"));
    assert!(!yes.error, "{}", yes.text);
    assert_eq!(written(&unit.rig).len(), 1);
    let ledger = unit.rig.store.inner.load_decisions().unwrap();
    assert_eq!(ledger.len(), 1);
    assert_eq!(ledger[0].decided_by, DecidedBy::User);
    assert!(
        ledger[0]
            .rationale
            .contains(&format!("The user said yes to \"{question}\"")),
        "{}",
        ledger[0].rationale
    );
    // The yes was used: the next call is asked again, not written.
    let used = unit
        .service
        .register_mime_type(&desk, &talk(), &registration("chemical/x-pdb"));
    assert_eq!(used, asked);
    assert_eq!(written(&unit.rig).len(), 1);
}

#[test]
fn a_row_leviath_already_has_is_registered_already_under_every_setting() {
    for manifest in [guide_me(), ProjectManifest::named("demo")] {
        let unit = Rig::new(Vec::new()).manifest(manifest).unit();
        let dir = tempfile::tempdir().unwrap();
        let desk = desk_in(&dir);
        desk.write_snapshot(&ModelSnapshot::default()).unwrap();
        let mut there = row_of(&registration("chemical/x-pdb"));
        there.extensions = Some(vec!["pdb".to_string()]);
        there.magic = Some("HEADER".to_string());
        let rows = [("chemical/x-pdb".to_string(), there.clone())].into();
        unit.rig.backend.inner.on_mime_rows(Ok(rows));
        let answer =
            unit.service
                .register_mime_type(&desk, &talk(), &registration("chemical/x-pdb"));
        assert!(!answer.error, "{}", answer.text);
        assert!(
            answer.text.starts_with(
                "chemical/x-pdb (family text, text, files .pdb) is already in Leviath's mime \
                 registry"
            ),
            "{}",
            answer.text
        );
        assert!(written(&unit.rig).is_empty());
        assert!(unit.rig.store.inner.load_decisions().unwrap().is_empty());
        assert_eq!(
            desk.snapshot().unwrap().mime_rows.get("chemical/x-pdb"),
            Some(&there)
        );
    }
    // A row with other values is a change, decided as any registration.
    let unit = Rig::new(Vec::new()).manifest(guide_me()).unit();
    let dir = tempfile::tempdir().unwrap();
    let mut other = row_of(&registration("chemical/x-pdb"));
    other.extensions = Some(vec!["ent".to_string()]);
    let rows = [("chemical/x-pdb".to_string(), other)].into();
    unit.rig.backend.inner.on_mime_rows(Ok(rows));
    let answer =
        unit.service
            .register_mime_type(&desk_in(&dir), &talk(), &registration("chemical/x-pdb"));
    assert!(
        answer.text.starts_with("Not registered yet"),
        "{}",
        answer.text
    );
    // So is a registry that can't be read.
    unit.rig
        .backend
        .inner
        .on_mime_rows(Err(BackendError::Unavailable("down".to_string())));
    let unread =
        unit.service
            .register_mime_type(&desk_in(&dir), &talk(), &registration("chemical/x-pdb"));
    assert_eq!(unread, answer);
}

#[test]
fn only_a_yes_to_this_row_s_own_question_in_this_conversation_registers_it() {
    let unit = Rig::new(Vec::new()).manifest(guide_me()).unit();
    let dir = tempfile::tempdir().unwrap();
    let task = creating_for_talk(&unit);
    let mut other_row = registration("chemical/x-pdb");
    other_row.extensions = vec!["ent".to_string()];
    let questions = [
        asked::question_for("chemical/x-pdb", &row_of(&other_row)),
        "Register chemical/x-pdb as a text type for .pdb files?".to_string(),
        "Use the bundled font?".to_string(),
    ];
    for question in &questions {
        answered(&unit, &task, question, true);
    }
    // The very question, but in another conversation's creator task, or in
    // a task of another agent's.
    let creator = unit.service.catalog.agent_creator.id.clone();
    let elsewhere = ConversationId("c2".to_string());
    let theirs = running(&unit, "t-elsewhere", &creator, Some(elsewhere));
    answered(&unit, &theirs, &pdb_question(), true);
    let coder = running(&unit, "t-coder", "coder", Some(talk()));
    answered(&unit, &coder, &pdb_question(), true);
    let answer =
        unit.service
            .register_mime_type(&desk_in(&dir), &talk(), &registration("chemical/x-pdb"));
    assert!(
        answer.text.starts_with("Not registered yet"),
        "{}",
        answer.text
    );
    assert!(written(&unit.rig).is_empty());
}

#[test]
fn the_latest_answer_to_the_question_counts() {
    let unit = Rig::new(Vec::new()).manifest(guide_me()).unit();
    let dir = tempfile::tempdir().unwrap();
    let task = creating_for_talk(&unit);
    let register = || {
        unit.service
            .register_mime_type(&desk_in(&dir), &talk(), &registration("chemical/x-pdb"))
    };
    // A no, then a yes, registers.
    answered(&unit, &task, &pdb_question(), false);
    let no = register();
    assert!(no.error);
    assert_eq!(
        no.text,
        "Not registered: the user said no to registering chemical/x-pdb (family text, text, \
         files .pdb). Leave it unregistered and say so in the design."
    );
    assert!(written(&unit.rig).is_empty());
    answered(&unit, &task, &pdb_question(), true);
    assert!(!register().error);
    assert_eq!(written(&unit.rig).len(), 1);
    // A yes, then a no, refuses.
    answered(&unit, &task, &pdb_question(), true);
    answered(&unit, &task, &pdb_question(), false);
    assert_eq!(register(), no);
    assert_eq!(written(&unit.rig).len(), 1);
}

#[test]
fn an_answer_is_kept_even_when_the_backend_did_not_take_it() {
    let unit = Rig::new(Vec::new()).manifest(guide_me()).unit();
    let task = creating_for_talk(&unit);
    unit.service
        .state()
        .tasks
        .get_mut(&task)
        .unwrap()
        .interactions
        .insert("q1".to_string(), confirm("q1", &pdb_question()));
    unit.rig.backend.fail.set("answer");
    let allow = polywright_core::TaskAnswer::Allow { note: None };
    unit.service
        .answer_task(task.clone(), "q1".to_string(), allow);
    // It waits again, and the yes is kept.
    polywright_testkit::wait_until("the question to wait again", &mut || {
        unit.service.state().tasks[&task]
            .interactions
            .contains_key("q1")
    });
    assert_eq!(
        unit.service.seen_answer(&talk(), &pdb_question()),
        Some(true)
    );
}

#[test]
fn only_a_yes_or_no_to_a_yes_or_no_question_is_kept() {
    let unit = Rig::new(Vec::new()).manifest(guide_me()).unit();
    let task = creating_for_talk(&unit);
    let question = pdb_question();
    let asked = confirm("q", &question);
    let option = |id: &str| InteractionAnswer::Option {
        id: id.to_string(),
        feedback: None,
    };
    let says = |answer: InteractionAnswer| asked::says_yes(&asked, &answer);
    assert_eq!(says(InteractionAnswer::Approve), Some(true));
    assert_eq!(says(option("yes")), Some(true));
    assert_eq!(says(option("no")), Some(false));
    assert_eq!(
        says(InteractionAnswer::Deny { feedback: None }),
        Some(false)
    );
    assert_eq!(says(InteractionAnswer::Text("yes".to_string())), None);
    assert_eq!(says(InteractionAnswer::Choice("Yes".to_string())), None);
    let unlisted = confirm("q", &question);
    let bare = polywright_backend::Interaction {
        answer_options: Vec::new(),
        ..unlisted
    };
    assert_eq!(asked::says_yes(&bare, &option("yes")), None);
    // Words answer neither way: nothing is kept, so the agent is asked to
    // ask, never told the user said no.
    let words = InteractionAnswer::Text("maybe".to_string());
    unit.service.keep_answer(&task, Some(&asked), &words);
    // Nor is the answer to another kind of request, or to one PolyWright
    // no longer knows, or to a task that has gone.
    let mut choice = confirm("q", &question);
    choice.kind = InteractionKind::Choice;
    let approve = InteractionAnswer::Approve;
    unit.service.keep_answer(&task, Some(&choice), &approve);
    unit.service.keep_answer(&task, None, &approve);
    let gone = polywright_core::TaskId("t-gone".to_string());
    unit.service.keep_answer(&gone, Some(&asked), &approve);
    assert_eq!(unit.service.seen_answer(&talk(), &question), None);
    assert!(unit.service.state().tasks[&task].confirmed.is_empty());
}

#[test]
fn autonomous_registers_without_asking() {
    let manifest = ProjectManifest {
        preferences: Preferences {
            autonomy: Some(AutonomyLevel::Autonomous),
            ..Default::default()
        },
        ..ProjectManifest::named("demo")
    };
    let unit = Rig::new(Vec::new()).manifest(manifest).unit();
    let dir = tempfile::tempdir().unwrap();
    let answer =
        unit.service
            .register_mime_type(&desk_in(&dir), &talk(), &registration("chemical/x-pdb"));
    assert!(!answer.error, "{}", answer.text);
    let ledger = unit.rig.store.inner.load_decisions().unwrap();
    assert_eq!(ledger[0].decided_by, DecidedBy::Agent);
}

#[test]
fn a_request_from_before_still_reads() {
    let old: Registration = serde_json::from_value(json!({
        "mime": "chemical/x-pdb",
        "family": "text",
        "is_text": true,
        "user_confirmed": true,
    }))
    .unwrap();
    assert_eq!(old.mime, "chemical/x-pdb");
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
            .register_mime_type(&desk, &talk(), &registration(mime));
        assert!(answer.error);
        assert!(answer.text.contains("is not one type"), "{}", answer.text);
    }
    let mut nameless = registration("chemical/x-pdb");
    nameless.family = " ".to_string();
    let answer = unit.service.register_mime_type(&desk, &talk(), &nameless);
    assert!(answer.text.contains("Name its family"), "{}", answer.text);
    unit.rig
        .backend
        .inner
        .on_upsert_mime_row(Err(BackendError::Rejected("bad row".to_string())));
    let refused = unit
        .service
        .register_mime_type(&desk, &talk(), &registration("chemical/x-pdb"));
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
    let mut binary = registration("chemical/x-blob");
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
    let request = serde_json::to_string(&registration("chemical/x-pdb")).unwrap();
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
    let request = serde_json::to_string(&registration("chemical/x-pdb")).unwrap();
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
        created_at: Timestamp::now(),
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
        never_launched: false,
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
            asked: false,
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
    let request = serde_json::to_string(&registration("chemical/x-pdb")).unwrap();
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
    let answer = unit
        .service
        .register_mime_type(&desk, &open, &registration("chemical/x-pdb"));
    std::fs::set_permissions(&desk.dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!answer.error, "{}", answer.text);
    assert_eq!(written(&unit.rig).len(), 1);
    assert!(desk.snapshot().unwrap().mime_rows.is_empty(), "not updated");
}
