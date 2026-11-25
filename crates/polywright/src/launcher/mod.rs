//! The launcher service: everything a window does before it has a project.
//!
//! It runs on a background thread and answers the
//! [`LauncherCommand`]s the start page, the
//! menus and project windows send: it lists recent projects as cards, picks
//! folders, creates and opens projects, starts new PolyWright windows and shows
//! folders in the file manager. Every real effect goes through a seam passed in
//! [`LauncherParts`]: the recents and settings files, the folder picker, the
//! program spawner, the credential store and the task runner's check.
//! [`Launcher::handle`] is a plain function from a command to the events it
//! produces, so the whole service is tested without a thread.
//!
//! It also keeps what the user sets up once, before any project: the API
//! key, the task runner, the default autonomy level and first-run setup
//! (see the `user` module). A slow command, the task runner's check, runs on
//! a thread of its own so the commands behind it are not held up.
//!
//! Every refusal is one [`LauncherEvent::Refused`] in plain words. A folder
//! appears in a message only as its name, as the subject of the sentence
//! ("Couldn't open “todo-web” — the folder no longer exists."); the operating
//! system's own error text goes to the log, never the UI.

mod cards;
mod names;
mod system;
mod user;

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use polywright_backend::CredentialProvider;
use polywright_core::profile::Profile;

use crate::crash;
use crate::report::{self, ReportParts};
use polywright_core::provider_view::LeviathView;
use polywright_core::setup::BackendStatus;

use polywright_core::project::{Project, ProjectError};
use polywright_core::recents::{
    self, FileRecentsStore, MemoryRecentsStore, RecentEntry, RecentsStore,
};
use polywright_core::settings::{
    FileSettingsStore, MemorySettingsStore, SettingsStore, UserSettings,
};
use polywright_core::{
    LauncherCommand, LauncherEndpoint, LauncherEvent, LauncherSubject, PickPurpose, WindowRequest,
};

pub use cards::card_for;
pub use names::{MAX_NAME_CHARS, NameProblem, check_name};
pub use system::{
    Invocation, NEW_PROJECT_FLAG, Spawner, SystemSpawner, open_invocation, reveal_invocation,
    runs_when_opened, window_args,
};
#[cfg(test)]
pub(crate) use user::tests::FakeLeviath;
pub use user::{
    MIN_KEY_CHARS, NOT_READ, NOT_SAVED, ProviderSettings, TaskRunnerCheck, key_problem,
};

/// Shows the system's folder picker. A seam: the binary passes one backed by
/// the operating system's dialog, and tests pass a fake that answers at once.
/// It is called on the launcher's thread, never the UI's, and may block until
/// the user closes the dialog.
pub trait FolderPicker: Send + Sync {
    /// Ask the user for a folder. `title` says why, and `start` is where the
    /// dialog opens. `None` means the user cancelled.
    fn pick_folder(&self, title: &str, start: &Path) -> Option<PathBuf>;
}

/// Everything the launcher needs from the outside world.
pub struct LauncherParts {
    /// The recent projects.
    pub recents: Arc<dyn RecentsStore>,
    /// The user's settings, which hold the projects folder.
    pub settings: Arc<dyn SettingsStore>,
    /// The folder picker.
    pub picker: Arc<dyn FolderPicker>,
    /// Starts new windows and the file manager.
    pub spawner: Arc<dyn Spawner>,
    /// The PolyWright program itself, which new windows run.
    pub exe: PathBuf,
    /// The operating system, as [`std::env::consts::OS`] names it.
    pub os: &'static str,
    /// The time, for stamping a project as opened.
    pub now: fn() -> SystemTime,
    /// Where the model's API key is stored and found: the same store a
    /// project's service reads.
    pub credentials: Arc<dyn CredentialProvider>,
    /// Checks the task runner, without starting anything.
    pub task_runner: Arc<TaskRunnerCheck>,
    /// Leviath's own settings about providers: keys, sign-ins and the
    /// provider preference.
    pub providers: Arc<dyn ProviderSettings>,
    /// Where everything is kept: the default projects folder, and the
    /// sandbox new windows stay in.
    pub profile: Profile,
    /// What bug reports are built from, and where crash reports are.
    pub report: ReportParts,
}

