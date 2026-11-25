use std::fs::File;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Duration;

use crate::clock::Timestamp;

use super::*;
use crate::conversation::{MessageContent, Role};
use crate::decision::{
    AutonomyLevel, CategoryRule, DecidedBy, DecisionCategory, DecisionStatus, Door, Impact,
    Preferences,
};
use crate::task::{TaskDisposition, TaskStatus};
use crate::workspace::ViewSpec;
use crate::{DecisionId, MessageId, TaskId};
use polywright_context::bound::reads::ReadSite;
use polywright_testkit::{TempProject, tracing_guard, with_silenced_panics};

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_unix(1_700_000_000 + seconds, 0).unwrap()
}

fn manifest() -> ProjectManifest {
    let mut manifest = ProjectManifest::named("todo-web");
    manifest.description = "A small todo app".to_string();
    manifest.kind = Some("static web app".to_string());
    manifest.tools = vec!["html".to_string(), "javascript".to_string()];
    manifest.preferences = Preferences {
        autonomy: Some(AutonomyLevel::GuideMe),
        categories: [
            (DecisionCategory::Dependencies, CategoryRule::AlwaysAsk),
            (DecisionCategory::Testing, CategoryRule::Proceed),
        ]
        .into(),
    };
    manifest
}

fn decision(id: &str, summary: &str) -> DecisionRecord {
    DecisionRecord {
        id: DecisionId(id.to_string()),
        at: at(0),
        conversation: Some(ConversationId("conv_1".to_string())),
        task: None,
        summary: summary.to_string(),
        choice: "local storage".to_string(),
        rationale: "no server needed".to_string(),
        door: Door::TwoWay,
        category: DecisionCategory::Data,
        impact: Impact::Low,
        decided_by: DecidedBy::Agent,
        status: DecisionStatus::Accepted,
        revert: Some("switch the store".to_string()),
    }
}

fn message(text: &str) -> TranscriptRecord {
    TranscriptRecord::Message {
        message: Message {
            id: MessageId(format!("msg_{}", text.len())),
            role: Role::User,
            author: None,
            panel: None,
            attachments: Vec::new(),
            file: None,
            at: at(1),
            content: MessageContent::Text {
                text: text.to_string(),
            },
        },
    }
}

fn items() -> TranscriptRecord {
    TranscriptRecord::ModelItems {
        items: vec![serde_json::json!({"type": "reasoning", "encrypted": "abc"})],
    }
}

fn task(id: &str, created: i64) -> TaskRecord {
    TaskRecord {
        id: TaskId(id.to_string()),
        conversation: None,
        specialist: "coder".to_string(),
        title: format!("Task {id}"),
        instructions: "Add a button".to_string(),
        constraints: vec![],
        workdir: PathBuf::from("/work"),
        branch: Some(format!("polywright/{id}")),
        base: Some("0123abcd".to_string()),
        created_at: at(created),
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
    }
}

fn workspace() -> WorkspaceManifest {
    WorkspaceManifest {
        views: vec![ViewSpec {
            id: "open-todos".to_string(),
            title: "Open todos".to_string(),
            description: "What is left".to_string(),
            doc: serde_json::json!({
                "panel_id": "open-todos", "title": "Open todos",
                "description": "What is left",
                "ui": {"kind": "text", "text": "Hi", "size": 1.5},
                "sources": {"count": {"kind": "state", "initial": {"done": false, "tags": []}}},
            }),
            accepted: true,
            storage: crate::panel::PanelStorage::Committed,
            error: None,
        }],
    }
}

fn initialized() -> (TempProject, FsStateStore) {
    let temp = TempProject::new();
    let store = FsStateStore::new(temp.path());
    store.init(&manifest()).unwrap();
    (temp, store)
}

fn variant(err: &StoreError) -> String {
    let debug = format!("{err:?}");
    debug
        .split(|c: char| !c.is_alphanumeric())
        .next()
        .unwrap()
        .to_string()
}

fn replace_with_dir(path: &Path) {
    if path.is_dir() {
        std::fs::remove_dir_all(path).unwrap();
    } else if path.exists() {
        std::fs::remove_file(path).unwrap();
    }
    std::fs::create_dir_all(path).unwrap();
}

fn set_modified(path: &Path, time: SystemTime) {
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(time)
        .unwrap();
}

fn poison<T>(mutex: &Mutex<T>) {
    with_silenced_panics(|| {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let _guard = mutex.lock().unwrap();
            panic!("poison the lock");
        }));
    });
    assert!(mutex.is_poisoned());
}

#[test]
fn before_init_reads_are_empty_and_writes_are_refused() {
    let temp = TempProject::new();
    let store = FsStateStore::new(temp.path());
    let conversation = ConversationId::generate();

    assert!(!store.exists());
    assert_eq!(store.load_manifest().unwrap(), None);
    assert_eq!(
        store.load_workspace().unwrap(),
        WorkspaceManifest::default()
    );
    assert_eq!(store.load_decisions().unwrap(), vec![]);
    assert_eq!(store.load_tasks().unwrap(), vec![]);
    assert_eq!(store.latest_conversation().unwrap(), None);

    let refused = [
        store.save_manifest(&manifest()).unwrap_err(),
        store.append_decision(&decision("dec_1", "x")).unwrap_err(),
        store
            .append_transcript(&conversation, &message("hi"))
            .unwrap_err(),
        store.load_transcript(&conversation).unwrap_err(),
        store.save_task(&task("task_1", 0)).unwrap_err(),
        store.save_workspace(&workspace()).unwrap_err(),
    ];
    for err in &refused {
        assert_eq!(variant(err), "NotInitialized");
        assert_eq!(
            err.to_string(),
            "this project has no .polywright directory yet"
        );
    }
    assert!(!store.dir().exists(), "nothing was written");
}

#[test]
fn the_state_directory_is_in_the_project() {
    let temp = TempProject::new();
    let store = FsStateStore::new(temp.path());
    assert_eq!(store.dir(), temp.path().join(".polywright"));
}

#[test]
fn init_lays_out_the_state_directory() {
    let (_temp, store) = initialized();
    assert!(store.exists());
    for dir in [CONVERSATIONS_DIR, TASKS_DIR] {
        assert!(store.dir().join(dir).is_dir(), "{dir}");
    }
    // Tasks work outside the project; an older version's worktrees stay
    // ignored.
    assert!(!store.dir().join("worktrees").exists());
    assert_eq!(
        std::fs::read_to_string(store.dir().join(".gitignore")).unwrap(),
        "conversations/\ntasks/\nworktrees/\nlocal/\n"
    );
    assert_eq!(store.load_manifest().unwrap(), Some(manifest()));
    assert_eq!(store.load_decisions().unwrap(), vec![]);
    assert_eq!(store.load_tasks().unwrap(), vec![]);
    assert_eq!(store.latest_conversation().unwrap(), None);
    assert_eq!(
        store.load_workspace().unwrap(),
        WorkspaceManifest::default()
    );
}

