//! Bug-report bundles: what a report can hold, and building one.
//!
//! [`list_items`] says what the user can put in a report, with sizes; the
//! launcher answers `LauncherCommand::ListBundleItems` with it. [`build`]
//! makes the zip from what they chose (`LauncherCommand::BuildBundle`):
//!
//! ```text
//! polywright-report-20261019-143012.zip
//!   README.md                 what is inside, what was left out, and why
//!   system.md                 version, build, OS, architecture, display scale
//!   logs/polywright.log       the last three days of the log (and .1.log)
//!   crashes/<id>.json         each chosen crash report
//!   settings/settings.toml    the user's settings
//!   project/project.toml      the project's configuration (and workspace.toml)
//!   leviath/setup/…           the task runner's own diagnostics (`lev rage`)
//!   leviath/run-<id>/…        a chosen task's run (`lev rage --run <id> --no-blobs`)
//!   conversations/<id>.jsonl  a conversation the user chose, one by one
//! ```
//!
//! Every text file passes through the [`Redactor`] first, and the home
//! folder is written as `~`. Keys live in the system's credential store;
//! they are read only to be replaced wherever they appear
//! ([`ReportParts::keys`]), and never written anywhere. Conversations are read from the project's
//! `.polywright/conversations` through its store, and only when chosen.
//! The zip goes to the user's Downloads folder, or PolyWright's data folder
//! when there is none. Every effect goes through [`ReportParts`], so tests
//! build reports from temporary folders and a scripted `lev`.

mod archive;
mod text;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use chrono::{DateTime, Duration, Local, Utc};
use polywright_backend::CredentialProvider;
use polywright_core::MARKER_DIR;
use polywright_core::Secret;
use polywright_core::conversation::{Message, MessageContent, Role};
use polywright_core::diagnostics::{
    BundleItem, BundleItemKind, BundleRequest, BundleResult, CrashReport, Redactor,
};
use polywright_core::profile::Profile;
use polywright_core::settings::CredentialSource;
use polywright_core::store::FsStateStore;
use polywright_core::store::{
    CONVERSATIONS_DIR, MANIFEST_FILE, StateStore, TranscriptRecord, WORKSPACE_FILE,
};
use polywright_leviath::Rage;

use crate::crash::{self, CrashFacts, KeyReader};
use crate::logging::{previous_log, profile_log_file};

pub use archive::Entry;
pub use text::{build_label, os_name};

/// Makes one of Leviath's `rage` bundles at the given path, or says why it
/// could not. A seam: the binary passes `polywright_leviath::rage_now` on
/// the profile's Leviath parts (so a sandbox's runs in its own home), and
/// tests a fake that writes a zip.
pub type RageRunner = dyn Fn(&Rage, &Path) -> Result<(), String> + Send + Sync;

/// Opens a project's store. The binary passes the file store.
pub type StoreMaker = dyn Fn(&Path) -> Arc<dyn StateStore> + Send + Sync;

/// What a report says about this build and machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemFacts {
    /// The version, such as `0.1.0`.
    pub version: String,
    /// The build: a commit's short hash, or `development build`.
    pub build: String,
    /// The operating system, as [`std::env::consts::OS`] names it.
    pub os: &'static str,
    /// The architecture, as [`std::env::consts::ARCH`] names it.
    pub arch: &'static str,
    /// Whether this is the sandbox.
    pub sandbox: bool,
}

/// Everything building a report needs from the outside world.
pub struct ReportParts {
    /// The profile's log file; crash reports sit beside it.
    pub log_file: Option<PathBuf>,
    /// The user's settings file.
    pub settings_file: Option<PathBuf>,
    /// Where reports are saved: the Downloads folder, or the data folder.
    pub out_dir: Option<PathBuf>,
    /// The home folder, written as `~`.
    pub home: Option<PathBuf>,
    /// Opens a project's store, for its tasks and conversations.
    pub store: Arc<StoreMaker>,
    /// Makes Leviath's own bundles.
    pub rage: Arc<RageRunner>,
    /// The time.
    pub now: fn() -> DateTime<Utc>,
    /// The build and machine.
    pub system: SystemFacts,
    /// Reads the keys a report replaces exactly, wherever they appear. It
    /// is called as a report is listed or built, on the launcher's thread.
    pub keys: Arc<KeyReader>,
}