/// The launcher: turns each command into the events it produces.
pub struct Launcher {
    parts: LauncherParts,
    /// What the task runner's last check said.
    task_runner: Mutex<BackendStatus>,
    /// What Leviath said about providers when it was last read.
    leviath: Mutex<LeviathView>,
}

impl Launcher {
    /// A launcher working with `parts`.
    pub fn new(parts: LauncherParts) -> Self {
        Self {
            parts,
            task_runner: Mutex::new(BackendStatus::Unknown),
            leviath: Mutex::new(LeviathView::default()),
        }
    }

    /// Do what `command` asks and return the events to send, in order.
    pub fn handle(&self, command: LauncherCommand) -> Vec<LauncherEvent> {
        gathered(|early| self.handle_with(command, early))
    }

    /// [`Launcher::handle`], sending what must reach the window before the
    /// command is done (a sign-in's page) to `early` as it happens.
    pub fn handle_with(
        &self,
        command: LauncherCommand,
        early: &dyn Fn(LauncherEvent),
    ) -> Vec<LauncherEvent> {
        match command {
            LauncherCommand::LoadRecents => {
                let entries = self.parts.recents.load();
                vec![recents_event(&entries), self.defaults_event()]
            }
            LauncherCommand::Touch(path) => {
                self.touch_path(&path);
                Vec::new()
            }
            LauncherCommand::Forget(path) => self.change_recents(|entries| without(entries, &path)),
            LauncherCommand::ClearRecents => self.change_recents(|_| Vec::new()),
            LauncherCommand::PickFolder(purpose) => vec![self.pick(purpose)],
            LauncherCommand::OpenProject(path) => vec![self.open(&path, false)],
            LauncherCommand::CreateProject { parent, name } => {
                vec![self.create(&parent, &name)]
            }
            LauncherCommand::OpenWindow(request) => self.open_window(request),
            LauncherCommand::Reveal(path) => self.reveal(&path),
            LauncherCommand::OpenFile(path) => self.open_file(&path),
            LauncherCommand::SetProjectsFolder(path) => vec![self.set_projects_folder(path)],
            LauncherCommand::LoadUserSetup => vec![self.user_setup()],
            LauncherCommand::CheckTaskRunner => self.check_task_runner(),
            LauncherCommand::CheckAgain => self.check_again(),
            LauncherCommand::SetAutonomy(level) => self.set_autonomy(level),
            LauncherCommand::SetRunWithoutAsking(on) => self.set_run_without_asking(on),
            LauncherCommand::SetOnboarding(version) => self.set_onboarding(version),
            LauncherCommand::StoreProviderKey { provider, key } => {
                self.store_provider_key(&provider, &key)
            }
            LauncherCommand::ForgetKey(provider) => self.forget_key(&provider),
            LauncherCommand::SetDefaultProvider(provider) => self.set_default_provider(&provider),
            LauncherCommand::SignIn(provider) => self.sign_in(&provider, early),
            LauncherCommand::SignOut(provider) => self.sign_out(&provider),
            LauncherCommand::LetSpecialistsUse(provider) => self.let_specialists_use(&provider),
            LauncherCommand::ListBundleItems { project } => {
                let items = report::list_items(&self.parts.report, project.as_deref());
                vec![LauncherEvent::BundleItems(items)]
            }
            LauncherCommand::BuildBundle(request) => {
                let built = report::build(&self.parts.report, &request);
                // What the bug filer will read from the zip, for the
                // dialog's preview of the exact issue.
                let files = built
                    .as_ref()
                    .ok()
                    .map(|result| LauncherEvent::BundleFiles {
                        path: result.path.clone(),
                        files: polywright_project_agent::read_bundle(&result.path)
                            .unwrap_or_default(),
                    });
                std::iter::once(LauncherEvent::BundleBuilt(built))
                    .chain(files)
                    .collect()
            }
            LauncherCommand::LoadCrashes => vec![LauncherEvent::Crashes(self.crashes())],
            LauncherCommand::DismissCrash(id) => {
                self.dismiss_crash(&id);
                Vec::new()
            }
        }
    }