#[test]
fn init_again_keeps_the_existing_files() {
    let (_temp, store) = initialized();
    std::fs::write(store.dir().join(".gitignore"), "mine\n").unwrap();
    store.init(&ProjectManifest::named("other")).unwrap();
    assert_eq!(store.load_manifest().unwrap(), Some(manifest()));
    assert_eq!(
        std::fs::read_to_string(store.dir().join(".gitignore")).unwrap(),
        "mine\n"
    );
}

#[test]
fn init_completes_a_bare_state_directory() {
    let temp = TempProject::new().with_marker();
    let store = FsStateStore::new(temp.path());
    assert!(store.exists());
    assert_eq!(store.load_manifest().unwrap(), None);
    store.init(&manifest()).unwrap();
    assert_eq!(store.load_manifest().unwrap(), Some(manifest()));
}

/// `.polywright/` as a fresh clone of a project that commits it has it: the
/// manifest, the ledger and the ignore file, but none of the git-ignored
/// directories.
fn fresh_clone() -> (TempProject, FsStateStore, String) {
    let (temp, store) = initialized();
    store.append_decision(&decision("dec_1", "first")).unwrap();
    for dir in [CONVERSATIONS_DIR, TASKS_DIR] {
        std::fs::remove_dir_all(store.dir().join(dir)).unwrap();
    }
    let manifest = std::fs::read_to_string(store.dir().join(MANIFEST_FILE)).unwrap()
        + "# kept as the user wrote it\n";
    std::fs::write(store.dir().join(MANIFEST_FILE), &manifest).unwrap();
    (temp, store, manifest)
}

#[test]
fn a_fresh_clone_of_committed_state_reads_as_empty() {
    let (_temp, store, _manifest) = fresh_clone();
    assert!(store.exists());
    assert_eq!(store.load_manifest().unwrap(), Some(manifest()));
    assert_eq!(
        store.load_decisions().unwrap(),
        vec![decision("dec_1", "first")]
    );
    assert_eq!(store.load_tasks().unwrap(), vec![]);
    assert_eq!(store.latest_conversation().unwrap(), None);
    assert_eq!(
        store.load_transcript(&ConversationId::generate()).unwrap(),
        vec![]
    );
}

#[test]
fn a_fresh_clone_of_committed_state_accepts_new_records() {
    let (_temp, store, _manifest) = fresh_clone();
    let conversation = ConversationId("conv_a".to_string());
    store
        .append_transcript(&conversation, &message("hello"))
        .unwrap();
    assert_eq!(
        store.load_transcript(&conversation).unwrap(),
        vec![message("hello")]
    );
    assert_eq!(store.latest_conversation().unwrap(), Some(conversation));
    store.save_task(&task("task_a", 0)).unwrap();
    assert_eq!(store.load_tasks().unwrap(), vec![task("task_a", 0)]);
}

#[test]
fn init_restores_a_fresh_clone_without_touching_its_manifest() {
    let (_temp, store, manifest) = fresh_clone();
    std::fs::remove_file(store.dir().join(GITIGNORE_FILE)).unwrap();
    store.init(&ProjectManifest::named("other")).unwrap();
    for dir in [CONVERSATIONS_DIR, TASKS_DIR] {
        assert!(store.dir().join(dir).is_dir(), "{dir}");
    }
    assert_eq!(
        std::fs::read_to_string(store.dir().join(GITIGNORE_FILE)).unwrap(),
        GITIGNORE
    );
    assert_eq!(
        std::fs::read_to_string(store.dir().join(MANIFEST_FILE)).unwrap(),
        manifest,
        "byte for byte"
    );
    assert_eq!(
        store.load_decisions().unwrap(),
        vec![decision("dec_1", "first")]
    );
}

#[test]
fn init_reports_a_directory_it_cannot_create() {
    let temp = TempProject::new().with_file(".polywright", "not a directory");
    let store = FsStateStore::new(temp.path());
    let err = store.init(&manifest()).unwrap_err();
    assert_eq!(variant(&err), "Io");
    assert!(err.to_string().starts_with("could not access "), "{err}");
    assert!(std::error::Error::source(&err).is_some());
}

#[test]
fn init_reports_a_file_it_cannot_write() {
    let temp = TempProject::new().with_dir(".polywright/.gitignore");
    let err = FsStateStore::new(temp.path())
        .init(&manifest())
        .unwrap_err();
    assert_eq!(variant(&err), "Io");
}

#[test]
fn the_manifest_is_replaced_whole() {
    let (_temp, store) = initialized();
    let mut changed = manifest();
    changed.name = "renamed".to_string();
    changed.preferences = Preferences::default();
    changed.kind = None;
    store.save_manifest(&changed).unwrap();
    assert_eq!(store.load_manifest().unwrap(), Some(changed));
}

#[test]
fn the_manifest_is_readable_toml() {
    let (_temp, store) = initialized();
    let text = std::fs::read_to_string(store.dir().join("project.toml")).unwrap();
    assert!(text.contains("name = \"todo-web\""), "{text}");
    assert!(text.contains("dependencies = \"always_ask\""), "{text}");
}

#[test]
fn a_manifest_that_does_not_parse_is_invalid() {
    let (_temp, store) = initialized();
    std::fs::write(store.dir().join("project.toml"), "name = 3").unwrap();
    let err = store.load_manifest().unwrap_err();
    assert_eq!(variant(&err), "Invalid");
    assert!(
        err.to_string().contains("project.toml is not valid: "),
        "{err}"
    );
}

#[test]
fn an_unreadable_manifest_is_an_io_error() {
    let (_temp, store) = initialized();
    replace_with_dir(&store.dir().join("project.toml"));
    assert_eq!(variant(&store.load_manifest().unwrap_err()), "Io");
    assert_eq!(
        variant(&store.save_manifest(&manifest()).unwrap_err()),
        "Io"
    );
}

#[test]
fn decisions_append_in_order() {
    let (_temp, store) = initialized();
    store.append_decision(&decision("dec_1", "first")).unwrap();
    store.append_decision(&decision("dec_2", "second")).unwrap();
    store
        .append_decision(&decision("dec_1", "first, again"))
        .unwrap();
    assert_eq!(
        store.load_decisions().unwrap(),
        vec![
            decision("dec_1", "first"),
            decision("dec_2", "second"),
            decision("dec_1", "first, again"),
        ]
    );
    let text = std::fs::read_to_string(store.dir().join("decisions.jsonl")).unwrap();
    assert_eq!(text.lines().count(), 3);
}

