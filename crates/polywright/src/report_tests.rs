//! Tests for listing and building bug reports, from temporary folders and a
//! scripted `lev rage`.

use std::io::Write as _;

use polywright_core::conversation::{ConversationKind, CreatorMode, Message, MessageContent, Role};

use polywright_core::manifest::ProjectManifest;
use polywright_core::store::{FsStateStore, TranscriptRecord};
use polywright_core::task::{TaskDisposition, TaskRecord, TaskStatus};
use polywright_core::{ConversationId, MessageId, TaskId};
use zip::write::SimpleFileOptions;

use super::*;
use crate::crash::{CrashFacts, Recorder};

/// The time every test runs at: 2027-01-15 08:00 UTC.
pub(crate) fn stamp() -> Timestamp {
    Timestamp::from_unix(1_800_000_000, 0).unwrap()
}

/// A line of the log `days` and `hours` before [`stamp`].
fn logged(days: i64, text: &str) -> String {
    let at = stamp() - Duration::days(days) - Duration::minutes(5);
    // The shape the log's lines start with: microseconds and a `Z`.
    let at = clock::date_time(at.utc()).replacen(' ', "T", 1);
    format!("{at}.000000Z  {text}")
}

pub(crate) fn system() -> SystemFacts {
    SystemFacts {
        version: "0.1.0".to_string(),
        build: build_label(None),
        os: "macos",
        arch: "aarch64",
        sandbox: true,
    }
}

/// `lev rage` as a test wants it: a bundle with a secret, the home folder
/// and a binary file; a run that does not exist; or a bundle that is not a
/// zip.
fn rage(home: PathBuf) -> Arc<RageRunner> {
    Arc::new(move |which: &Rage, out: &Path| {
        if *which == Rage::Run("run_missing".to_string()) {
            return Err("no run starts with run_missing".to_string());
        }
        if *which == Rage::Run("run_garbage".to_string()) {
            fs::write(out, "not a zip").unwrap();
            return Ok(());
        }
        let mut zip = zip::ZipWriter::new(fs::File::create(out).unwrap());
        let options = SimpleFileOptions::default();
        zip.start_file("leviath-rage-1/README.md", options).unwrap();
        let readme = format!("api_key = \"abcdef123\"\nhome {}/x\n", home.display());
        zip.write_all(readme.as_bytes()).unwrap();
        zip.start_file("leviath-rage-1/blob.bin", options).unwrap();
        zip.write_all(&[0xff, 0xfe, 0x00]).unwrap();
        zip.finish().unwrap();
        Ok(())
    })
}

/// Parts that find nothing anywhere: no log, no settings, nowhere to save.
pub(crate) fn idle() -> ReportParts {
    ReportParts {
        log_file: None,
        settings_file: None,
        out_dir: None,
        home: None,
        store: Arc::new(|root: &Path| Arc::new(FsStateStore::new(root)) as Arc<dyn StateStore>),
        rage: Arc::new(|_: &Rage, _: &Path| Err("not here".to_string())),
        now: stamp,
        system: system(),
        keys: Arc::new(Vec::new),
    }
}

/// A machine under `base`, its home: a log with old and new lines, a
/// previous log, a crash report, settings, and a Downloads folder.
pub(crate) fn machine(base: &Path) -> ReportParts {
    let logs = base.join("logs");
    fs::create_dir_all(&logs).unwrap();
    let log = [
        logged(5, " INFO polywright: too old to include"),
        logged(1, " INFO polywright: opened /x"),
        "  a continuation of the line before".to_string(),
        logged(0, " WARN polywright: OPENAI_API_KEY=abc123 was refused"),
        format!(
            "{}  ERROR polywright: at {}/p",
            logged(0, ""),
            base.display()
        ),
    ]
    .join("\n");
    fs::write(logs.join("polywright.log"), log).unwrap();
    fs::write(
        logs.join("polywright.1.log"),
        logged(2, " INFO polywright: earlier"),
    )
    .unwrap();
    let recorder = Recorder {
        dir: crash::crashes_dir(&logs.join("polywright.log")),
        log_file: None,
        facts: CrashFacts {
            version: "0.1.0".to_string(),
            os: "macos aarch64".to_string(),
            home: None,
        },
        session: None,
        now: stamp,
        flush: || {},
        keys: crash::Keys::default(),
    };
    let report = recorder.panic_report(
        "index out of bounds\nsecond line",
        Some("main".to_string()),
        Some("src/app.rs:3:4".to_string()),
        "",
    );
    recorder.write(&report).unwrap();
    let settings = base.join("settings.toml");
    fs::write(&settings, "model = \"m\"\nsome_token = \"tok-123456\"\n").unwrap();
    ReportParts {
        log_file: Some(logs.join("polywright.log")),
        settings_file: Some(settings),
        out_dir: Some(base.join("Downloads")),
        home: Some(base.to_path_buf()),
        rage: rage(base.to_path_buf()),
        ..idle()
    }
}