    /// The settings, or the defaults when the file cannot be read.
    fn settings_or_default(&self) -> UserSettings {
        self.parts.settings.load().unwrap_or_else(|error| {
            tracing::warn!(%error, "the settings could not be read, so the defaults are used");
            UserSettings::default()
        })
    }

    /// Where new projects go: the user's choice, else the profile's default.
    fn projects_folder(&self) -> PathBuf {
        self.settings_or_default()
            .projects_folder_or(self.parts.profile.projects_folder())
    }

    /// The crash reports the user has not dismissed, newest first.
    fn crashes(&self) -> Vec<polywright_core::diagnostics::CrashReport> {
        self.parts
            .report
            .crashes_dir()
            .map(|dir| crash::undismissed(&dir))
            .unwrap_or_default()
    }

    /// Stop offering to report the crash `id` ([`ReportParts::dismiss_crash`]).
    fn dismiss_crash(&self, id: &str) {
        self.parts.report.dismiss_crash(id);
    }

    fn defaults_event(&self) -> LauncherEvent {
        LauncherEvent::Defaults {
            projects_folder: self.projects_folder(),
        }
    }

    /// Move `project` to the top of the recents. A failure is logged and
    /// otherwise ignored: the project opens either way.
    fn touch(&self, project: &Project) {
        if let Err(error) = recents::touch(&*self.parts.recents, project, (self.parts.now)()) {
            tracing::warn!(%error, "the recent projects could not be updated");
        }
    }

    fn touch_path(&self, path: &Path) {
        match Project::open(path) {
            Ok(project) => self.touch(&project),
            Err(error) => {
                tracing::warn!(%error, "a window opened a folder the launcher cannot open");
            }
        }
    }

    /// Save the recents as `change` rewrites them, and answer with the new list
    /// or with why it could not be saved.
    fn change_recents(
        &self,
        change: impl FnOnce(Vec<RecentEntry>) -> Vec<RecentEntry>,
    ) -> Vec<LauncherEvent> {
        let entries = change(self.parts.recents.load());
        match self.parts.recents.save(&entries) {
            Ok(()) => vec![recents_event(&entries)],
            Err(error) => {
                tracing::warn!(%error, "the recent projects could not be saved");
                vec![refused(
                    LauncherSubject::Recents,
                    "Couldn't update your recent projects.",
                )]
            }
        }
    }

    fn pick(&self, purpose: PickPurpose) -> LauncherEvent {
        let start = self.projects_folder();
        let path = self.parts.picker.pick_folder(pick_title(purpose), &start);
        LauncherEvent::FolderPicked { purpose, path }
    }

    /// Open `path` as a project, new or not, and put it in the recents.
    fn open(&self, path: &Path, new: bool) -> LauncherEvent {
        match Project::open(path) {
            Ok(project) => {
                self.touch(&project);
                LauncherEvent::ProjectOpened { project, new }
            }
            Err(error) => open_refusal(path, &error),
        }
    }

    /// Make the folder `<parent>/<name>` and open it as a new project.
    fn create(&self, parent: &Path, name: &str) -> LauncherEvent {
        let name = match check_name(name) {
            Ok(name) => name,
            Err(problem) => return refused(LauncherSubject::Create, problem.message()),
        };
        let target = parent.join(name);
        match prepare_folder(&target, name) {
            Ok(()) => self.open(&target, true),
            Err((about, message)) => refused(about, message),
        }
    }

    fn open_window(&self, request: WindowRequest) -> Vec<LauncherEvent> {
        // A project window is started on the canonical folder, after checking
        // that it can be opened: the new process has no way to say it cannot.
        let request = match request {
            WindowRequest::Project(path) => match Project::open(&path) {
                Ok(project) => WindowRequest::Project(project.root),
                Err(error) => return vec![open_refusal(&path, &error)],
            },
            other => other,
        };
        let args = window_args(&request, &self.parts.profile);
        match self.parts.spawner.spawn(self.parts.exe.as_os_str(), &args) {
            Ok(()) => Vec::new(),
            Err(error) => {
                tracing::warn!(%error, "a new window could not be started");
                vec![refused(
                    LauncherSubject::Window,
                    "Couldn't open a new window. Try again.",
                )]
            }
        }
    }