#[test]
fn a_ledger_line_that_does_not_parse_is_skipped() {
    let _trace = tracing_guard();
    let (_temp, store) = initialized();
    store.append_decision(&decision("dec_1", "first")).unwrap();
    files::append_line(&store.dir().join("decisions.jsonl"), "{\"truncated").unwrap();
    store.append_decision(&decision("dec_2", "second")).unwrap();
    assert_eq!(
        store.load_decisions().unwrap(),
        vec![decision("dec_1", "first"), decision("dec_2", "second")]
    );
}

#[test]
fn an_unusable_ledger_is_an_io_error() {
    let (_temp, store) = initialized();
    replace_with_dir(&store.dir().join("decisions.jsonl"));
    assert_eq!(variant(&store.load_decisions().unwrap_err()), "Io");
    assert_eq!(
        variant(&store.append_decision(&decision("dec_1", "x")).unwrap_err()),
        "Io"
    );
}

#[test]
fn transcripts_keep_each_conversation_apart() {
    let (_temp, store) = initialized();
    let first = ConversationId::generate();
    let second = ConversationId::generate();
    store.append_transcript(&first, &message("hello")).unwrap();
    store.append_transcript(&second, &message("other")).unwrap();
    store.append_transcript(&first, &items()).unwrap();
    assert_eq!(
        store.load_transcript(&first).unwrap(),
        vec![message("hello"), items()]
    );
    assert_eq!(
        store.load_transcript(&second).unwrap(),
        vec![message("other")]
    );
    assert!(
        store
            .dir()
            .join("conversations")
            .join(format!("{}.jsonl", first.0))
            .is_file()
    );
}

#[test]
fn a_conversation_with_no_transcript_yet_is_empty() {
    let (_temp, store) = initialized();
    assert_eq!(
        store.load_transcript(&ConversationId::generate()).unwrap(),
        vec![]
    );
}

#[test]
fn a_transcript_line_that_does_not_parse_is_skipped() {
    let _trace = tracing_guard();
    let (_temp, store) = initialized();
    let conversation = ConversationId("conv_a".to_string());
    store
        .append_transcript(&conversation, &message("one"))
        .unwrap();
    let path = store.dir().join("conversations").join("conv_a.jsonl");
    files::append_line(&path, "{\"record\":\"unknown\"}").unwrap();
    store
        .append_transcript(&conversation, &message("three"))
        .unwrap();
    assert_eq!(
        store.load_transcript(&conversation).unwrap(),
        vec![message("one"), message("three")]
    );
}

#[test]
fn a_conversation_id_that_could_escape_is_refused() {
    let (_temp, store) = initialized();
    let escape = ConversationId("../../outside".to_string());
    let err = store.append_transcript(&escape, &message("x")).unwrap_err();
    assert_eq!(variant(&err), "Invalid");
    assert!(
        err.to_string().contains("is not a valid record id"),
        "{err}"
    );
    assert_eq!(
        variant(&store.load_transcript(&escape).unwrap_err()),
        "Invalid"
    );
}

#[test]
fn an_unusable_transcript_is_an_io_error() {
    let (_temp, store) = initialized();
    let conversation = ConversationId("conv_a".to_string());
    replace_with_dir(&store.dir().join("conversations").join("conv_a.jsonl"));
    assert_eq!(
        variant(&store.load_transcript(&conversation).unwrap_err()),
        "Io"
    );
    assert_eq!(
        variant(
            &store
                .append_transcript(&conversation, &message("x"))
                .unwrap_err()
        ),
        "Io"
    );
}

#[test]
fn the_latest_conversation_is_the_last_modified_transcript() {
    let (_temp, store) = initialized();
    let older_id = ConversationId("conv_b".to_string());
    let newer_id = ConversationId("conv_a".to_string());
    store.append_transcript(&older_id, &message("x")).unwrap();
    store.append_transcript(&newer_id, &message("y")).unwrap();
    let dir = store.dir().join("conversations");
    let now = SystemTime::now();
    set_modified(&dir.join("conv_b.jsonl"), now);
    set_modified(&dir.join("conv_a.jsonl"), now + Duration::from_secs(60));
    assert_eq!(store.latest_conversation().unwrap(), Some(newer_id));

    set_modified(&dir.join("conv_b.jsonl"), now + Duration::from_secs(120));
    assert_eq!(store.latest_conversation().unwrap(), Some(older_id));
}

#[test]
fn equally_recent_transcripts_resolve_to_the_later_id() {
    let (_temp, store) = initialized();
    let dir = store.dir().join("conversations");
    let now = SystemTime::now();
    for id in ["conv_1", "conv_2"] {
        store
            .append_transcript(&ConversationId(id.to_string()), &message("x"))
            .unwrap();
        set_modified(&dir.join(format!("{id}.jsonl")), now);
    }
    assert_eq!(
        store.latest_conversation().unwrap(),
        Some(ConversationId("conv_2".to_string()))
    );
}

#[test]
fn only_transcripts_count_as_conversations() {
    let (_temp, store) = initialized();
    std::fs::write(store.dir().join("conversations").join("notes.txt"), "").unwrap();
    assert_eq!(store.latest_conversation().unwrap(), None);
}

#[test]
fn an_unreadable_conversations_directory_is_an_io_error() {
    let (_temp, store) = initialized();
    let dir = store.dir().join("conversations");
    std::fs::remove_dir(&dir).unwrap();
    std::fs::write(&dir, "").unwrap();
    assert_eq!(variant(&store.latest_conversation().unwrap_err()), "Io");
    assert_eq!(variant(&store.list_conversations().unwrap_err()), "Io");
}

#[test]
fn tasks_are_saved_replaced_and_listed_oldest_first() {
    let (_temp, store) = initialized();
    store.save_task(&task("task_b", 10)).unwrap();
    store.save_task(&task("task_a", 20)).unwrap();
    store.save_task(&task("task_c", 10)).unwrap();
    let mut finished = task("task_b", 10);
    finished.status = TaskStatus::Succeeded;
    store.save_task(&finished).unwrap();
    assert_eq!(
        store.load_tasks().unwrap(),
        vec![finished, task("task_c", 10), task("task_a", 20)]
    );
    let text = std::fs::read_to_string(store.dir().join("tasks").join("task_a.json")).unwrap();
    assert!(text.ends_with("}\n"), "{text}");
}

