use std::path::PathBuf;

use crate::clock::Timestamp;
use leviath_core::mime::sha256_hex;
use polywright_testkit::TempProject;

use super::*;
use crate::capability::{ContentNeed, Direction};
use crate::conversation::{CreatorMode, Message, MessageContent, Role};
use crate::creation::CreationRecord;
use crate::decision::{DecidedBy, DecisionCategory, DecisionStatus, Door, Impact};
use crate::item::PartStatus;
use crate::kind::KindCatalog;
use crate::manifest::ProjectManifest;
use crate::specialist::SPECIALIST_SCHEMA;
use crate::store::{FsStateStore, MemoryStateStore};
use crate::task::{TaskDisposition, TaskStatus};
use crate::workspace::WorkspaceManifest;
use crate::{DecisionId, MessageId, TaskId};

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_unix(1_700_000_000 + seconds, 0).unwrap()
}

fn view(id: &str, storage: PanelStorage) -> ViewSpec {
    ViewSpec {
        id: id.to_string(),
        title: "Open todos".to_string(),
        description: "What is left".to_string(),
        doc: json!({"pipeui": 1, "id": id, "ui": {"kind": "text", "text": "Hi"}}),
        accepted: true,
        storage,
        error: None,
    }
}

fn specialist() -> ProjectSpecialist {
    ProjectSpecialist {
        schema: SPECIALIST_SCHEMA,
        id: "mesh-checker".to_string(),
        name: "Mesh checker".to_string(),
        description: "Checks 3D models for holes".to_string(),
        read_only: true,
        focus: None,
        needs: vec![ContentNeed {
            purpose: None,
            mime: "model/obj".to_string(),
            direction: Direction::Read,
            why: "it reads the meshes".to_string(),
        }],
        route: None,
        regions: Vec::new(),
        model_reason: "its content needs one".to_string(),
        graph: json!({"entry": "check"}),
        stages: Vec::new(),
        roles: Vec::new(),
        created_at: at(5),
        consumes: Vec::new(),
        produces: Vec::new(),
    }
}