fn record(id: &str, run: Option<&str>, minutes: i64) -> TaskRecord {
    TaskRecord {
        id: TaskId(id.to_string()),
        conversation: None,
        specialist: "coder".to_string(),
        title: format!("Task {id}"),
        instructions: "Add a button".to_string(),
        constraints: Vec::new(),
        workdir: PathBuf::from("/work"),
        branch: None,
        base: None,
        created_at: stamp() + Duration::minutes(minutes),
        status: TaskStatus::Succeeded,
        run_id: run.map(str::to_string),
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

fn said(role: Role, text: &str) -> TranscriptRecord {
    TranscriptRecord::Message {
        message: Message {
            id: MessageId(format!("msg_{}", text.len())),
            role,
            author: None,
            panel: None,
            attachments: Vec::new(),
            file: None,
            at: stamp(),
            content: MessageContent::Text {
                text: text.to_string(),
            },
        },
    }
}

/// A project under `base` with configuration, three tasks (two ran) and
/// three conversations.
pub(crate) fn project(base: &Path) -> PathBuf {
    let root = base.join("project");
    fs::create_dir_all(&root).unwrap();
    let store = FsStateStore::new(&root);
    store.init(&ProjectManifest::named("Northstar")).unwrap();
    for (id, run, at) in [
        ("t1", Some("run_1"), 1),
        ("t2", None, 2),
        ("t3", Some("run_3"), 3),
    ] {
        store.save_task(&record(id, run, at)).unwrap();
    }
    let agent = TranscriptRecord::opened(ConversationKind::ProjectAgent);
    let conversations = [
        (
            "conv_a",
            vec![
                agent.clone(),
                said(Role::Agent, "Hi"),
                said(
                    Role::User,
                    "Ship the login page with my password hunter2 please",
                ),
            ],
        ),
        (
            "conv_b",
            vec![TranscriptRecord::opened(ConversationKind::Creator(
                CreatorMode::NewProject,
            ))],
        ),
        ("conv_c", vec![agent, said(Role::User, "   ")]),
    ];
    for (id, records) in conversations {
        for record in records {
            store
                .append_transcript(&ConversationId(id.to_string()), &record)
                .unwrap();
        }
    }
    root
}

fn kinds(items: &[BundleItem]) -> Vec<BundleItemKind> {
    items.iter().map(|item| item.kind.clone()).collect()
}

fn unzip(path: &Path) -> Vec<(String, String)> {
    archive::read(path)
        .unwrap()
        .into_iter()
        .map(|(name, bytes)| (name, String::from_utf8_lossy(&bytes).into_owned()))
        .collect()
}

fn file<'a>(files: &'a [(String, String)], name: &str) -> &'a str {
    files
        .iter()
        .find(|(path, _)| path == name)
        .map(|(_, text)| text.as_str())
        .unwrap_or_else(|| {
            panic!(
                "{name} is not in {:?}",
                files.iter().map(|f| &f.0).collect::<Vec<_>>()
            )
        })
}

#[test]
fn without_a_project_the_list_is_the_machines_own() {
    let temp = tempfile::tempdir().unwrap();
    let parts = machine(temp.path());
    let items = list_items(&parts, None);
    let crash = crash::list(&parts.crashes_dir().unwrap())[0].id.clone();
    assert_eq!(
        kinds(&items),
        [
            BundleItemKind::SystemInfo,
            BundleItemKind::AppLogs,
            BundleItemKind::CrashReport(crash),
            BundleItemKind::Settings,
            BundleItemKind::LeviathDiagnostics,
        ]
    );
    let on: Vec<bool> = items.iter().map(|item| item.selected_by_default).collect();
    assert_eq!(on, [true, true, true, true, false]);
    assert!(items.iter().all(|item| !item.sensitive));
    assert_eq!(items[0].label, "System info");
    assert!(items[1].size_bytes.unwrap() > 0);
    assert_eq!(items[2].label, "Crash report");
    assert!(
        items[2].detail.ends_with("— index out of bounds"),
        "{}",
        items[2].detail
    );
    assert_eq!(
        items[4].size_bytes, None,
        "known only once the task runner answers"
    );
}