/// Every Meta key `credentials` holds: PolyWright's own, and Leviath's it
/// shares, whichever are there. Only ever handed to a [`Redactor`], never
/// logged.
pub fn stored_keys(credentials: &dyn CredentialProvider) -> Vec<Secret> {
    [CredentialSource::PolyWright, CredentialSource::Leviath]
        .into_iter()
        .filter_map(|source| credentials.key(source).ok())
        .collect()
}

impl SystemFacts {
    /// This build on this machine, in `profile`, made from `commit` (the
    /// `POLYWRIGHT_COMMIT` the build was given, if any).
    pub fn this_build(profile: &Profile, commit: Option<&str>) -> Self {
        Self {
            version: env!("CARGO_PKG_VERSION").to_string(),
            build: build_label(commit),
            os: std::env::consts::OS,
            arch: std::env::consts::ARCH,
            sandbox: profile.as_sandbox().is_some(),
        }
    }

    /// What every crash report says about this build and machine, with the
    /// home folder to write as `~`.
    pub fn crash_facts(&self, home: Option<PathBuf>) -> CrashFacts {
        CrashFacts {
            version: format!("{} ({})", self.version, self.build),
            os: format!("{} {}", self.os, self.arch),
            home,
        }
    }
}

impl ReportParts {
    /// The parts for `profile` on this machine: its log, its settings, its
    /// reports folder, its home folder and its project stores, with `rage`
    /// for the task runner's bundles and `keys` for the keys every report
    /// replaces.
    pub fn for_profile(
        profile: &Profile,
        commit: Option<&str>,
        rage: Arc<RageRunner>,
        keys: Arc<KeyReader>,
    ) -> Self {
        Self {
            log_file: profile_log_file(profile, std::env::consts::OS),
            settings_file: profile.settings_path(),
            out_dir: profile.reports_dir(),
            home: profile.dirs().home.clone(),
            store: Arc::new(|root: &Path| Arc::new(FsStateStore::new(root)) as Arc<dyn StateStore>),
            rage,
            now: Utc::now,
            system: SystemFacts::this_build(profile, commit),
            keys,
        }
    }

    /// Where crash reports are, beside the log.
    pub fn crashes_dir(&self) -> Option<PathBuf> {
        self.log_file.as_deref().map(crash::crashes_dir)
    }

    fn redactor(&self) -> Redactor {
        let redactor = match &self.home {
            Some(home) => Redactor::with_home(home),
            None => Redactor::default(),
        };
        (self.keys)()
            .iter()
            .fold(redactor, |redactor, key| redactor.with_secret(key.expose()))
    }
}

/// How many days of the log a report holds.
pub const LOG_DAYS: i64 = 3;

/// How many of the newest crash reports a report offers.
pub const MAX_CRASHES: usize = 5;

/// How many of the newest tasks' runs a report offers.
pub const MAX_RUNS: usize = 10;

/// The most characters of a conversation's first message its item shows.
pub const MAX_TITLE: usize = 60;

/// Why a report could not be saved anywhere.
pub const NOWHERE_TO_SAVE: &str =
    "This computer has no Downloads folder PolyWright can use, so there’s nowhere to save it.";

/// Why a report could not be written.
pub const NOT_WRITTEN: &str =
    "PolyWright can’t write to your Downloads folder. Check that there’s space, then try again.";

/// When the crash report `id` was written, read from the id itself
/// (`20261019T143012.123Z`), such as "Oct 19, 14:30 UTC"; the id when it
/// is not a time.
fn crash_time(id: &str) -> String {
    let stamp = id.get(..20).unwrap_or(id);
    match chrono::NaiveDateTime::parse_from_str(stamp, "%Y%m%dT%H%M%S%.3fZ") {
        Ok(at) => at.format("%b %-d, %H:%M UTC").to_string(),
        Err(_) => id.to_string(),
    }
}