#[test]
fn task_files_that_do_not_parse_are_skipped() {
    let _trace = tracing_guard();
    let (_temp, store) = initialized();
    store.save_task(&task("task_a", 0)).unwrap();
    let dir = store.dir().join("tasks");
    std::fs::write(dir.join("task_broken.json"), "{").unwrap();
    std::fs::write(dir.join("README.md"), "not a task").unwrap();
    assert_eq!(store.load_tasks().unwrap(), vec![task("task_a", 0)]);
}

#[test]
fn an_unreadable_task_file_is_an_io_error() {
    let (_temp, store) = initialized();
    replace_with_dir(&store.dir().join("tasks").join("task_a.json"));
    assert_eq!(variant(&store.load_tasks().unwrap_err()), "Io");
    assert_eq!(
        variant(&store.save_task(&task("task_a", 0)).unwrap_err()),
        "Io"
    );
}

#[test]
fn an_unreadable_tasks_directory_is_an_io_error() {
    let (_temp, store) = initialized();
    let dir = store.dir().join("tasks");
    std::fs::remove_dir(&dir).unwrap();
    std::fs::write(&dir, "").unwrap();
    assert_eq!(variant(&store.load_tasks().unwrap_err()), "Io");
}

#[test]
fn a_task_id_that_could_escape_is_refused() {
    let (_temp, store) = initialized();
    let err = store.save_task(&task("../task", 0)).unwrap_err();
    assert_eq!(variant(&err), "Invalid");
}

#[cfg(unix)]
fn not_unicode() -> PathBuf {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    PathBuf::from(OsStr::from_bytes(b"/work/\xff"))
}

#[cfg(windows)]
fn not_unicode() -> PathBuf {
    use std::os::windows::ffi::OsStringExt;
    PathBuf::from(std::ffi::OsString::from_wide(&[0x0077, 0xD800]))
}

#[test]
fn a_task_whose_workdir_is_not_unicode_is_invalid() {
    let (_temp, store) = initialized();
    let mut record = task("task_a", 0);
    record.workdir = not_unicode();
    let err = store.save_task(&record).unwrap_err();
    assert_eq!(variant(&err), "Invalid");
    assert!(err.to_string().contains("UTF-8"), "{err}");
}

#[test]
fn the_workspace_round_trips_through_yaml() {
    let (_temp, store) = initialized();
    store.save_workspace(&workspace()).unwrap();
    assert_eq!(store.load_workspace().unwrap(), workspace());
    store.save_workspace(&WorkspaceManifest::default()).unwrap();
    assert_eq!(
        store.load_workspace().unwrap(),
        WorkspaceManifest::default()
    );
}

#[test]
fn any_json_in_a_view_survives_a_save() {
    let (_temp, store) = initialized();
    let mut workspace = workspace();
    workspace.views[0].doc = serde_json::json!({
        "panel_id": "open-todos", "title": "Open todos", "description": "What is left",
        "data": {"selected": null, "big": u64::MAX},
    });
    store.save_workspace(&workspace).unwrap();
    assert_eq!(store.load_workspace().unwrap(), workspace);
}

#[test]
fn a_workspace_that_does_not_parse_is_invalid() {
    let (_temp, store) = initialized();
    std::fs::write(store.dir().join("workspace.yaml"), "panels: 1").unwrap();
    assert_eq!(variant(&store.load_workspace().unwrap_err()), "Invalid");
}

#[test]
fn an_unusable_workspace_file_is_an_io_error() {
    let (_temp, store) = initialized();
    replace_with_dir(&store.dir().join("workspace.yaml"));
    assert_eq!(variant(&store.load_workspace().unwrap_err()), "Io");
    assert_eq!(
        variant(&store.save_workspace(&workspace()).unwrap_err()),
        "Io"
    );
}

#[test]
fn record_ids_are_plain_names() {
    assert!(is_record_id("conv_0190f2abc"));
    assert!(is_record_id("a-b"));
    assert!(is_record_id("A_1"));
    assert!(!is_record_id(""));
    assert!(!is_record_id(".."));
    assert!(!is_record_id("a/b"));
    assert!(!is_record_id("a\\b"));
}

#[test]
fn transcript_records_are_tagged() {
    let json = serde_json::to_value(items()).unwrap();
    assert_eq!(json["record"], "model_items");
    let json = serde_json::to_value(message("hi")).unwrap();
    assert_eq!(json["record"], "message");
    assert_eq!(json["message"]["content"]["type"], "text");
}

#[test]
fn an_opened_record_says_which_kind_of_conversation_it_starts() {
    let kinds = [
        (
            ConversationKind::ProjectAgent,
            r#"{"record":"opened","creator":false}"#,
        ),
        (
            ConversationKind::Creator(CreatorMode::NewProject),
            r#"{"record":"opened","creator":true,"mode":"new_project"}"#,
        ),
        (
            ConversationKind::Creator(CreatorMode::ExistingProject),
            r#"{"record":"opened","creator":true,"mode":"existing_project"}"#,
        ),
        (
            ConversationKind::PanelProposal,
            r#"{"record":"opened","creator":false,"proposal":true}"#,
        ),
    ];
    for (kind, json) in kinds {
        let record = TranscriptRecord::opened(kind);
        assert_eq!(serde_json::to_string(&record).unwrap(), json);
        let back = serde_json::from_str::<TranscriptRecord>(json).unwrap();
        assert_eq!(back, record);
        assert_eq!(back.kind(), Some(kind));
    }
}