#[test]
fn what_cannot_be_gathered_is_listed_off_with_why() {
    let items = list_items(&idle(), None);
    assert_eq!(
        kinds(&items),
        [
            BundleItemKind::SystemInfo,
            BundleItemKind::AppLogs,
            BundleItemKind::Settings,
            BundleItemKind::LeviathDiagnostics,
        ]
    );
    assert_eq!(items[1].detail, "PolyWright keeps no log here.");
    assert!(!items[1].selected_by_default);
    assert_eq!(items[1].size_bytes, Some(0));
    assert_eq!(
        items[2].detail,
        "There are no saved settings yet; PolyWright is using its defaults."
    );
}

#[test]
fn a_projects_list_adds_its_configuration_runs_and_conversations() {
    let temp = tempfile::tempdir().unwrap();
    let parts = machine(temp.path());
    let root = project(temp.path());
    let items = list_items(&parts, Some(&root));
    let names: Vec<&str> = items.iter().map(|item| item.label.as_str()).collect();
    assert_eq!(
        names[3..],
        [
            "PolyWright settings",
            "This project’s PolyWright configuration",
            "Task runner diagnostics",
            "Task t3",
            "Task t1",
            "Conversation with the Project Agent",
            "Project Creator interview",
            "“Ship the login page with my password hunter2 please”",
        ]
    );
    let runs: Vec<&BundleItem> = items.iter().filter(|i| i.kind.is_sensitive()).collect();
    assert!(
        runs.iter()
            .all(|item| item.sensitive && !item.selected_by_default)
    );
    assert_eq!(
        items[6].kind,
        BundleItemKind::Run {
            run: "run_3".to_string(),
            task: Some(TaskId("t3".to_string())),
            title: "Task t3".to_string(),
        }
    );
    assert_eq!(items[6].detail, "Contains the agent’s work and messages.");
    assert!(items[10].size_bytes.unwrap() > 0);
    assert_eq!(
        items[10].detail,
        "Includes what you and the Project Agent wrote."
    );
    assert!(
        !items[4].selected_by_default,
        "the project's configuration is off"
    );
}

#[test]
fn a_long_first_message_is_cut_short() {
    let long = "word ".repeat(30);
    let records = [said(Role::User, &long)];
    let title = conversation_title(&records, MAX_TITLE);
    assert!(title.ends_with("…”"), "{title}");
    assert!(title.chars().count() <= MAX_TITLE + 3);
    assert_eq!(cut("short", 9), "short");
    assert_eq!(capitalized(""), ".");
}