/// What a report's list says about each kind of item.
fn describe(kind: &BundleItemKind) -> (&'static str, &'static str) {
    match kind {
        BundleItemKind::SystemInfo => (
            "System info",
            "Version, build, operating system, architecture and display scale.",
        ),
        BundleItemKind::AppLogs => (
            "PolyWright logs",
            "What PolyWright recorded over the last 3 days, with keys removed.",
        ),
        BundleItemKind::CrashReport(_) => ("Crash report", ""),
        BundleItemKind::Settings => (
            "PolyWright settings",
            "Your preferences. Keys are never stored here, so none are included.",
        ),
        BundleItemKind::ProjectConfig => (
            "This project’s PolyWright configuration",
            "Its name, description, tools and panels.",
        ),
        BundleItemKind::LeviathDiagnostics => (
            "Task runner diagnostics",
            "How specialists are set up to run, with keys removed.",
        ),
        BundleItemKind::Run { .. } => ("Task run", "Contains the agent’s work and messages."),
        BundleItemKind::Conversation { .. } => (
            "Conversation",
            "Includes what you and the Project Agent wrote.",
        ),
    }
}

/// The label a report's index and summary use for `kind`.
pub fn label(kind: &BundleItemKind) -> String {
    match kind {
        BundleItemKind::CrashReport(id) => format!("Crash report from {}", crash_time(id)),
        BundleItemKind::Run { title, .. } => format!("Task run: {title}"),
        BundleItemKind::Conversation { title, .. } => format!("Conversation: {title}"),
        other => describe(other).0.to_string(),
    }
}

/// What a report can hold, in the order its list shows: the system info,
/// the logs, each recent crash report, the settings, then for a `project`
/// its configuration; the task runner's diagnostics; and for a project its
/// recent tasks' runs and its conversations.
pub fn list_items(parts: &ReportParts, project: Option<&Path>) -> Vec<BundleItem> {
    let redactor = parts.redactor();
    let mut kinds = vec![BundleItemKind::SystemInfo, BundleItemKind::AppLogs];
    let crashes = parts
        .crashes_dir()
        .map(|dir| crash::list(&dir))
        .unwrap_or_default();
    let mut details = Vec::new();
    for report in crashes.iter().take(MAX_CRASHES) {
        let when = report.at.with_timezone(&Local).format("%b %-d at %-H:%M");
        let message = report.message.lines().next().unwrap_or_default();
        let message = redactor.redact(&truncate(message, MAX_TITLE));
        details.push((report.id.clone(), format!("{when} — {message}")));
        kinds.push(BundleItemKind::CrashReport(report.id.clone()));
    }
    kinds.push(BundleItemKind::Settings);
    if project.is_some() {
        kinds.push(BundleItemKind::ProjectConfig);
    }
    kinds.push(BundleItemKind::LeviathDiagnostics);
    if let Some(project) = project {
        let store = (parts.store)(project);
        kinds.extend(runs(store.as_ref()));
        kinds.extend(conversations(store.as_ref()));
    }
    kinds
        .into_iter()
        .map(|kind| item(parts, project, &redactor, kind, &details))
        .collect()
}

/// The list's item for `kind`, with its size when it can be known without
/// the task runner.
fn item(
    parts: &ReportParts,
    project: Option<&Path>,
    redactor: &Redactor,
    kind: BundleItemKind,
    crash_details: &[(String, String)],
) -> BundleItem {
    let (label, detail) = describe(&kind);
    let gathered = match &kind {
        BundleItemKind::LeviathDiagnostics | BundleItemKind::Run { .. } => None,
        other => Some(gather(parts, project, None, redactor, other)),
    };
    let size_bytes = gathered.as_ref().map(|gathered| match gathered {
        Ok(entries) => entries.iter().map(|(_, bytes)| bytes.len() as u64).sum(),
        Err(_) => 0,
    });
    let label = match &kind {
        BundleItemKind::Run { title, .. } | BundleItemKind::Conversation { title, .. } => {
            title.clone()
        }
        _ => label.to_string(),
    };
    let detail = match (&kind, &gathered) {
        (BundleItemKind::CrashReport(id), _) => crash_details
            .iter()
            .find(|(crash, _)| crash == id)
            .map(|(_, detail)| detail.clone())
            .unwrap_or_default(),
        (_, Some(Err(why))) => capitalized(why),
        _ => detail.to_string(),
    };
    let available = !matches!(gathered, Some(Err(_)));
    BundleItem {
        sensitive: kind.is_sensitive(),
        selected_by_default: available && default_on(&kind),
        kind,
        label,
        detail,
        size_bytes,
    }
}