    fn reveal(&self, path: &Path) -> Vec<LauncherEvent> {
        let name = label(path);
        if !path.exists() {
            return vec![refused(
                LauncherSubject::Reveal,
                format!("Couldn't show “{name}” — the folder no longer exists."),
            )];
        }
        let Invocation { program, args } = reveal_invocation(self.parts.os, path);
        match self.parts.spawner.spawn(OsStr::new(program), &args) {
            Ok(()) => Vec::new(),
            Err(error) => {
                tracing::warn!(%error, program, "the file manager could not be started");
                vec![refused(
                    LauncherSubject::Reveal,
                    format!("Couldn't show “{name}” in the file manager."),
                )]
            }
        }
    }

    /// Open the file at `path` in the app its type opens with. A file the
    /// system would run instead is shown in the file manager.
    fn open_file(&self, path: &Path) -> Vec<LauncherEvent> {
        let name = label(path);
        if !path.is_file() {
            return vec![refused(
                LauncherSubject::OpenFile,
                format!("Couldn't open “{name}” — the file is no longer there."),
            )];
        }
        let Invocation { program, args } = match runs_when_opened(path) {
            true => reveal_invocation(self.parts.os, path),
            false => open_invocation(self.parts.os, path),
        };
        match self.parts.spawner.spawn(OsStr::new(program), &args) {
            Ok(()) => Vec::new(),
            Err(error) => {
                tracing::warn!(%error, program, "a file's app could not be started");
                vec![refused(
                    LauncherSubject::OpenFile,
                    format!("Couldn't open “{name}”: no app could be started for it."),
                )]
            }
        }
    }

    fn set_projects_folder(&self, path: PathBuf) -> LauncherEvent {
        let name = label(&path);
        if path.to_str().is_none() {
            return refused(
                LauncherSubject::Settings,
                format!("Couldn't use “{name}” — its name has characters PolyWright can't save."),
            );
        }
        let mut settings = match self.parts.settings.load() {
            Ok(settings) => settings,
            Err(error) => {
                tracing::warn!(%error, "the settings could not be read, so they were not changed");
                return refused(
                    LauncherSubject::Settings,
                    "Couldn't save the projects folder — your saved settings couldn't be read.",
                );
            }
        };
        settings.projects_folder = Some(path.clone());
        match self.parts.settings.save(&settings) {
            Ok(()) => LauncherEvent::Defaults {
                projects_folder: path,
            },
            Err(error) => {
                tracing::warn!(%error, "the projects folder could not be saved");
                refused(
                    LauncherSubject::Settings,
                    format!("Couldn't save “{name}” as the projects folder."),
                )
            }
        }
    }
}

/// Serve `endpoint` until the UI's link is dropped. A slow command runs on
/// a thread of its own and answers when it is done. A panic while handling
/// one command fails just that command ([`Launcher::contained`]).
pub fn run_launcher(parts: LauncherParts, endpoint: &LauncherEndpoint) {
    let launcher = Arc::new(Launcher::new(parts));
    while let Some(command) = endpoint.recv() {
        if command.is_slow() {
            let launcher = Arc::clone(&launcher);
            let emitter = endpoint.emitter();
            std::thread::spawn(move || {
                let early = |event| {
                    emitter.emit(event);
                };
                for event in launcher.contained_with(command, &early) {
                    emitter.emit(event);
                }
            });
            continue;
        }
        for event in launcher.contained(command) {
            endpoint.emit(event);
        }
    }
    tracing::debug!("the launcher stopped: the UI closed its link");
}

impl Launcher {
    /// [`Launcher::handle`]. A panic while handling `command` is a bug in
    /// PolyWright: it fails just this command, as a refusal of what it was
    /// about (a bug report's bundle as one that wasn't built), and the
    /// launcher goes on to the next.
    pub fn contained(&self, command: LauncherCommand) -> Vec<LauncherEvent> {
        gathered(|early| self.contained_with(command, early))
    }