#[test]
fn an_opened_record_from_before_modes_still_loads() {
    let old: TranscriptRecord =
        serde_json::from_str(r#"{"record":"opened","creator":true}"#).unwrap();
    assert_eq!(
        old.kind(),
        Some(ConversationKind::Creator(CreatorMode::NewProject))
    );
    let old: TranscriptRecord =
        serde_json::from_str(r#"{"record":"opened","creator":false}"#).unwrap();
    assert_eq!(old.kind(), Some(ConversationKind::ProjectAgent));
    assert_eq!(message("hi").kind(), None);
    assert_eq!(items().kind(), None);
}

#[test]
fn a_transcript_opens_with_its_opened_record() {
    let (_temp, store) = initialized();
    let conversation = ConversationId("conv_a".to_string());
    let opened = TranscriptRecord::opened(ConversationKind::Creator(CreatorMode::NewProject));
    store.append_transcript(&conversation, &opened).unwrap();
    store
        .append_transcript(&conversation, &message("hello"))
        .unwrap();
    assert_eq!(
        store.load_transcript(&conversation).unwrap(),
        vec![opened, message("hello")]
    );
}

#[test]
fn a_transcript_written_before_opened_records_still_loads() {
    let (_temp, store) = initialized();
    let path = store.dir().join(CONVERSATIONS_DIR).join("conv_old.jsonl");
    let line = serde_json::to_string(&message("hello")).unwrap();
    std::fs::write(&path, format!("{line}\n")).unwrap();
    assert_eq!(
        store
            .load_transcript(&ConversationId("conv_old".to_string()))
            .unwrap(),
        vec![message("hello")]
    );
}

#[test]
fn a_task_record_written_before_bases_still_loads() {
    let (_temp, store) = initialized();
    let mut old = serde_json::to_value(task("task_old", 0)).unwrap();
    old.as_object_mut().unwrap().remove("base");
    std::fs::write(
        store.dir().join(TASKS_DIR).join("task_old.json"),
        serde_json::to_string_pretty(&old).unwrap(),
    )
    .unwrap();
    let mut expected = task("task_old", 0);
    expected.base = None;
    assert_eq!(store.load_tasks().unwrap(), vec![expected]);
}

#[test]
fn memory_state_starts_uninitialized_and_keeps_the_first_manifest() {
    let temp = TempProject::new();
    let store = MemoryStateStore::default();
    assert!(!store.exists());
    assert_eq!(store.load_manifest().unwrap(), None);
    store.init(&manifest()).unwrap();
    store.init(&ProjectManifest::named("other")).unwrap();
    assert!(store.exists());
    assert_eq!(store.load_manifest().unwrap(), Some(manifest()));
    store
        .save_manifest(&ProjectManifest::named("other"))
        .unwrap();
    assert_eq!(
        store.load_manifest().unwrap(),
        Some(ProjectManifest::named("other"))
    );
    assert!(!temp.path().join(".polywright").exists(), "memory only");
}

#[test]
fn memory_state_holds_every_kind_of_record() {
    let store = MemoryStateStore::default();
    let first = ConversationId("conv_1".to_string());
    let second = ConversationId("conv_2".to_string());

    store.append_decision(&decision("dec_1", "a")).unwrap();
    store.append_decision(&decision("dec_2", "b")).unwrap();
    assert_eq!(
        store.load_decisions().unwrap(),
        vec![decision("dec_1", "a"), decision("dec_2", "b")]
    );

    assert_eq!(store.latest_conversation().unwrap(), None);
    store.append_transcript(&first, &message("one")).unwrap();
    store.append_transcript(&second, &message("two")).unwrap();
    store.append_transcript(&first, &items()).unwrap();
    assert_eq!(
        store.load_transcript(&first).unwrap(),
        vec![message("one"), items()]
    );
    assert_eq!(
        store.load_transcript(&ConversationId::generate()).unwrap(),
        vec![]
    );
    assert_eq!(store.latest_conversation().unwrap(), Some(first));

    store.save_task(&task("task_a", 0)).unwrap();
    store.save_task(&task("task_b", 1)).unwrap();
    let mut done = task("task_a", 0);
    done.status = TaskStatus::Cancelled;
    store.save_task(&done).unwrap();
    assert_eq!(store.load_tasks().unwrap(), vec![done, task("task_b", 1)]);

    assert_eq!(
        store.load_workspace().unwrap(),
        WorkspaceManifest::default()
    );
    store.save_workspace(&workspace()).unwrap();
    assert_eq!(store.load_workspace().unwrap(), workspace());
}

#[test]
fn memory_state_survives_a_poisoned_lock() {
    let store = MemoryStateStore::default();
    poison(&store.state);
    let conversation = ConversationId("conv_1".to_string());

    assert!(!store.exists());
    store.init(&manifest()).unwrap();
    assert_eq!(store.load_manifest().unwrap(), Some(manifest()));
    store.save_manifest(&manifest()).unwrap();
    store.append_decision(&decision("dec_1", "a")).unwrap();
    assert_eq!(store.load_decisions().unwrap().len(), 1);
    store.append_transcript(&conversation, &items()).unwrap();
    assert_eq!(store.load_transcript(&conversation).unwrap(), vec![items()]);
    assert_eq!(store.latest_conversation().unwrap(), Some(conversation));
    store.save_task(&task("task_a", 0)).unwrap();
    assert_eq!(store.load_tasks().unwrap().len(), 1);
    store.save_workspace(&workspace()).unwrap();
    assert_eq!(store.load_workspace().unwrap(), workspace());
}

// ─── Project specialists ─────────────────────────────────────────────────────

fn specialist(id: &str) -> ProjectSpecialist {
    use crate::capability::{ContentNeed, Direction, ModelRoute};
    ProjectSpecialist {
        schema: crate::specialist::SPECIALIST_SCHEMA,
        id: id.to_string(),
        name: format!("The {id}"),
        description: "Checks meshes".to_string(),
        read_only: true,
        focus: None,
        needs: vec![ContentNeed {
            purpose: None,
            mime: "model/obj".to_string(),
            direction: Direction::Read,
            why: "it reads meshes".to_string(),
        }],
        regions: Vec::new(),
        model_reason: String::new(),
        route: Some(ModelRoute {
            provider: "acme".to_string(),
            model: "mesh-1".to_string(),
        }),
        graph: serde_json::json!({"entry": "check", "stages": [{"name": "check"}], "n": null}),
        stages: Vec::new(),
        roles: Vec::new(),
        created_at: at(5),
        consumes: Vec::new(),
        produces: Vec::new(),
    }
}

#[test]
fn specialists_are_saved_replaced_listed_by_id_and_removed() {
    let (_temp, store) = initialized();
    assert_eq!(store.load_specialists().unwrap(), vec![]);
    store.save_specialist(&specialist("zeta")).unwrap();
    store.save_specialist(&specialist("alpha")).unwrap();
    let mut renamed = specialist("zeta");
    renamed.name = "Zeta, renamed".to_string();
    store.save_specialist(&renamed).unwrap();
    assert_eq!(
        store.load_specialists().unwrap(),
        vec![specialist("alpha"), renamed]
    );

    let file = store.dir().join("agents").join("alpha.toml");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("id = \"alpha\""), "{text}");
    assert!(text.contains("graph = "), "the graph is JSON text: {text}");

    store.remove_specialist("alpha").unwrap();
    assert!(!file.exists());
    store.remove_specialist("alpha").unwrap();
    assert_eq!(store.load_specialists().unwrap().len(), 1);
}

#[test]
fn specialists_are_not_ignored_by_git() {
    assert!(!GITIGNORE.contains(AGENTS_DIR));
}

#[test]
fn specialists_wait_for_project_state() {
    let temp = TempProject::new();
    let store = FsStateStore::new(temp.path());
    assert_eq!(store.load_specialists().unwrap(), vec![]);
    for err in [
        store.save_specialist(&specialist("a")).unwrap_err(),
        store.remove_specialist("a").unwrap_err(),
    ] {
        assert_eq!(variant(&err), "NotInitialized");
    }
    assert!(!store.dir().exists(), "nothing was written");
}

#[test]
fn a_specialist_id_that_could_escape_is_refused() {
    let (_temp, store) = initialized();
    for err in [
        store.save_specialist(&specialist("../evil")).unwrap_err(),
        store.remove_specialist("a/b").unwrap_err(),
        store.remove_specialist("").unwrap_err(),
    ] {
        assert_eq!(variant(&err), "Invalid");
    }
}

#[test]
fn specialist_files_that_do_not_parse_are_skipped() {
    let _trace = tracing_guard();
    let (_temp, store) = initialized();
    store.save_specialist(&specialist("good")).unwrap();
    let dir = store.dir().join("agents");
    std::fs::write(dir.join("broken.toml"), "schema = ").unwrap();
    std::fs::write(dir.join("notes.md"), "not a specialist").unwrap();
    assert_eq!(store.load_specialists().unwrap(), vec![specialist("good")]);
}

#[test]
fn an_unusable_specialist_file_is_an_io_error() {
    let (_temp, store) = initialized();
    let file = store.dir().join("agents").join("a.toml");
    replace_with_dir(&file);
    std::fs::write(file.join("inside"), "").unwrap();
    assert_eq!(variant(&store.load_specialists().unwrap_err()), "Io");
    assert_eq!(
        variant(&store.save_specialist(&specialist("a")).unwrap_err()),
        "Io"
    );
    assert_eq!(variant(&store.remove_specialist("a").unwrap_err()), "Io");
}

#[test]
fn an_unreadable_agents_directory_is_an_io_error() {
    let (_temp, store) = initialized();
    std::fs::write(store.dir().join("agents"), "").unwrap();
    assert_eq!(variant(&store.load_specialists().unwrap_err()), "Io");
}

#[test]
fn memory_specialists_are_listed_by_id_and_survive_a_poisoned_lock() {
    let store = MemoryStateStore::default();
    poison(&store.state);
    store.save_specialist(&specialist("b")).unwrap();
    store.save_specialist(&specialist("a")).unwrap();
    store.save_specialist(&specialist("b")).unwrap();
    assert_eq!(
        store.load_specialists().unwrap(),
        vec![specialist("a"), specialist("b")]
    );
    store.remove_specialist("a").unwrap();
    store.remove_specialist("missing").unwrap();
    assert_eq!(store.load_specialists().unwrap(), vec![specialist("b")]);
}

// ─── Hookups ─────────────────────────────────────────────────────────────────

fn hookup(id: &str) -> Hookup {
    let frame = KindId::new("frame").unwrap();
    let mut hookup = Hookup::new(id, &format!("The {id}"), "polywright-make-image", frame);
    let piece = crate::hookup::PieceRef::own(&hookup.for_kind, "picture");
    hookup.outputs.insert("image".to_string(), piece);
    hookup
}

#[test]
fn hookups_are_kept_beside_specialists_one_file_an_agent() {
    let _trace = tracing_guard();
    let (_temp, store) = initialized();
    assert_eq!(store.load_hookups().unwrap(), vec![]);
    store.save_specialist(&specialist("old")).unwrap();
    store.save_hookup(&hookup("zeta")).unwrap();
    store.save_hookup(&hookup("alpha")).unwrap();
    std::fs::write(store.dir().join("agents").join("broken.toml"), "schema = 2").unwrap();
    // Each list holds its own format, and neither hides the other.
    assert_eq!(
        store.load_hookups().unwrap(),
        vec![hookup("alpha"), hookup("zeta")]
    );
    assert_eq!(store.load_specialists().unwrap(), vec![specialist("old")]);
    let file = store.dir().join("agents").join("alpha.toml");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.starts_with("schema = 2\nid = \"alpha\"\n"), "{text}");
    // An id names one file: a hookup takes a specialist's place, and back.
    store.save_hookup(&hookup("old")).unwrap();
    assert_eq!(store.load_specialists().unwrap(), vec![]);
    store.save_specialist(&specialist("old")).unwrap();
    assert_eq!(store.load_hookups().unwrap().len(), 2);
    store.remove_specialist("alpha").unwrap();
    assert!(!file.exists());
    assert_eq!(store.load_hookups().unwrap(), vec![hookup("zeta")]);
}