#[test]
fn a_report_holds_what_was_chosen_redacted_and_says_what_was_left_out() {
    let temp = tempfile::tempdir().unwrap();
    let parts = machine(temp.path());
    let root = project(temp.path());
    let items = list_items(&parts, Some(&root));
    let mut chosen: Vec<BundleItemKind> = items
        .iter()
        .filter(|item| item.selected_by_default)
        .map(|item| item.kind.clone())
        .collect();
    chosen.extend([
        BundleItemKind::ProjectConfig,
        BundleItemKind::LeviathDiagnostics,
        items[6].kind.clone(),
        items[10].kind.clone(),
        BundleItemKind::SystemInfo,
    ]);
    let request = BundleRequest {
        project: Some(root.clone()),
        items: chosen,
        title: "Login crashes".to_string(),
        description: "It crashed when I signed in.".to_string(),
        display_scale: Some("2".to_string()),
    };
    let result = build(&parts, &request).unwrap();
    assert_eq!(
        result.path,
        temp.path()
            .join("Downloads/polywright-report-20270115-080000.zip")
    );
    let files = unzip(&result.path);
    let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names[0], "README.md");
    assert!(names.contains(&"system.md"));
    assert!(names.contains(&"logs/polywright.log"));
    assert!(names.contains(&"logs/polywright.1.log"));
    assert!(names.contains(&"settings/settings.toml"));
    assert!(names.contains(&"project/project.toml"));
    assert!(names.contains(&"leviath/setup/README.md"));
    assert!(names.contains(&"leviath/run-run_3/blob.bin"));
    assert!(names.contains(&"conversations/conv_a.jsonl"));
    assert_eq!(names.iter().filter(|name| **name == "system.md").count(), 1);

    let log = file(&files, "logs/polywright.log");
    assert!(!log.contains("too old"), "{log}");
    assert!(log.contains("a continuation of the line before"));
    assert!(log.contains("OPENAI_API_KEY=[redacted]"));
    assert!(log.contains("ERROR polywright: at ~/p"), "{log}");
    assert!(file(&files, "settings/settings.toml").contains("some_token = \"[redacted]\""));
    assert!(file(&files, "leviath/setup/README.md").contains("api_key = \"[redacted]\"\nhome ~/x"));
    assert!(file(&files, "conversations/conv_a.jsonl").contains("password hunter2"));
    assert!(file(&files, "system.md").contains("- Display scale: 2"));

    let readme = file(&files, "README.md");
    assert!(readme.contains("**Login crashes**"));
    assert!(readme.contains("| `logs/polywright.log` | PolyWright logs |"));
    assert!(readme.contains("- 1 task run\n"), "{readme}");
    assert!(
        readme.contains("- 2 conversations with the Project Agent\n"),
        "{readme}"
    );
    assert!(
        !readme.contains("Project Creator interview"),
        "excluded ones are only counted"
    );

    assert!(result.included.contains(&"Task run: Task t3".to_string()));
    assert!(result.excluded.contains(&"1 task run".to_string()));
    let summary = &result.summary_markdown;
    assert!(summary.contains("It crashed when I signed in."));
    assert!(summary.contains("Attach `polywright-report-20270115-080000.zip`"));
    assert!(
        summary.contains("index out of bounds\nsecond line\nat src/app.rs:3:4"),
        "{summary}"
    );
    assert!(
        summary.contains("OPENAI_API_KEY=[redacted] was refused"),
        "{summary}"
    );

    // The next report that second gets a name of its own.
    let again = build(&parts, &request).unwrap();
    assert_eq!(
        again.path.file_name().unwrap(),
        "polywright-report-20270115-080000-2.zip"
    );
}

#[test]
fn parts_that_cannot_be_gathered_are_left_out_with_why() {
    let temp = tempfile::tempdir().unwrap();
    let parts = ReportParts {
        out_dir: Some(temp.path().join("out")),
        ..idle()
    };
    let bare = temp.path().join("bare");
    fs::create_dir_all(&bare).unwrap();
    let conversation = BundleItemKind::Conversation {
        id: ConversationId("conv_x".to_string()),
        title: "x".to_string(),
    };
    let run = |id: &str| BundleItemKind::Run {
        run: id.to_string(),
        task: None,
        title: id.to_string(),
    };
    let request = BundleRequest {
        project: Some(bare),
        items: vec![
            BundleItemKind::AppLogs,
            BundleItemKind::CrashReport("../escape".to_string()),
            BundleItemKind::Settings,
            BundleItemKind::ProjectConfig,
            BundleItemKind::LeviathDiagnostics,
            run("run_missing"),
            conversation.clone(),
        ],
        title: String::new(),
        description: String::new(),
        display_scale: None,
    };
    let result = build(&parts, &request).unwrap();
    assert!(result.included.is_empty());
    let why: Vec<&str> = result.excluded.iter().map(String::as_str).collect();
    assert_eq!(
        why,
        [
            "PolyWright logs — couldn’t include it: PolyWright keeps no log here",
            "Crash report from ../escape — couldn’t include it: it’s no longer there",
            "PolyWright settings — couldn’t include it: there are no saved settings yet; PolyWright is using its defaults",
            "This project’s PolyWright configuration — couldn’t include it: this project has no PolyWright configuration yet",
            "Task runner diagnostics — couldn’t include it: not here",
            "Task run: run_missing — couldn’t include it: not here",
            "Conversation: x — couldn’t include it: its transcript couldn’t be read",
            "System info",
        ]
    );
    let files = unzip(&result.path);
    assert!(file(&files, "README.md").contains(text::NOT_DESCRIBED));

    // No project: neither its configuration nor a conversation can come.
    let request = BundleRequest {
        project: None,
        items: vec![BundleItemKind::ProjectConfig, conversation],
        ..request
    };
    let result = build(&parts, &request).unwrap();
    assert!(result.excluded[0].ends_with("no project is open"));
    assert!(result.excluded[1].ends_with("no project is open"));
}