fn task(id: &str) -> TaskRecord {
    TaskRecord {
        id: TaskId(id.to_string()),
        conversation: None,
        specialist: "coder".to_string(),
        title: format!("Task {id}"),
        instructions: "Add a button".to_string(),
        constraints: vec![],
        workdir: PathBuf::from("/work"),
        branch: None,
        base: None,
        created_at: at(10),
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

fn decision(id: &str, summary: &str) -> DecisionRecord {
    DecisionRecord {
        id: DecisionId(id.to_string()),
        at: at(20),
        conversation: None,
        task: None,
        summary: summary.to_string(),
        choice: "local storage".to_string(),
        rationale: "no server needed".to_string(),
        door: Door::TwoWay,
        category: DecisionCategory::Data,
        impact: Impact::Low,
        decided_by: DecidedBy::Agent,
        status: DecisionStatus::Accepted,
        revert: None,
    }
}

fn message(seconds: i64) -> TranscriptRecord {
    TranscriptRecord::Message {
        message: Message {
            id: MessageId(format!("msg_{seconds}")),
            role: Role::User,
            author: None,
            panel: None,
            attachments: Vec::new(),
            file: None,
            at: at(seconds),
            content: MessageContent::Text {
                text: "hello".to_string(),
            },
        },
    }
}

fn link_ids(item: &ItemRecord) -> Vec<(&str, &str, &str)> {
    item.refs
        .iter()
        .map(|r| (r.name.as_str(), r.kind.as_str(), r.id.0.as_str()))
        .collect()
}

/// Every projected item fits its core kind.
fn fits(item: &ItemRecord) {
    assert_eq!(
        item.problems(&KindCatalog::core()),
        Vec::<String>::new(),
        "{item:?}"
    );
}

#[test]
fn a_panel_reads_as_a_panel_item_whose_doc_is_its_file() {
    let registry = MimeRegistry::builtin();
    let committed = view("open-todos", PanelStorage::Committed);
    let item = panel_item(&committed, &registry);
    fits(&item);
    assert_eq!(item.kind.as_str(), kind::PANEL);
    assert_eq!(item.id.0, "open-todos");
    assert_eq!(
        Value::Object(item.fields.clone()),
        json!({"title": "Open todos", "description": "What is left", "accepted": true,
               "storage": "committed"})
    );
    let doc = &item.parts[0];
    assert_eq!(doc.slot, "doc");
    assert_eq!(doc.path.as_str(), ".polywright/panels/open-todos.yaml");
    assert_eq!(doc.blob.mime_type.as_str(), PANEL_MIME);
    let text = panel::to_text(&committed.panel_file());
    assert_eq!(doc.blob.sha256, sha256_hex(text.as_bytes()));

    let temp = TempProject::new();
    panel::write_panel(
        temp.path(),
        PanelStorage::Committed,
        &committed.panel_file(),
    )
    .unwrap();
    assert_eq!(doc.status(temp.path()), PartStatus::Present);

    let local = panel_item(&view("drafts", PanelStorage::Local), &registry);
    fits(&local);
    assert_eq!(local.fields["storage"], "local");
    assert_eq!(
        local.parts[0].path.as_str(),
        ".polywright/local/panels/drafts.yaml"
    );
}

#[test]
fn a_broken_panel_has_no_doc_and_says_why() {
    let registry = MimeRegistry::builtin();
    let mut broken = view("broken", PanelStorage::Committed);
    broken.error = Some("not a panel file".to_string());
    let item = panel_item(&broken, &registry);
    fits(&item);
    assert_eq!(item.parts, vec![]);
    assert_eq!(item.fields["error"], "not a panel file");
    let odd = panel_item(&view("../odd", PanelStorage::Committed), &registry);
    assert_eq!(odd.parts, vec![]);
}

#[test]
fn a_project_specialist_reads_as_an_agent_item() {
    let specialist = specialist();
    let item = agent_item(&specialist, &MimeRegistry::builtin());
    fits(&item);
    assert_eq!(item.kind.as_str(), kind::AGENT);
    assert_eq!(item.created, Some(at(5)));
    assert_eq!(item.fields["read_only"], true);
    assert_eq!(item.fields["needs"][0]["mime"], "model/obj");
    let definition = &item.parts[0];
    assert_eq!(
        definition.path.as_str(),
        ".polywright/agents/mesh-checker.toml"
    );
    assert_eq!(definition.blob.mime_type.as_str(), TOML_MIME);

    let temp = TempProject::new();
    let store = FsStateStore::new(temp.path());
    store.init(&ProjectManifest::named("x")).unwrap();
    store.save_specialist(&specialist).unwrap();
    assert_eq!(definition.status(temp.path()), PartStatus::Present);
}

#[test]
fn a_task_reads_as_a_task_item_linked_to_its_agent() {
    let plain = task_item(&task("task_1"));
    fits(&plain);
    assert_eq!(plain.created, Some(at(10)));
    assert_eq!(plain.fields["status"], json!("running"));
    assert!(plain.fields.get("status_detail").is_none());
    for (status, word, detail) in [
        (TaskStatus::Queued, "queued", None),
        (TaskStatus::Starting, "starting", None),
        (
            TaskStatus::Running {
                stage: Some("build".into()),
            },
            "running",
            Some("build"),
        ),
        (
            TaskStatus::NeedsAttention {
                reason: "an approval".into(),
            },
            "needs_attention",
            Some("an approval"),
        ),
        (TaskStatus::Succeeded, "succeeded", None),
        (
            TaskStatus::Failed {
                message: "no disk".into(),
            },
            "failed",
            Some("no disk"),
        ),
        (TaskStatus::Cancelled, "cancelled", None),
    ] {
        let item = task_item(&TaskRecord {
            status,
            ..task("task_9")
        });
        fits(&item);
        assert_eq!(item.fields["status"], json!(word));
        assert_eq!(
            item.fields.get("status_detail"),
            detail.map(|d| json!(d)).as_ref()
        );
    }
    assert_eq!(plain.fields["disposition"], "pending");
    assert_eq!(link_ids(&plain), [("agent", "agent", "coder")]);

    let mut resolver = task("task_2");
    resolver.conversation = Some(ConversationId("conv_1".to_string()));
    resolver.resolves = Some(TaskId("task_1".to_string()));
    let item = task_item(&resolver);
    fits(&item);
    assert_eq!(
        link_ids(&item),
        [
            ("agent", "agent", "coder"),
            ("conversation", "conversation", "conv_1"),
            ("resolves", "task", "task_1"),
        ]
    );
}

#[test]
fn a_decision_reads_as_a_decision_item() {
    let plain = decision_item(&decision("dec_1", "Keep todos locally"));
    fits(&plain);
    assert_eq!(plain.created, Some(at(20)));
    assert_eq!(plain.fields["door"], "two_way");
    assert_eq!(plain.fields.get("revert"), None);
    assert_eq!(plain.refs, vec![]);

    let mut full = decision("dec_2", "Use a database");
    full.revert = Some("switch the store".to_string());
    full.conversation = Some(ConversationId("conv_1".to_string()));
    full.task = Some(TaskId("task_1".to_string()));
    let item = decision_item(&full);
    fits(&item);
    assert_eq!(item.fields["revert"], "switch the store");
    assert_eq!(
        link_ids(&item),
        [
            ("conversation", "conversation", "conv_1"),
            ("task", "task", "task_1")
        ]
    );
}

#[test]
fn a_conversation_reads_as_a_conversation_item() {
    let id = ConversationId("conv_1".to_string());
    let records = [
        TranscriptRecord::opened(ConversationKind::ProjectAgent),
        message(30),
        TranscriptRecord::ModelItems { items: vec![] },
        message(40),
    ];
    let item = conversation_item(&id, &records);
    fits(&item);
    // Named by its first message from the user (live run 11's Build
    // Progress listed conversations by their ids).
    assert_eq!(
        Value::Object(item.fields.clone()),
        json!({"kind": "project_agent", "messages": 2, "title": "\u{201c}hello\u{201d}"})
    );
    assert_eq!((item.created, item.updated), (Some(at(30)), Some(at(40))));

    let creator = [TranscriptRecord::opened(ConversationKind::Creator(
        CreatorMode::ExistingProject,
    ))];
    let item = conversation_item(&id, &creator);
    fits(&item);
    assert_eq!(item.fields["kind"], "creator");
    assert_eq!(item.fields["mode"], "existing_project");
    assert_eq!(item.fields["title"], CREATOR_TITLE);
    assert_eq!((item.created, item.updated), (None, None));

    let proposal = [TranscriptRecord::opened(ConversationKind::PanelProposal)];
    assert_eq!(
        conversation_item(&id, &proposal).fields["kind"],
        "panel_proposal"
    );

    let unknown = conversation_item(&id, &[]);
    assert_eq!(
        Value::Object(unknown.fields),
        json!({"messages": 0, "title": AGENT_TITLE})
    );
}

#[test]
fn a_long_first_message_names_a_conversation_cut_short() {
    let mut first = message(1);
    if let TranscriptRecord::Message { message } = &mut first {
        message.content = MessageContent::Text {
            text: format!("{}\nsecond line", "word ".repeat(30)),
        };
    }
    let title = conversation_title(&[first], 20);
    assert_eq!(title, "\u{201c}word word word word\u{2026}\u{201d}");
    assert_eq!(cut("short", 9), "short");
}

#[test]
fn a_title_is_cut_at_a_word_never_inside_one() {
    // Live run 16's Decisions & Chats: a quote cut mid-word.
    assert_eq!(cut("one two three", 8), "one two\u{2026}");
    assert_eq!(cut("one two three", 7), "one two\u{2026}");
    assert_eq!(cut("one two three", 9), "one two\u{2026}");
    assert_eq!(cut("unbroken", 4), "unbr\u{2026}");
}

#[test]
fn a_conversation_that_cut_its_title_keeps_the_whole_first_line() {
    let id = ConversationId("conv_1".to_string());
    let line = "word ".repeat(30).trim_end().to_owned();
    let mut first = message(1);
    if let TranscriptRecord::Message { message } = &mut first {
        message.content = MessageContent::Text {
            text: format!("{line}\nsecond line"),
        };
    }
    let item = conversation_item(&id, &[first]);
    fits(&item);
    assert_eq!(item.fields["opening"], line.as_str());
    let short = conversation_item(&id, &[message(1)]);
    assert!(!short.fields.contains_key("opening"));
}

#[test]
fn everything_a_store_keeps_reads_as_items() {
    let store = MemoryStateStore::default();
    store
        .save_workspace(&WorkspaceManifest {
            views: vec![view("open-todos", PanelStorage::Committed)],
        })
        .unwrap();
    store.save_specialist(&specialist()).unwrap();
    store.save_task(&task("task_1")).unwrap();
    store.append_decision(&decision("dec_1", "First")).unwrap();
    store.append_decision(&decision("dec_2", "Other")).unwrap();
    store
        .append_decision(&decision("dec_1", "Revised"))
        .unwrap();
    let conversation = ConversationId("conv_1".to_string());
    store
        .append_transcript(&conversation, &message(30))
        .unwrap();
    let items = all(&store, &MimeRegistry::builtin()).unwrap();
    let keys: Vec<(&str, &str)> = items
        .iter()
        .map(|item| (item.kind.as_str(), item.id.0.as_str()))
        .collect();
    assert_eq!(
        keys,
        [
            ("panel", "open-todos"),
            ("agent", "mesh-checker"),
            ("task", "task_1"),
            ("decision", "dec_1"),
            ("decision", "dec_2"),
            ("conversation", "conv_1"),
        ]
    );
    assert_eq!(items[3].fields["summary"], "Revised");
    items.iter().for_each(fits);
}

/// A state store whose one operation `fails` fails.
struct Failing {
    inner: MemoryStateStore,
    fails: &'static str,
}

impl Failing {
    fn check(&self, op: &str) -> Result<(), StoreError> {
        match op == self.fails {
            true => Err(StoreError::NotInitialized),
            false => Ok(()),
        }
    }
}

impl crate::store::ItemStore for Failing {
    fn load_kinds(&self) -> Result<Vec<crate::kind::KindDef>, StoreError> {
        self.inner.load_kinds()
    }
    fn write_kind(
        &self,
        kind: &crate::kind::KindDef,
        token: polywright_context::WriteToken,
    ) -> Result<(), StoreError> {
        self.inner.write_kind(kind, token)
    }
    fn delete_kind(
        &self,
        id: &KindId,
        token: polywright_context::WriteToken,
    ) -> Result<(), StoreError> {
        self.inner.delete_kind(id, token)
    }
    fn load_item(&self, key: &crate::item::ItemKey) -> Result<Option<ItemRecord>, StoreError> {
        self.check("item")?;
        self.inner.load_item(key)
    }
    fn load_items(&self, kind: &KindId) -> Result<Vec<ItemRecord>, StoreError> {
        self.check("item")?;
        self.inner.load_items(kind)
    }
    fn load_all_items(&self) -> Result<Vec<ItemRecord>, StoreError> {
        self.check("items")?;
        self.inner.load_all_items()
    }
    fn write_item(
        &self,
        item: &ItemRecord,
        token: polywright_context::WriteToken,
    ) -> Result<(), StoreError> {
        self.inner.write_item(item, token)
    }
    fn delete_item(
        &self,
        key: &crate::item::ItemKey,
        token: polywright_context::WriteToken,
    ) -> Result<(), StoreError> {
        self.inner.delete_item(key, token)
    }
    fn put_blob(&self, sha256: &str, bytes: &[u8]) -> Result<ProjectPath, StoreError> {
        self.inner.put_blob(sha256, bytes)
    }
    fn load_blob(&self, sha256: &str) -> Result<Option<Vec<u8>>, StoreError> {
        self.inner.load_blob(sha256)
    }
    fn load_mime_rows(&self) -> Result<toml::Table, StoreError> {
        self.inner.load_mime_rows()
    }
    fn save_mime_rows(&self, rows: &toml::Table) -> Result<(), StoreError> {
        self.inner.save_mime_rows(rows)
    }
}

impl StateStore for Failing {
    fn exists(&self) -> bool {
        self.inner.exists()
    }
    fn init(&self, manifest: &ProjectManifest) -> Result<(), StoreError> {
        self.inner.init(manifest)
    }
    fn load_manifest(&self) -> Result<Option<ProjectManifest>, StoreError> {
        self.inner.load_manifest()
    }
    fn save_manifest(&self, manifest: &ProjectManifest) -> Result<(), StoreError> {
        self.inner.save_manifest(manifest)
    }
    fn append_decision(&self, record: &DecisionRecord) -> Result<(), StoreError> {
        self.inner.append_decision(record)
    }
    fn load_decisions(&self) -> Result<Vec<DecisionRecord>, StoreError> {
        self.check("decisions")?;
        self.inner.load_decisions()
    }
    fn append_transcript(
        &self,
        conversation: &ConversationId,
        record: &TranscriptRecord,
    ) -> Result<(), StoreError> {
        self.inner.append_transcript(conversation, record)
    }
    fn load_transcript(
        &self,
        conversation: &ConversationId,
    ) -> Result<Vec<TranscriptRecord>, StoreError> {
        self.check("transcript")?;
        self.inner.load_transcript(conversation)
    }
    fn latest_conversation(&self) -> Result<Option<ConversationId>, StoreError> {
        self.inner.latest_conversation()
    }
    fn list_conversations(&self) -> Result<Vec<ConversationId>, StoreError> {
        self.check("conversations")?;
        self.inner.list_conversations()
    }
    fn save_task(&self, record: &TaskRecord) -> Result<(), StoreError> {
        self.inner.save_task(record)
    }
    fn load_tasks(&self) -> Result<Vec<TaskRecord>, StoreError> {
        self.check("tasks")?;
        self.inner.load_tasks()
    }
    fn load_workspace(&self) -> Result<WorkspaceManifest, StoreError> {
        self.check("workspace")?;
        self.inner.load_workspace()
    }
    fn save_workspace(&self, workspace: &WorkspaceManifest) -> Result<(), StoreError> {
        self.inner.save_workspace(workspace)
    }
    fn load_specialists(&self) -> Result<Vec<ProjectSpecialist>, StoreError> {
        self.check("specialists")?;
        self.inner.load_specialists()
    }
    fn save_specialist(&self, specialist: &ProjectSpecialist) -> Result<(), StoreError> {
        self.inner.save_specialist(specialist)
    }
    fn remove_specialist(&self, id: &str) -> Result<(), StoreError> {
        self.inner.remove_specialist(id)
    }
    fn load_hookups(&self) -> Result<Vec<crate::hookup::Hookup>, StoreError> {
        self.inner.load_hookups()
    }
    fn save_hookup(&self, hookup: &crate::hookup::Hookup) -> Result<(), StoreError> {
        self.inner.save_hookup(hookup)
    }
    fn load_agent_manifest(&self, id: &str) -> Result<Option<String>, StoreError> {
        self.inner.load_agent_manifest(id)
    }
    fn save_agent_manifest(&self, id: &str, manifest: &str) -> Result<(), StoreError> {
        self.inner.save_agent_manifest(id, manifest)
    }
    fn load_old_agents(&self) -> Result<Vec<ProjectSpecialist>, StoreError> {
        self.inner.load_old_agents()
    }
    fn keep_old_agent(&self, specialist: &ProjectSpecialist) -> Result<(), StoreError> {
        self.inner.keep_old_agent(specialist)
    }
    fn remove_old_agent(&self, id: &str) -> Result<(), StoreError> {
        self.inner.remove_old_agent(id)
    }
    fn load_creation(&self) -> Result<Option<CreationRecord>, StoreError> {
        self.inner.load_creation()
    }
    fn save_creation(&self, record: &CreationRecord) -> Result<(), StoreError> {
        self.inner.save_creation(record)
    }
    fn load_jobs(&self) -> Result<Option<crate::jobs::Jobs>, StoreError> {
        self.inner.load_jobs()
    }
    fn save_jobs(&self, jobs: &crate::jobs::Jobs) -> Result<(), StoreError> {
        self.inner.save_jobs(jobs)
    }
    fn load_reads(&self) -> Result<polywright_context::bound::reads::CodeReads, StoreError> {
        self.inner.load_reads()
    }
    fn save_reads(
        &self,
        reads: &polywright_context::bound::reads::CodeReads,
    ) -> Result<(), StoreError> {
        self.inner.save_reads(reads)
    }
}

#[test]
fn reading_everything_as_items_stops_at_what_could_not_be_read() {
    for fails in [
        "workspace",
        "specialists",
        "tasks",
        "decisions",
        "conversations",
        "transcript",
    ] {
        let store = Failing {
            inner: MemoryStateStore::default(),
            fails,
        };
        let conversation = ConversationId("conv_1".to_string());
        store.append_transcript(&conversation, &message(1)).unwrap();
        let error = all(&store, &MimeRegistry::builtin()).unwrap_err();
        assert_eq!(
            error.to_string(),
            StoreError::NotInitialized.to_string(),
            "{fails}"
        );
    }
}

#[test]
fn with_core_reads_projected_kinds_and_forwards_the_rest() {
    use polywright_context::testing::Seed;

    let temp = TempProject::new();
    let fs = FsStateStore::new(temp.path());
    fs.init(&ProjectManifest::named("x")).unwrap();
    fs.save_task(&task("task_1")).unwrap();
    let store: Arc<dyn StateStore> = Arc::new(fs);
    let core = WithCore::new(Arc::clone(&store), MimeRegistry::builtin());
    let task_kind = KindId::new(kind::TASK).unwrap();
    let tasks = core.load_items(&task_kind).unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].fields["title"], "Task task_1");
    let key = ItemKey::parse("task/task_1").unwrap();
    assert_eq!(core.load_item(&key).unwrap().unwrap().id.0, "task_1");
    let missing = ItemKey::parse("task/task_2").unwrap();
    assert!(core.load_item(&missing).unwrap().is_none());
    // A task can be shown, not written or removed.
    let refused = core.save_item(&tasks[0]).unwrap_err().to_string();
    assert!(
        refused.contains("PolyWright keeps each task itself"),
        "{refused}"
    );
    assert!(core.remove_item(&key).is_err());
    // Any other kind is the store's own.
    let note = KindDef::new(KindId::new("note").unwrap(), "Note");
    core.save_kind(&note).unwrap();
    assert_eq!(core.load_kinds().unwrap().len(), 1);
    let mut record = ItemRecord::new(note.id.clone(), crate::ItemId("one".to_owned()));
    record.fields.insert("title".to_owned(), json!("One"));
    core.save_item(&record).unwrap();
    assert_eq!(core.load_items(&note.id).unwrap().len(), 1);
    assert!(core.load_item(&record.key()).unwrap().is_some());
    // Listing everything is the store's own: nothing projected.
    assert_eq!(core.load_all_items().unwrap().len(), 1);
    core.remove_item(&record.key()).unwrap();
    assert!(core.load_item(&record.key()).unwrap().is_none());
    core.remove_kind(&note.id).unwrap();
    assert!(core.load_kinds().unwrap().is_empty());
    let bytes = b"blob";
    let sha = sha256_hex(bytes);
    core.put_blob(&sha, bytes).unwrap();
    assert_eq!(core.load_blob(&sha).unwrap().unwrap(), bytes);
    let mut rows = toml::Table::new();
    rows.insert("x".to_owned(), toml::Value::Integer(1));
    core.save_mime_rows(&rows).unwrap();
    assert_eq!(core.load_mime_rows().unwrap(), rows);
    assert_eq!(core.project_root(), store.project_root());
    // A projected kind that cannot be read is an error.
    let failing: Arc<dyn StateStore> = Arc::new(Failing {
        inner: MemoryStateStore::default(),
        fails: "tasks",
    });
    let core = WithCore::new(failing, MimeRegistry::builtin());
    assert!(core.load_items(&task_kind).is_err());
    assert!(core.load_item(&key).is_err());
}