/// Whether the list starts with `kind` chosen.
fn default_on(kind: &BundleItemKind) -> bool {
    matches!(
        kind,
        BundleItemKind::SystemInfo
            | BundleItemKind::AppLogs
            | BundleItemKind::CrashReport(_)
            | BundleItemKind::Settings
    )
}

/// `text` with its first letter capitalized and a full stop, as a detail.
fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    let first = chars
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default();
    format!("{first}{}.", chars.as_str())
}

/// `text` cut to `max` characters, with an ellipsis when it was cut.
fn truncate(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((at, _)) => format!("{}…", text.get(..at).unwrap_or_default().trim_end()),
        None => text.to_string(),
    }
}

/// The newest tasks that ran on the task runner, newest first.
fn runs(store: &dyn StateStore) -> Vec<BundleItemKind> {
    let mut tasks = store.load_tasks().unwrap_or_default();
    tasks.reverse();
    tasks
        .into_iter()
        .filter_map(|task| {
            let run = task.run_id?;
            Some(BundleItemKind::Run {
                run,
                task: Some(task.id),
                title: task.title,
            })
        })
        .take(MAX_RUNS)
        .collect()
}

/// The project's conversations, newest first, each named by its first
/// message.
fn conversations(store: &dyn StateStore) -> Vec<BundleItemKind> {
    let mut ids = store.list_conversations().unwrap_or_default();
    ids.reverse();
    ids.into_iter()
        .map(|id| {
            let records = store.load_transcript(&id).unwrap_or_default();
            BundleItemKind::Conversation {
                title: conversation_title(&records),
                id,
            }
        })
        .collect()
}

/// A conversation's name: its first message from the user, cut short; or
/// what kind of conversation it is.
fn conversation_title(records: &[TranscriptRecord]) -> String {
    let first = records.iter().find_map(|record| match record {
        TranscriptRecord::Message {
            message:
                Message {
                    role: Role::User,
                    content: MessageContent::Text { text },
                    ..
                },
        } => text.lines().next().map(str::to_string),
        _ => None,
    });
    let creator = records
        .first()
        .and_then(TranscriptRecord::kind)
        .is_some_and(|kind| kind != polywright_core::conversation::ConversationKind::ProjectAgent);
    match first {
        Some(text) if !text.trim().is_empty() => format!("“{}”", truncate(text.trim(), MAX_TITLE)),
        _ if creator => "Project Creator interview".to_string(),
        _ => "Conversation with the Project Agent".to_string(),
    }
}

/// The files `kind` adds to a report, redacted, or why it adds none, in
/// words that finish "Couldn’t include it: …".
fn gather(
    parts: &ReportParts,
    project: Option<&Path>,
    display_scale: Option<&str>,
    redactor: &Redactor,
    kind: &BundleItemKind,
) -> Result<Vec<Entry>, String> {
    let text = |name: &str, body: &str| (name.to_string(), redactor.redact(body).into_bytes());
    match kind {
        BundleItemKind::SystemInfo => Ok(vec![text(
            "system.md",
            &text::system_info(&parts.system, display_scale),
        )]),
        BundleItemKind::AppLogs => {
            let since = (parts.now)() - Duration::days(LOG_DAYS);
            let log = parts
                .log_file
                .as_deref()
                .ok_or("PolyWright keeps no log here")?;
            let entries: Vec<Entry> = [previous_log(log), log.to_path_buf()]
                .iter()
                .filter_map(|path| {
                    let body = fs::read_to_string(path).ok()?;
                    let recent = recent_lines(&body, since);
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    (!recent.is_empty()).then(|| text(&format!("logs/{name}"), &recent))
                })
                .collect();
            match entries.is_empty() {
                true => Err("nothing was logged in the last 3 days".to_string()),
                false => Ok(entries),
            }
        }
        BundleItemKind::CrashReport(id) => {
            let dir = parts.crashes_dir().filter(|_| crash::is_report_id(id));
            let body = dir
                .and_then(|dir| fs::read_to_string(dir.join(format!("{id}.json"))).ok())
                .ok_or("it’s no longer there")?;
            Ok(vec![text(&format!("crashes/{id}.json"), &body)])
        }
        BundleItemKind::Settings => {
            let body = parts
                .settings_file
                .as_deref()
                .and_then(|path| fs::read_to_string(path).ok())
                .ok_or("there are no saved settings yet; PolyWright is using its defaults")?;
            Ok(vec![text("settings/settings.toml", &body)])
        }
        BundleItemKind::ProjectConfig => {
            let state = project
                .map(|project| project.join(MARKER_DIR))
                .ok_or("no project is open")?;
            let entries: Vec<Entry> = [MANIFEST_FILE, WORKSPACE_FILE]
                .iter()
                .filter_map(|name| {
                    let body = fs::read_to_string(state.join(name)).ok()?;
                    Some(text(&format!("project/{name}"), &body))
                })
                .collect();
            match entries.is_empty() {
                true => Err("this project has no PolyWright configuration yet".to_string()),
                false => Ok(entries),
            }
        }
        BundleItemKind::LeviathDiagnostics => {
            leviath(parts, redactor, &Rage::Setup, "leviath/setup")
        }
        BundleItemKind::Run { run, .. } => {
            let folder = format!("leviath/run-{}", safe_name(run));
            leviath(parts, redactor, &Rage::Run(run.clone()), &folder)
        }
        BundleItemKind::Conversation { id, .. } => {
            let project = project.ok_or("no project is open")?;
            let records = (parts.store)(project)
                .load_transcript(id)
                .map_err(|_| "its transcript couldn’t be read".to_string())?;
            let lines: Vec<String> = records
                .iter()
                .map(|record| serde_json::to_string(record).expect("a record always serializes"))
                .collect();
            let name = format!("{CONVERSATIONS_DIR}/{}.jsonl", safe_name(&id.0));
            Ok(vec![text(&name, &(lines.join("\n") + "\n"))])
        }
    }
}