#[test]
fn a_task_runner_bundle_that_is_not_a_zip_is_left_out() {
    let temp = tempfile::tempdir().unwrap();
    let parts = machine(temp.path());
    let request = BundleRequest {
        project: None,
        items: vec![BundleItemKind::Run {
            run: "run_garbage".to_string(),
            task: None,
            title: "g".to_string(),
        }],
        title: String::new(),
        description: String::new(),
        display_scale: None,
    };
    let result = build(&parts, &request).unwrap();
    assert!(
        result.excluded[0]
            .starts_with("Task run: g — couldn’t include it: its bundle couldn’t be read"),
        "{:?}",
        result.excluded
    );
}

#[test]
fn a_report_needs_somewhere_to_go() {
    let request = BundleRequest {
        project: None,
        items: Vec::new(),
        title: String::new(),
        description: String::new(),
        display_scale: None,
    };
    assert_eq!(build(&idle(), &request), Err(NOWHERE_TO_SAVE.to_string()));
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("file"), "").unwrap();
    let parts = ReportParts {
        out_dir: Some(temp.path().join("file/Downloads")),
        ..idle()
    };
    assert_eq!(build(&parts, &request), Err(NOT_WRITTEN.to_string()));
}

#[test]
fn a_projects_empty_configuration_is_said_so() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("p");
    fs::create_dir_all(root.join(MARKER_DIR)).unwrap();
    let items = list_items(&idle(), Some(&root));
    let config = items
        .iter()
        .find(|item| item.kind == BundleItemKind::ProjectConfig)
        .unwrap();
    assert_eq!(
        config.detail,
        "This project has no PolyWright configuration yet."
    );
}

#[test]
fn only_lines_since_the_cutoff_are_kept() {
    let since = stamp() - Duration::days(LOG_DAYS);
    let log = format!(
        "untimed start\n{}\nafter old\n{}\nafter new\n",
        logged(4, "old"),
        logged(1, "new")
    );
    assert_eq!(
        recent_lines(&log, since),
        format!("{}\nafter new\n", logged(1, "new"))
    );
}

#[test]
fn labels_name_each_part() {
    assert_eq!(label(&BundleItemKind::Settings), "PolyWright settings");
    assert_eq!(
        label(&BundleItemKind::CrashReport("c1".to_string())),
        "Crash report from c1"
    );
    assert_eq!(
        label(&BundleItemKind::CrashReport(
            "20270115T080000.123Z-2".to_string()
        )),
        "Crash report from Jan 15, 08:00 UTC"
    );
}

#[test]
fn a_profiles_parts_are_its_own_folders() {
    let base = PathBuf::from("/base");
    let dirs = polywright_core::profile::BaseDirs {
        home: Some(base.join("home")),
        data: Some(base.join("data")),
        downloads: Some(base.join("Downloads")),
        ..Default::default()
    };
    let profile = Profile::sandbox(dirs).unwrap();
    let parts = ReportParts::for_profile(&profile, Some("a3f70eb81"), idle().rage, idle().keys);
    let root = base.join("data/dev.polywright.app/profiles/sandbox");
    assert_eq!(parts.log_file, Some(root.join("logs/polywright.log")));
    assert_eq!(parts.crashes_dir(), Some(root.join("logs/crashes")));
    assert_eq!(parts.settings_file, Some(root.join("config/settings.toml")));
    assert_eq!(parts.out_dir, Some(base.join("Downloads")));
    assert_eq!(parts.home, Some(base.join("home")));
    assert!(parts.system.sandbox);
    assert_eq!(parts.system.build, "a3f70eb");
    assert_eq!(parts.system.version, env!("CARGO_PKG_VERSION"));
    assert!((parts.now)() > stamp() - Duration::days(365 * 10));
    let temp = tempfile::tempdir().unwrap();
    let store = (parts.store)(temp.path());
    assert!(!store.exists());

    let facts = parts.system.crash_facts(Some(base.join("home")));
    assert_eq!(
        facts.version,
        format!("{} (a3f70eb)", env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(
        facts.os,
        format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)
    );
}

#[test]
fn a_log_with_nothing_recent_is_left_out_and_one_log_is_enough() {
    let temp = tempfile::tempdir().unwrap();
    let logs = temp.path().join("logs");
    fs::create_dir_all(&logs).unwrap();
    let log = logs.join("polywright.log");
    fs::write(&log, logged(9, " INFO polywright: long ago")).unwrap();
    let parts = ReportParts {
        log_file: Some(log.clone()),
        ..idle()
    };
    let items = list_items(&parts, None);
    assert_eq!(items[1].detail, "Nothing was logged in the last 3 days.");
    fs::write(&log, logged(0, " INFO polywright: just now")).unwrap();
    let redactor = Redactor::default();
    let entries = gather(&parts, None, None, &redactor, &BundleItemKind::AppLogs).unwrap();
    let names: Vec<&str> = entries.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["logs/polywright.log"]);
}