#[test]
fn listing_core_lists_the_projected_items_after_the_stores_own() {
    let temp = TempProject::new();
    let fs = FsStateStore::new(temp.path());
    fs.init(&ProjectManifest::named("x")).unwrap();
    fs.save_task(&task("task_1")).unwrap();
    let store: Arc<dyn StateStore> = Arc::new(fs);
    let core = WithCore::new(Arc::clone(&store), MimeRegistry::builtin()).listing_core();
    let keys: Vec<String> = core
        .load_all_items()
        .unwrap()
        .iter()
        .map(|item| item.key().to_string())
        .collect();
    assert_eq!(keys, ["task/task_1"]);
    // A projected kind that cannot be read fails the listing.
    let failing: Arc<dyn StateStore> = Arc::new(Failing {
        inner: MemoryStateStore::default(),
        fails: "tasks",
    });
    let core = WithCore::new(failing, MimeRegistry::builtin()).listing_core();
    assert!(core.load_all_items().is_err());
    // So does the store's own.
    let failing: Arc<dyn StateStore> = Arc::new(Failing {
        inner: MemoryStateStore::default(),
        fails: "items",
    });
    let core = WithCore::new(failing, MimeRegistry::builtin()).listing_core();
    assert!(core.load_all_items().is_err());
}