/// `name` with anything but letters, digits, `-` and `_` replaced, for a
/// file name in a report.
fn safe_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Numbers the scratch files Leviath's bundles are written to.
static SCRATCH: AtomicU64 = AtomicU64::new(0);

/// One of Leviath's bundles, unpacked under `folder` with every text file
/// redacted.
fn leviath(
    parts: &ReportParts,
    redactor: &Redactor,
    which: &Rage,
    folder: &str,
) -> Result<Vec<Entry>, String> {
    // Leviath writes its zip here, and it goes once it is read.
    let zip = std::env::temp_dir().join(format!(
        "polywright-rage-{}-{}.zip",
        std::process::id(),
        SCRATCH.fetch_add(1, Ordering::Relaxed)
    ));
    let unpacked = (parts.rage)(which, &zip).and_then(|()| {
        archive::read(&zip)
            .map(archive::without_top_folder)
            .map_err(|error| format!("its bundle couldn’t be read: {error}"))
    });
    let _ = fs::remove_file(&zip);
    let entries = unpacked?;
    Ok(entries
        .into_iter()
        .map(|(name, bytes)| {
            let bytes = match String::from_utf8(bytes) {
                Ok(text) => redactor.redact(&text).into_bytes(),
                Err(binary) => binary.into_bytes(),
            };
            (format!("{folder}/{name}"), bytes)
        })
        .collect())
}