    /// [`Launcher::contained`], sending what must reach the window early
    /// to `early`, as [`Launcher::handle_with`] does.
    pub fn contained_with(
        &self,
        command: LauncherCommand,
        early: &dyn Fn(LauncherEvent),
    ) -> Vec<LauncherEvent> {
        let (about, named) = (
            bug_subject(&command),
            polywright_core::contain::named(&command),
        );
        let handled = polywright_core::contain::catch(|| self.handle_with(command, early));
        handled.unwrap_or_else(|panic| {
            tracing::error!(command = %named, %panic, "a bug in the launcher was contained");
            let message = polywright_core::contain::bug(&format!("handling “{named}”"), "");
            vec![bug_event(about, message)]
        })
    }
}

/// What `run` answers, after what it sent early, in the order sent.
fn gathered(run: impl FnOnce(&dyn Fn(LauncherEvent)) -> Vec<LauncherEvent>) -> Vec<LauncherEvent> {
    let early = Mutex::new(Vec::new());
    let push = |event| {
        early
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(event);
    };
    let later = run(&push);
    let mut events = early
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    events.extend(later);
    events
}

/// What tells the window a command failed with `message`: a refusal of what
/// it was `about`, or with nothing, a bug report's bundle that wasn't built.
fn bug_event(about: Option<LauncherSubject>, message: String) -> LauncherEvent {
    match about {
        Some(about) => refused(about, message),
        None => LauncherEvent::BundleBuilt(Err(message)),
    }
}

/// What a failure of `command` is about, as the window clears its pending
/// state: `None` for building a bug report's bundle, whose failure is a
/// bundle that wasn't built.
fn bug_subject(command: &LauncherCommand) -> Option<LauncherSubject> {
    use LauncherCommand as C;
    use LauncherSubject as S;
    Some(match command {
        C::BuildBundle(_) => return None,
        C::LoadRecents
        | C::Touch(_)
        | C::Forget(_)
        | C::ClearRecents
        | C::ListBundleItems { .. }
        | C::LoadCrashes
        | C::DismissCrash(_) => S::Recents,
        C::PickFolder(_) => S::Picker,
        C::OpenProject(path) => S::Open(path.clone()),
        C::CreateProject { .. } => S::Create,
        C::OpenWindow(_) => S::Window,
        C::Reveal(_) => S::Reveal,
        C::OpenFile(_) => S::OpenFile,
        C::SetProjectsFolder(_) => S::Settings,
        C::StoreProviderKey { provider, .. }
        | C::SignIn(provider)
        | C::SignOut(provider)
        | C::ForgetKey(provider)
        | C::SetDefaultProvider(provider)
        | C::LetSpecialistsUse(provider) => S::Provider(provider.clone()),
        C::LoadUserSetup
        | C::CheckTaskRunner
        | C::CheckAgain
        | C::SetAutonomy(_)
        | C::SetRunWithoutAsking(_)
        | C::SetOnboarding(_) => S::UserSetup,
    })
}

/// What the log says when recents or settings cannot be saved.
pub const NO_CONFIG_DIR: &str = "this system has no config directory, so recent projects and settings last only until PolyWright exits";

/// The recents file at `path`, or recents kept in memory when the OS has no
/// config directory.
pub fn recents_store(path: Option<PathBuf>) -> Arc<dyn RecentsStore> {
    match path {
        Some(path) => Arc::new(FileRecentsStore::at(path)),
        None => {
            tracing::warn!("{NO_CONFIG_DIR}");
            Arc::new(MemoryRecentsStore::default())
        }
    }
}

/// The settings file at `path`, or settings kept in memory when the OS has no
/// config directory.
pub fn settings_store(path: Option<PathBuf>) -> Arc<dyn SettingsStore> {
    match path {
        Some(path) => Arc::new(FileSettingsStore::at(path)),
        None => {
            tracing::warn!("{NO_CONFIG_DIR}");
            Arc::new(MemorySettingsStore::default())
        }
    }
}