#[test]
fn hookups_wait_for_project_state_and_a_safe_id() {
    let temp = TempProject::new();
    let store = FsStateStore::new(temp.path());
    assert_eq!(store.load_hookups().unwrap(), vec![]);
    let error = store.save_hookup(&hookup("a")).unwrap_err();
    assert_eq!(variant(&error), "NotInitialized");
    let (_temp, store) = initialized();
    let error = store.save_hookup(&hookup("../evil")).unwrap_err();
    assert_eq!(variant(&error), "Invalid");
    std::fs::write(store.dir().join("agents"), "").unwrap();
    assert_eq!(variant(&store.load_hookups().unwrap_err()), "Io");
}

#[test]
fn an_agent_s_own_blueprint_is_kept_in_its_folder_and_goes_with_it() {
    let temp = TempProject::new();
    let store = FsStateStore::new(temp.path());
    let error = store.save_agent_manifest("a", "[graph]").unwrap_err();
    assert_eq!(variant(&error), "NotInitialized");
    let (_temp, store) = initialized();
    assert_eq!(store.load_agent_manifest("alpha").unwrap(), None);
    store.save_hookup(&hookup("alpha")).unwrap();
    store.save_agent_manifest("alpha", "[blueprint]\n").unwrap();
    store.save_agent_manifest("alpha", "[graph]\n").unwrap();
    let file = store.dir().join("agents").join("alpha").join("agent.toml");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "[graph]\n");
    assert_eq!(
        store.load_agent_manifest("alpha").unwrap().as_deref(),
        Some("[graph]\n")
    );
    // The folder is no agent of its own.
    assert_eq!(store.load_hookups().unwrap(), vec![hookup("alpha")]);
    store.remove_specialist("alpha").unwrap();
    assert!(!file.exists());
    assert!(!store.dir().join("agents").join("alpha").exists());
    assert_eq!(store.load_agent_manifest("alpha").unwrap(), None);
    // A folder that holds more keeps it.
    store.save_agent_manifest("beta", "[graph]\n").unwrap();
    let kept = store.dir().join("agents").join("beta").join("notes.md");
    std::fs::write(&kept, "mine").unwrap();
    store.remove_specialist("beta").unwrap();
    assert!(kept.exists());
    for error in [
        store.save_agent_manifest("../evil", "").unwrap_err(),
        store.load_agent_manifest("a/b").unwrap_err(),
    ] {
        assert_eq!(variant(&error), "Invalid");
    }
}