/// The lines of `log` from `since` on. A line is dated by the timestamp it
/// starts with; one without (the rest of a multi-line message) goes with
/// the line before it.
pub fn recent_lines(log: &str, since: DateTime<Utc>) -> String {
    let mut keep = false;
    let mut out = String::new();
    for line in log.lines() {
        let stamp = line.split_whitespace().next().unwrap_or_default();
        if let Ok(at) = DateTime::parse_from_rfc3339(stamp) {
            keep = at >= since;
        }
        if keep {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// Build the report `request` asks for: a zip in the reports folder with an
/// index, and a summary for the issue. Fails, in plain words, only when
/// the zip cannot be saved; a part that cannot be gathered is left out and
/// the index says why.
pub fn build(parts: &ReportParts, request: &BundleRequest) -> Result<BundleResult, String> {
    let out_dir = parts.out_dir.as_deref().ok_or(NOWHERE_TO_SAVE)?;
    fs::create_dir_all(out_dir).map_err(|_| NOT_WRITTEN.to_string())?;
    let at = (parts.now)();
    let name = unique_name(
        out_dir,
        &format!("polywright-report-{}", at.format("%Y%m%d-%H%M%S")),
    );
    let path = out_dir.join(format!("{name}.zip"));
    let redactor = parts.redactor();
    let project = request.project.as_deref();
    let scale = request.display_scale.as_deref();

    let mut chosen: Vec<&BundleItemKind> = Vec::new();
    for kind in &request.items {
        if !chosen.contains(&kind) {
            chosen.push(kind);
        }
    }
    let mut files: Vec<Entry> = Vec::new();
    let mut rows = Vec::new();
    let mut included = Vec::new();
    let mut excluded = Vec::new();
    for kind in &chosen {
        match gather(parts, project, scale, &redactor, kind) {
            Ok(entries) => {
                let label = label(kind);
                rows.extend(entries.iter().map(|(path, _)| text::Row {
                    path: path.clone(),
                    what: label.clone(),
                }));
                included.push(label);
                files.extend(entries);
            }
            Err(why) => excluded.push(format!("{} — couldn’t include it: {why}", label(kind))),
        }
    }
    excluded.extend(left_out(parts, project, &chosen));

    let system = &parts.system;
    let index = text::Index {
        title: &request.title,
        description: &request.description,
        system,
        at,
        rows: &rows,
        included: &included,
        excluded: &excluded,
    };
    let readme = redactor.redact(&text::readme(&index));
    let mut entries = vec![("README.md".to_string(), readme.into_bytes())];
    let excerpts = text::Excerpts {
        file_name: &format!("{name}.zip"),
        crash: crash_excerpt(&files),
        warnings: files
            .iter()
            .filter(|(path, _)| path.starts_with("logs/"))
            .flat_map(|(_, bytes)| text::warnings(&String::from_utf8_lossy(bytes)))
            .collect(),
        display_scale: scale,
    };
    let summary_markdown = redactor.redact(&text::summary(&index, &excerpts));
    entries.extend(files);
    // The folder was just made, and the name is new in it.
    let written = archive::write(&path, &entries).ok();
    written
        .map(|()| {
            let file = path.display();
            tracing::info!(%file, "a bug report was created");
            BundleResult {
                path: path.clone(),
                summary_markdown,
                included,
                excluded,
            }
        })
        .ok_or(NOT_WRITTEN.to_string())
}

/// `base`, or `base-2`, `base-3`… when a report by that name is in `dir`.
fn unique_name(dir: &Path, base: &str) -> String {
    let mut name = base.to_string();
    let mut serial = 1;
    while dir.join(format!("{name}.zip")).exists() {
        serial += 1;
        name = format!("{base}-{serial}");
    }
    name
}

/// What was offered but not chosen: each item's label, and the runs and
/// conversations only as counts, so the index names none of them.
fn left_out(
    parts: &ReportParts,
    project: Option<&Path>,
    chosen: &[&BundleItemKind],
) -> Vec<String> {
    let offered = list_items(parts, project);
    let missing: Vec<&BundleItem> = offered
        .iter()
        .filter(|item| !chosen.contains(&&item.kind))
        .collect();
    let mut out: Vec<String> = missing
        .iter()
        .filter(|item| !item.kind.is_sensitive())
        .map(|item| label(&item.kind))
        .collect();
    let count = |conversation: bool| {
        missing
            .iter()
            .filter(|item| item.kind.is_sensitive() && item.kind.is_conversation() == conversation)
            .count()
    };
    match count(false) {
        0 => {}
        1 => out.push("1 task run".to_string()),
        runs => out.push(format!("{runs} task runs")),
    }
    match count(true) {
        0 => {}
        1 => out.push("1 conversation with the Project Agent".to_string()),
        conversations => out.push(format!(
            "{conversations} conversations with the Project Agent"
        )),
    }
    out
}

/// The newest included crash report's message and place, for the summary.
fn crash_excerpt(files: &[Entry]) -> Option<String> {
    let newest = files
        .iter()
        .filter(|(path, _)| path.starts_with("crashes/"))
        .filter_map(|(_, bytes)| serde_json::from_slice::<CrashReport>(bytes).ok())
        .max_by_key(|crash| crash.at)?;
    let place = newest
        .location
        .as_ref()
        .map(|location| format!("\nat {location}"))
        .unwrap_or_default();
    Some(format!("{}{place}", newest.message))
}

#[cfg(test)]
#[path = "report_tests.rs"]
pub(crate) mod tests;