/// The program a new window runs: this executable, or `polywright` found on
/// the `PATH` when the operating system will not say where this one is.
pub fn program_path(current: std::io::Result<PathBuf>) -> PathBuf {
    current.unwrap_or_else(|error| {
        tracing::warn!(%error, "this program's own path is unknown, so new windows look for polywright on the PATH");
        PathBuf::from("polywright")
    })
}

/// The program a new window runs, given this executable's path (`current`)
/// and the `APPIMAGE` and `APPDIR` variables an AppImage's runtime sets.
///
/// Inside an AppImage, this executable lives in a mount that goes away when
/// the first process exits, taking a window started from it along; a new
/// window therefore runs the AppImage itself. Only when this executable is
/// inside `APPDIR`: a terminal started from some other AppImage passes the
/// variables on to everything run in it.
pub fn own_program(
    current: std::io::Result<PathBuf>,
    appimage: Option<String>,
    appdir: Option<String>,
) -> PathBuf {
    let current = program_path(current);
    match (appimage, appdir) {
        (Some(image), Some(dir)) if !image.is_empty() && current.starts_with(&dir) => {
            PathBuf::from(image)
        }
        _ => current,
    }
}

/// The recents as a [`LauncherEvent::Recents`] of cards.
fn recents_event(entries: &[RecentEntry]) -> LauncherEvent {
    LauncherEvent::Recents(entries.iter().map(card_for).collect())
}

/// `entries` without the project at `path`.
fn without(mut entries: Vec<RecentEntry>, path: &Path) -> Vec<RecentEntry> {
    entries.retain(|entry| entry.path != path);
    entries
}

fn refused(about: LauncherSubject, message: impl Into<String>) -> LauncherEvent {
    LauncherEvent::Refused {
        about,
        message: message.into(),
    }
}

/// The folder's own name, or the whole path for a folder with no name, such as
/// a drive root.
fn label(path: &Path) -> String {
    match path.file_name() {
        Some(name) => name.to_string_lossy().into_owned(),
        None => path.display().to_string(),
    }
}

/// Why opening `path` failed, as a refusal in plain words. The error itself is
/// logged.
fn open_refusal(path: &Path, error: &ProjectError) -> LauncherEvent {
    tracing::warn!(%error, "a folder could not be opened as a project");
    let reason = match error {
        ProjectError::NotFound { .. } => "the folder no longer exists",
        ProjectError::NotADirectory { .. } => "it isn't a folder",
        ProjectError::Io { .. } => "PolyWright isn't allowed to open it",
    };
    refused(
        LauncherSubject::Open(path.to_path_buf()),
        format!("Couldn't open “{}” — {reason}.", label(path)),
    )
}

/// The folder picker's title for `purpose`.
fn pick_title(purpose: PickPurpose) -> &'static str {
    match purpose {
        PickPurpose::OpenProject => "Open a project folder",
        PickPurpose::ProjectsFolder => "Choose where new projects are created",
        PickPurpose::NewProjectLocation => "Choose where to create the project",
    }
}

/// Make `target` ready to hold a new project: create it, or accept it if it is
/// already an empty folder. Anything else is a refusal in plain words, with
/// what it is about: a folder that holds files is one the user can open
/// instead.
fn prepare_folder(target: &Path, name: &str) -> Result<(), (LauncherSubject, String)> {
    match std::fs::metadata(target) {
        Ok(metadata) if metadata.is_dir() => {
            let empty = std::fs::read_dir(target).is_ok_and(|mut entries| entries.next().is_none());
            if empty {
                Ok(())
            } else {
                Err((
                    LauncherSubject::NotEmpty(target.to_path_buf()),
                    format!(
                        "“{name}” already exists and isn't empty. Choose another name, or open that folder instead."
                    ),
                ))
            }
        }
        Ok(_) => Err((
            LauncherSubject::Create,
            format!("“{name}” already exists and isn't a folder. Choose another name."),
        )),
        // Whatever stopped the lookup, creating the folder reports the real problem.
        Err(_) => std::fs::create_dir_all(target).map_err(|error| {
            tracing::warn!(%error, "a project folder could not be created");
            (
                LauncherSubject::Create,
                format!("Couldn't create “{name}” — PolyWright can't write to that location."),
            )
        }),
    }
}

#[cfg(test)]
mod tests;