#[test]
fn with_core_reads_the_projects_files_as_file_items() {
    use polywright_context::testing::Seed;

    let temp = TempProject::new();
    let fs = FsStateStore::new(temp.path());
    fs.init(&ProjectManifest::named("x")).unwrap();
    std::fs::create_dir_all(temp.path().join("scripts")).unwrap();
    std::fs::write(temp.path().join("scripts/player.gd"), "extends Node\n").unwrap();
    std::fs::write(temp.path().join("Makefile"), "all:\n").unwrap();
    let store: Arc<dyn StateStore> = Arc::new(fs);
    let core = WithCore::new(Arc::clone(&store), MimeRegistry::builtin());
    let key = ItemKey::parse("file/scripts/player.gd").unwrap();
    let script = core.load_item(&key).unwrap().unwrap();
    assert_eq!(script.fields["text"], "extends Node\n");
    // A file whose path is a record id, with no record under it.
    let make = ItemKey::parse("file/Makefile").unwrap();
    assert_eq!(
        core.load_item(&make).unwrap().unwrap().fields["text"],
        "all:\n"
    );
    // A record the store keeps under that id comes first. Through this
    // view, none is made over the file: it would hide it.
    let mut kept = ItemRecord::new(make.kind.clone(), make.id.clone());
    kept.fields.insert("title".to_owned(), json!("Kept"));
    let refused = core.save_item(&kept).unwrap_err().to_string();
    assert!(
        refused.contains("is the project file Makefile"),
        "{refused}"
    );
    store.save_item(&kept).unwrap();
    // One the store keeps is written as any record.
    core.save_item(&kept).unwrap();
    // A file item that is no file is no record either.
    let gone = ItemRecord::new(make.kind.clone(), crate::ItemId("gone".to_owned()));
    core.save_item(&gone).unwrap();
    store.remove_item(&gone.key()).unwrap();
    assert_eq!(
        core.load_item(&make).unwrap().unwrap().fields["title"],
        "Kept"
    );
    let file_kind = KindId::new(kind::FILE).unwrap();
    let keys: Vec<String> = core
        .load_items(&file_kind)
        .unwrap()
        .iter()
        .map(|item| item.key().to_string())
        .collect();
    assert_eq!(
        keys,
        ["file/Makefile", "file/Makefile", "file/scripts/player.gd"]
    );
    assert!(
        core.load_item(&ItemKey::parse("file/gone.gd").unwrap())
            .unwrap()
            .is_none()
    );
    // Listed with the projected items, never on their own.
    assert_eq!(core.load_all_items().unwrap().len(), 1);
    let listing = WithCore::new(Arc::clone(&store), MimeRegistry::builtin()).listing_core();
    assert_eq!(listing.load_all_items().unwrap().len(), 3);
    // A store whose records can't be read fails a file kept as a record,
    // and the listing.
    let failing: Arc<dyn StateStore> = Arc::new(Failing {
        inner: MemoryStateStore::default(),
        fails: "item",
    });
    let core = WithCore::new(failing, MimeRegistry::builtin());
    assert!(core.load_item(&make).is_err());
    assert!(core.save_item(&kept).is_err());
    assert!(core.load_items(&file_kind).is_err());
    // A store not on disk has no files.
    let memory: Arc<dyn StateStore> = Arc::new(MemoryStateStore::default());
    let core = WithCore::new(memory, MimeRegistry::builtin());
    assert!(core.load_item(&key).unwrap().is_none());
    assert!(core.load_items(&file_kind).unwrap().is_empty());
}