#[test]
fn an_unusable_agent_blueprint_file_is_an_io_error() {
    let (_temp, store) = initialized();
    let file = store.dir().join("agents").join("a").join("agent.toml");
    replace_with_dir(&file);
    std::fs::write(file.join("inside"), "").unwrap();
    assert_eq!(variant(&store.load_agent_manifest("a").unwrap_err()), "Io");
    let error = store.save_agent_manifest("a", "[graph]").unwrap_err();
    assert_eq!(variant(&error), "Io");
    assert_eq!(variant(&store.remove_specialist("a").unwrap_err()), "Io");
    std::fs::write(store.dir().join("agents").join("b"), "").unwrap();
    let error = store.save_agent_manifest("b", "[graph]").unwrap_err();
    assert_eq!(variant(&error), "Io");
}

#[test]
fn memory_agent_blueprints_go_with_their_agent() {
    let store = MemoryStateStore::default();
    store.save_agent_manifest("a", "[graph]").unwrap();
    assert_eq!(
        store.load_agent_manifest("a").unwrap().as_deref(),
        Some("[graph]")
    );
    store.remove_specialist("a").unwrap();
    assert_eq!(store.load_agent_manifest("a").unwrap(), None);
}

#[test]
fn an_old_agent_is_kept_apart_from_the_agents_and_forgotten_on_its_own() {
    let _trace = tracing_guard();
    let (_temp, store) = initialized();
    assert_eq!(store.load_old_agents().unwrap(), vec![]);
    store.save_specialist(&specialist("old")).unwrap();
    store.keep_old_agent(&specialist("old")).unwrap();
    store.keep_old_agent(&specialist("alpha")).unwrap();
    store.save_hookup(&hookup("old")).unwrap();
    let dir = store.dir().join(OLD_AGENTS_DIR);
    // A hookup, or a file that is no agent, is never taken for one kept.
    std::fs::write(dir.join("hooked.toml"), hookup("hooked").to_toml()).unwrap();
    std::fs::write(dir.join("broken.toml"), "schema = 2").unwrap();
    assert_eq!(
        store.load_old_agents().unwrap(),
        vec![specialist("alpha"), specialist("old")]
    );
    // Kept apart: the project's agents are the hookup alone.
    assert_eq!(store.load_specialists().unwrap(), vec![]);
    assert_eq!(store.load_hookups().unwrap(), vec![hookup("old")]);
    store.remove_old_agent("alpha").unwrap();
    store.remove_old_agent("never-kept").unwrap();
    assert_eq!(store.load_old_agents().unwrap(), vec![specialist("old")]);
    let error = store.keep_old_agent(&specialist("../evil")).unwrap_err();
    assert_eq!(variant(&error), "Invalid");
    // A kept file that can't be read is said, not skipped.
    std::fs::create_dir(dir.join("folder.toml")).unwrap();
    assert_eq!(variant(&store.load_old_agents().unwrap_err()), "Io");
    assert_eq!(
        variant(&store.remove_old_agent("folder").unwrap_err()),
        "Io"
    );
    let error = store.remove_old_agent("../evil").unwrap_err();
    assert_eq!(variant(&error), "Invalid");
    let temp = TempProject::new();
    let bare = FsStateStore::new(temp.path());
    let error = bare.remove_old_agent("a").unwrap_err();
    assert_eq!(variant(&error), "NotInitialized");
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::write(&dir, "").unwrap();
    assert_eq!(variant(&store.load_old_agents().unwrap_err()), "Io");

    let memory = MemoryStateStore::default();
    memory.keep_old_agent(&specialist("b")).unwrap();
    memory.keep_old_agent(&specialist("a")).unwrap();
    assert_eq!(
        memory.load_old_agents().unwrap(),
        vec![specialist("a"), specialist("b")]
    );
    memory.remove_old_agent("a").unwrap();
    assert_eq!(memory.load_old_agents().unwrap(), vec![specialist("b")]);
}

#[test]
fn memory_hookups_share_their_ids_with_specialists() {
    let store = MemoryStateStore::default();
    store.save_hookup(&hookup("b")).unwrap();
    store.save_hookup(&hookup("a")).unwrap();
    assert_eq!(
        store.load_hookups().unwrap(),
        vec![hookup("a"), hookup("b")]
    );
    store.save_specialist(&specialist("a")).unwrap();
    assert_eq!(store.load_hookups().unwrap(), vec![hookup("b")]);
    store.save_hookup(&hookup("a")).unwrap();
    assert_eq!(store.load_specialists().unwrap(), vec![]);
    store.remove_specialist("a").unwrap();
    store.remove_specialist("b").unwrap();
    assert_eq!(store.load_hookups().unwrap(), vec![]);
}

#[test]
fn conversations_are_listed_oldest_first_on_disk_and_in_memory() {
    let (_temp, store) = initialized();
    assert_eq!(store.list_conversations().unwrap(), vec![]);
    for id in ["conv_b", "conv_a"] {
        store
            .append_transcript(&ConversationId(id.to_string()), &message("hi"))
            .unwrap();
    }
    std::fs::write(store.dir().join(CONVERSATIONS_DIR).join("notes.txt"), "").unwrap();
    let ids = |list: Vec<ConversationId>| list.into_iter().map(|id| id.0).collect::<Vec<_>>();
    assert_eq!(
        ids(store.list_conversations().unwrap()),
        ["conv_a", "conv_b"]
    );

    let memory = MemoryStateStore::default();
    memory.init(&manifest()).unwrap();
    for id in ["conv_b", "conv_a"] {
        memory
            .append_transcript(&ConversationId(id.to_string()), &message("hi"))
            .unwrap();
    }
    assert_eq!(
        ids(memory.list_conversations().unwrap()),
        ["conv_a", "conv_b"]
    );
}

fn creation() -> CreationRecord {
    let interview = ConversationId("conv_1".to_string());
    let mut record =
        CreationRecord::started(CreatorMode::NewProject, "web demo", &interview, "call_1");
    record.progressed(crate::worker::CreationProgress {
        step: crate::worker::CreationStep::SaveConfig,
        state: crate::worker::StepState::Done,
        detail: None,
        retries: Vec::new(),
    });
    record
}