#[test]
fn what_was_left_out_is_counted_by_kind() {
    let temp = tempfile::tempdir().unwrap();
    let parts = machine(temp.path());
    let root = project(temp.path());
    let items = list_items(&parts, Some(&root));
    let conversations: Vec<BundleItemKind> = items
        .iter()
        .filter(|item| item.kind.is_conversation())
        .map(|item| item.kind.clone())
        .collect();
    let request = BundleRequest {
        project: Some(root),
        items: conversations[..2].to_vec(),
        title: String::new(),
        description: String::new(),
        display_scale: None,
    };
    let result = build(&parts, &request).unwrap();
    assert!(result.excluded.contains(&"2 task runs".to_string()));
    assert!(
        result
            .excluded
            .contains(&"1 conversation with the Project Agent".to_string())
    );
}

/// A made-up Meta key, of no shape the redactor knows on its own.
const FAKE_KEY: &str = "MUSE-fake-7f3a9c2e1b";

#[test]
fn the_stored_keys_are_whichever_the_credentials_hold() {
    use polywright_backend::CredentialProvider;
    use polywright_backend::fake::FakeCredentials;
    let credentials = FakeCredentials::new(None);
    assert!(stored_keys(&credentials).is_empty());
    for provider in ["openrouter", "meta"] {
        credentials
            .store_for(provider, &Secret::new(format!("{FAKE_KEY}-{provider}")))
            .unwrap();
    }
    let keys = stored_keys(&credentials);
    let exposed: Vec<&str> = keys.iter().map(Secret::expose).collect();
    assert_eq!(
        exposed,
        [format!("{FAKE_KEY}-meta"), format!("{FAKE_KEY}-openrouter")],
        "every provider's, hidden ones included"
    );
}

#[test]
fn a_report_never_carries_the_stored_key() {
    let temp = tempfile::tempdir().unwrap();
    let logs = temp.path().join("logs");
    fs::create_dir_all(&logs).unwrap();
    let log = logs.join("polywright.log");
    fs::write(
        &log,
        logged(0, &format!(" INFO polywright: pasted {FAKE_KEY}")),
    )
    .unwrap();
    let out = temp.path().join("Downloads");
    fs::create_dir_all(&out).unwrap();
    let parts = ReportParts {
        log_file: Some(log),
        out_dir: Some(out),
        keys: Arc::new(|| vec![Secret::new(FAKE_KEY.to_string())]),
        ..idle()
    };
    let request = BundleRequest {
        project: None,
        items: vec![BundleItemKind::AppLogs],
        title: String::new(),
        description: format!("my key is {FAKE_KEY}"),
        display_scale: None,
    };
    let result = build(&parts, &request).unwrap();
    let files = unzip(&result.path);
    let logged = file(&files, "logs/polywright.log");
    assert!(logged.contains("polywright: pasted [redacted]"), "{logged}");
    for (name, text) in &files {
        assert!(!text.contains(FAKE_KEY), "{name}");
    }
    assert!(!result.summary_markdown.contains(FAKE_KEY));
}

#[test]
fn a_runs_folder_name_keeps_only_safe_characters() {
    let temp = tempfile::tempdir().unwrap();
    let parts = machine(temp.path());
    let redactor = Redactor::default();
    let run = BundleItemKind::Run {
        run: "run/../x".to_string(),
        task: None,
        title: "x".to_string(),
    };
    let entries = gather(&parts, None, None, &redactor, &run).unwrap();
    assert_eq!(entries[0].0, "leviath/run-run____x/README.md");
}