#[test]
fn setting_up_is_recorded_on_this_machine_only() {
    let temp = TempProject::new();
    let store = FsStateStore::new(temp.path());
    assert_eq!(store.load_creation().unwrap(), None, "nothing yet");
    assert_eq!(
        variant(&store.save_creation(&creation()).unwrap_err()),
        "NotInitialized"
    );
    store.init(&manifest()).unwrap();
    store.save_creation(&creation()).unwrap();
    assert_eq!(store.load_creation().unwrap(), Some(creation()));
    assert!(store.dir().join(CREATION_FILE).is_file());
    let ignored = std::fs::read_to_string(store.dir().join(GITIGNORE_FILE)).unwrap();
    assert!(ignored.contains("local/"), "{ignored}");
}

#[test]
fn a_creation_record_that_cannot_be_read_says_why() {
    let (_temp, store) = initialized();
    let path = store.dir().join(CREATION_FILE);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "{ not json").unwrap();
    assert_eq!(variant(&store.load_creation().unwrap_err()), "Invalid");
    replace_with_dir(&path);
    assert_eq!(variant(&store.load_creation().unwrap_err()), "Io");
    assert_eq!(
        variant(&store.save_creation(&creation()).unwrap_err()),
        "Io"
    );
}

#[test]
fn memory_keeps_the_creation_record_too() {
    let memory = MemoryStateStore::default();
    assert_eq!(memory.load_creation().unwrap(), None);
    memory.save_creation(&creation()).unwrap();
    assert_eq!(memory.load_creation().unwrap(), Some(creation()));
}

fn jobs() -> crate::jobs::Jobs {
    crate::jobs::Jobs {
        jobs: vec![crate::jobs::Job {
            id: "tune-enemy".to_string(),
            title: "Tune an enemy".to_string(),
            ..crate::jobs::Job::default()
        }],
        ..crate::jobs::Jobs::default()
    }
}

#[test]
fn the_jobs_are_kept_on_this_machine() {
    let temp = TempProject::new();
    let store = FsStateStore::new(temp.path());
    assert_eq!(store.load_jobs().unwrap(), None, "nothing yet");
    assert_eq!(
        variant(&store.save_jobs(&jobs()).unwrap_err()),
        "NotInitialized"
    );
    store.init(&manifest()).unwrap();
    store.save_jobs(&jobs()).unwrap();
    assert_eq!(store.load_jobs().unwrap(), Some(jobs()));
    assert!(store.dir().join(crate::jobs::JOBS_FILE).is_file());
    let path = store.dir().join(crate::jobs::JOBS_FILE);
    std::fs::write(&path, "{ not json").unwrap();
    assert_eq!(variant(&store.load_jobs().unwrap_err()), "Invalid");
    replace_with_dir(&path);
    assert_eq!(variant(&store.load_jobs().unwrap_err()), "Io");
    assert_eq!(variant(&store.save_jobs(&jobs()).unwrap_err()), "Io");
}

#[test]
fn memory_keeps_the_jobs_too() {
    let memory = MemoryStateStore::default();
    assert_eq!(memory.load_jobs().unwrap(), None);
    memory.save_jobs(&jobs()).unwrap();
    assert_eq!(memory.load_jobs().unwrap(), Some(jobs()));
}

/// A binding manifest of one read site.
fn reads() -> CodeReads {
    let mut reads = CodeReads::default();
    reads.keep(&[ReadSite {
        item: "character/frog".to_owned(),
        field: "speed".to_owned(),
        path: panel_spec::path::ProjectPath::new("src/frog.src").unwrap(),
        line: 3,
    }]);
    reads
}

#[test]
fn the_binding_manifest_is_kept_with_the_project() {
    let temp = TempProject::new();
    let store = FsStateStore::new(temp.path());
    assert_eq!(
        store.load_reads().unwrap(),
        CodeReads::default(),
        "none yet"
    );
    assert_eq!(
        variant(&store.save_reads(&reads()).unwrap_err()),
        "NotInitialized"
    );
    store.init(&manifest()).unwrap();
    store.save_reads(&reads()).unwrap();
    assert_eq!(store.load_reads().unwrap(), reads());
    let path = store.dir().join(READS_FILE);
    assert!(path.is_file());
    std::fs::write(&path, "{ not json").unwrap();
    assert_eq!(variant(&store.load_reads().unwrap_err()), "Invalid");
    replace_with_dir(&path);
    assert_eq!(variant(&store.load_reads().unwrap_err()), "Io");
    assert_eq!(variant(&store.save_reads(&reads()).unwrap_err()), "Io");
    let memory = MemoryStateStore::default();
    assert_eq!(memory.load_reads().unwrap(), CodeReads::default());
    memory.save_reads(&reads()).unwrap();
    assert_eq!(memory.load_reads().unwrap(), reads());
}

/// Each store's kinds, items, blobs and mime rows, through its
/// [`ItemStore`]: what one keeps the other reads back.
fn forwards(store: &dyn ItemStore) {
    use polywright_context::testing::Seed;
    let card: KindDef = toml::from_str("id = \"card\"\nname = \"Card\"\n").unwrap();
    store.save_kind(&card).unwrap();
    assert!(
        store
            .load_kinds()
            .unwrap()
            .iter()
            .any(|kind| kind.id == card.id)
    );
    let item = crate::item::ItemRecord::new(card.id.clone(), crate::ItemId("a".to_string()));
    store.save_item(&item).unwrap();
    assert!(store.load_item(&item.key()).unwrap().is_some());
    assert_eq!(store.load_items(&card.id).unwrap().len(), 1);
    assert_eq!(store.load_all_items().unwrap().len(), 1);
    store.remove_item(&item.key()).unwrap();
    assert!(store.load_item(&item.key()).unwrap().is_none());
    store.remove_kind(&card.id).unwrap();
    let sha = "277089d91c0bdf4f2e6862ba7e4a07605119431f5d13f726dd352b06f1b206a9";
    store.put_blob(sha, b"bytes").unwrap();
    assert_eq!(
        store.load_blob(sha).unwrap().as_deref(),
        Some(&b"bytes"[..])
    );
    let rows: toml::Table = toml::from_str("[\"text/x-test\"]\nis_text = true\n").unwrap();
    store.save_mime_rows(&rows).unwrap();
    assert_eq!(store.load_mime_rows().unwrap(), rows);
}

#[test]
fn both_stores_keep_kinds_items_blobs_and_mime_rows() {
    let (temp, fs) = initialized();
    forwards(&fs);
    assert_eq!(fs.project_root().as_deref(), Some(temp.path()));
    let memory = MemoryStateStore::default();
    memory.init(&manifest()).unwrap();
    forwards(&memory);
    assert_eq!(memory.project_root(), None);
}
