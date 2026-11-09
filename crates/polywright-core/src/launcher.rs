//! The launcher: what the start page and the File menu ask for, and what
//! comes back.
//!
//! The launcher is not tied to a project. It lists recent projects, picks
//! folders, creates and opens projects, and starts new PolyWright windows. Like
//! the project worker, it does its I/O on a background thread: the UI holds a
//! [`LauncherLink`], queues [`LauncherCommand`]s and drains
//! [`LauncherEvent`]s once per frame, and the service holds the matching
//! [`LauncherEndpoint`] and wakes the UI through a [`Repaint`] after every
//! event. The service itself lives in the `polywright` crate.
//!
//! The launcher also keeps what PolyWright needs from the user before any
//! project opens: the model's API key, the task runner specialists run on,
//! the user's default autonomy level, and whether first-run setup is done.
//! Each of those commands answers with the whole [`UserSetup`].

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::SystemTime;

use crate::decision::AutonomyLevel;
use crate::diagnostics::{BundleFile, BundleItem, BundleRequest, BundleResult, CrashReport};
use crate::setup::{
    BackendStatus, CredentialStatus, ProviderPreference, ProviderReport, SpecialistStanding,
};
use crate::{Project, Repaint, Secret};

/// A request from the start page, a menu or a project window to the launcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LauncherCommand {
    /// Read the recent projects and the defaults; answers with
    /// [`LauncherEvent::Recents`] then [`LauncherEvent::Defaults`].
    LoadRecents,
    /// A window opened this project: move it to the top of the recents. The
    /// launcher answers nothing; a folder it cannot open is only logged.
    Touch(PathBuf),
    /// Remove a project from the recents; answers with
    /// [`LauncherEvent::Recents`].
    Forget(PathBuf),
    /// Empty the recents; answers with [`LauncherEvent::Recents`].
    ClearRecents,
    /// Show the system's folder picker, away from the UI thread; answers with
    /// [`LauncherEvent::FolderPicked`].
    PickFolder(PickPurpose),
    /// Check that the folder can be opened as a project and add it to the
    /// recents; answers with [`LauncherEvent::ProjectOpened`] (not new).
    OpenProject(PathBuf),
    /// Create the folder `<parent>/<name>`, which must not exist yet or must be
    /// empty, and open it; answers with [`LauncherEvent::ProjectOpened`] (new).
    CreateProject {
        /// The folder the project goes in.
        parent: PathBuf,
        /// The project's name, which is also its folder's name.
        name: String,
    },
    /// Start a new PolyWright window, as a separate process.
    OpenWindow(WindowRequest),
    /// Show a folder in the system's file manager.
    Reveal(PathBuf),
    /// Change where new projects are created by default; answers with
    /// [`LauncherEvent::Defaults`].
    SetProjectsFolder(PathBuf),
    /// Read what the user has set up; answers at once with
    /// [`LauncherEvent::UserSetup`], the task runner as it stood at its last
    /// check.
    LoadUserSetup,
    /// Check the task runner again, off the launcher's command loop since it
    /// runs programs; answers with [`LauncherEvent::UserSetup`].
    CheckTaskRunner,
    /// Store the model's API key, then look for it again; answers with
    /// [`LauncherEvent::UserSetup`], or a refusal about
    /// [`LauncherSubject::ApiKey`]. Shared, it goes to Leviath as
    /// [`crate::providers::LEGACY_PROVIDER`]'s key.
    ///
    /// Deprecated: replaced by [`LauncherCommand::StoreProviderKey`], and
    /// removed once the UI sends that instead.
    StoreApiKey {
        /// The key, which is never logged.
        key: Secret,
        /// Whether specialists use it too.
        share: bool,
    },
    /// Change the user's default autonomy level; answers with
    /// [`LauncherEvent::UserSetup`].
    SetAutonomy(AutonomyLevel),
    /// Let specialists run commands without asking, or stop them; applies
    /// to runs started afterwards. Answers with [`LauncherEvent::UserSetup`].
    SetRunWithoutAsking(bool),
    /// Record that the user finished this version of first-run setup;
    /// answers with [`LauncherEvent::UserSetup`].
    SetOnboarding(u32),
    /// The user confirmed letting specialists use their Meta key: add Meta
    /// to the end of Leviath's provider preference, a one-way door that
    /// changes their Leviath setup. Answers with [`LauncherEvent::UserSetup`],
    /// and a refusal about [`LauncherSubject::MetaPreference`] when Leviath
    /// did not take it.
    ///
    /// Deprecated: replaced by [`LauncherCommand::LetSpecialistsUse`]; it
    /// acts on [`crate::providers::LEGACY_PROVIDER`] until the UI sends that
    /// instead.
    LetSpecialistsUseMeta,
    /// Store `key` for `provider`; answers with [`LauncherEvent::UserSetup`],
    /// or a refusal about [`LauncherSubject::ApiKey`]. Replaces
    /// [`LauncherCommand::StoreApiKey`].
    StoreProviderKey {
        /// The provider's id.
        provider: String,
        /// The key, which is never logged.
        key: Secret,
    },
    /// Forget the provider's stored key or sign-in; answers with
    /// [`LauncherEvent::UserSetup`].
    ForgetKey(String),
    /// Sign in to the provider in the browser; answers with
    /// [`LauncherEvent::UserSetup`], or a refusal about
    /// [`LauncherSubject::SignIn`].
    SignIn(String),
    /// Sign out of the provider; answers with [`LauncherEvent::UserSetup`].
    SignOut(String),
    /// Make the provider the one the Project Agent runs on; answers with
    /// [`LauncherEvent::UserSetup`].
    SetDefaultProvider(String),
    /// The user confirmed letting specialists use the provider; answers with
    /// [`LauncherEvent::UserSetup`], and a refusal about
    /// [`LauncherSubject::Preference`] when Leviath did not take it.
    /// Replaces [`LauncherCommand::LetSpecialistsUseMeta`].
    LetSpecialistsUse(String),
    /// List what a bug report can hold, with sizes: the system info, the
    /// logs, each crash report, the settings, and, for a project, its
    /// configuration, its tasks' runs and its conversations. Answers with
    /// [`LauncherEvent::BundleItems`].
    ListBundleItems {
        /// The project the report is about, if a project window asked.
        project: Option<PathBuf>,
    },
    /// Build a bug report with what the user chose, redacted, as a zip in
    /// their Downloads folder. Off the launcher's command loop, since it
    /// runs the task runner. Answers with [`LauncherEvent::BundleBuilt`].
    BuildBundle(BundleRequest),
    /// Read the crash reports the user has not dismissed, newest first;
    /// answers with [`LauncherEvent::Crashes`].
    LoadCrashes,
    /// Stop offering to report this crash, by its id. The report itself is
    /// kept, so a later bug report can still include it. Answers nothing.
    DismissCrash(String),
}

impl LauncherCommand {
    /// Whether the command can take long enough that it must not hold up
    /// the commands queued behind it.
    ///
    /// The task runner's check runs programs, and so does every provider
    /// command that reaches Leviath (storing a key shared with specialists,
    /// forgetting one, signing in or out, choosing the default provider and
    /// letting specialists use one), and building a bug report, which asks
    /// the task runner for its diagnostics.
    pub fn is_slow(&self) -> bool {
        matches!(
            self,
            Self::CheckTaskRunner
                | Self::StoreApiKey { share: true, .. }
                | Self::LetSpecialistsUseMeta
                | Self::StoreProviderKey { .. }
                | Self::ForgetKey(_)
                | Self::SignIn(_)
                | Self::SignOut(_)
                | Self::SetDefaultProvider(_)
                | Self::LetSpecialistsUse(_)
                | Self::BuildBundle(_)
        )
    }
}

/// Why the folder picker was asked for, which sets its title and where it
/// starts, and tells the UI what to do with the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PickPurpose {
    /// Choose a folder to open as a project.
    OpenProject,
    /// Choose the default folder for new projects.
    ProjectsFolder,
    /// Choose where one new project is created.
    NewProjectLocation,
}

/// The window the launcher starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowRequest {
    /// A window on the start page.
    Start,
    /// A window on this project.
    Project(PathBuf),
    /// A window on the start page with the New project form already open.
    NewProject,
}

/// What the launcher tells the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LauncherEvent {
    /// The recent projects, most recent first.
    Recents(Vec<ProjectCard>),
    /// The defaults the start page and the New project form begin from.
    Defaults {
        /// Where new projects are created unless the user picks another place.
        projects_folder: PathBuf,
    },
    /// The folder picker closed.
    FolderPicked {
        /// What the folder was asked for.
        purpose: PickPurpose,
        /// The chosen folder, or `None` when the user cancelled.
        path: Option<PathBuf>,
    },
    /// A project is ready to open in the window that asked.
    ProjectOpened {
        /// The project.
        project: Project,
        /// Whether its folder was just created.
        new: bool,
    },
    /// What the user has set up, beyond any one project.
    UserSetup(UserSetup),
    /// What a bug report can hold, in the order the list shows it.
    BundleItems(Vec<BundleItem>),
    /// A bug report was built, or why it could not be, in plain words.
    BundleBuilt(Result<BundleResult, String>),
    /// The text files of the report just built, read back from its zip
    /// exactly as the bug filer reads them, so the Report dialog can show
    /// the issue body that would be filed (`diagnostics::issue_body`).
    /// Follows a successful [`LauncherEvent::BundleBuilt`].
    BundleFiles {
        /// The report's zip.
        path: PathBuf,
        /// Its UTF-8 text files, in the zip's order, redacted.
        files: Vec<BundleFile>,
    },
    /// The crash reports the user has not dismissed, newest first.
    Crashes(Vec<CrashReport>),
    /// Signing in to a provider, as the user asked, goes on in their
    /// browser: open `url` there. Sent only in answer to
    /// [`LauncherCommand::SignIn`], before the sign-in finishes.
    OpenInBrowser {
        /// Where the user signs in.
        url: String,
    },
    /// The launcher could not do what was asked.
    Refused {
        /// What it was asked to do.
        about: LauncherSubject,
        /// What happened and what to do next, in plain words fit to show as is.
        message: String,
    },
}

/// What a [`LauncherEvent::Refused`] is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LauncherSubject {
    /// The list of recent projects.
    Recents,
    /// The folder picker.
    Picker,
    /// Opening this folder as a project.
    Open(PathBuf),
    /// Creating a project.
    Create,
    /// Creating a project in this folder, which already exists and holds
    /// files: the user can open it instead.
    NotEmpty(PathBuf),
    /// Starting a new window.
    Window,
    /// Showing a folder in the file manager.
    Reveal,
    /// The launcher's settings, such as the projects folder.
    Settings,
    /// Storing the model's API key.
    ApiKey,
    /// Saving what the user set up: their autonomy level, whether agents
    /// run commands without asking, or that first-run setup is done.
    UserSetup,
    /// Letting specialists use the user's Meta key.
    MetaPreference,
    /// Letting specialists use the named provider.
    Preference(String),
    /// Signing in to a provider.
    SignIn,
}

/// What the user has set up, beyond any one project: what the start-up
/// check and first-run setup look at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserSetup {
    /// The model's API key: where PolyWright looks, and where it was found.
    pub credentials: CredentialStatus,
    /// The task runner specialists run on; [`BackendStatus::Unknown`] until
    /// it is first checked.
    pub task_runner: BackendStatus,
    /// The user's default autonomy level.
    pub autonomy: AutonomyLevel,
    /// Whether specialists run commands without asking.
    pub run_without_asking: bool,
    /// The version of first-run setup the user finished, if any.
    pub onboarding: Option<u32>,
    /// Where the user's Meta key stands in Leviath's provider preference,
    /// which decides whether specialists can run on it;
    /// [`ProviderPreference::Unknown`] until Leviath is asked.
    pub meta_preference: ProviderPreference,
    /// Every provider PolyWright shows, with what was found for each.
    pub providers: Vec<ProviderReport>,
    /// The provider the Project Agent runs on.
    pub default_provider: String,
    /// Where each shown provider stands for specialists.
    pub specialists: Vec<SpecialistStanding>,
}

/// A recent project as the start page shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectCard {
    /// The project folder.
    pub path: PathBuf,
    /// The name to show: the product's name when the project has one, else the
    /// folder's name.
    pub name: String,
    /// When a window last opened the project.
    pub last_opened: SystemTime,
    /// What the product is, from the project's configuration; empty when not set.
    pub description: String,
    /// What the project is, from the project's configuration.
    pub kind: Option<String>,
    /// The tools its workflow uses, from the project's configuration.
    pub tools: Vec<String>,
    /// How many generated panels the project has.
    pub panels: usize,
    /// Whether the project can be opened.
    pub status: CardStatus,
}

/// Whether a recent project can be opened, and if not, why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardStatus {
    /// The project is set up and its configuration was read.
    Ready,
    /// The folder exists but PolyWright is not set up in it yet.
    NotSetUp,
    /// The folder is gone.
    Missing,
    /// Something is there but could not be read; the text says what, in plain words.
    Unreadable(String),
}

/// The UI's end of the launcher channel. No method ever waits.
pub struct LauncherLink {
    commands: Sender<LauncherCommand>,
    events: Receiver<LauncherEvent>,
}

impl LauncherLink {
    /// Queue `command` for the launcher. Returns `false` if the launcher has
    /// stopped.
    pub fn send(&self, command: LauncherCommand) -> bool {
        self.commands.send(command).is_ok()
    }

    /// Every event that has arrived since the last call, without waiting.
    /// Returns an empty `Vec` (which does not allocate) when nothing is pending.
    pub fn drain(&self) -> Vec<LauncherEvent> {
        self.events.try_iter().collect()
    }
}

/// The launcher's end of the channel.
pub struct LauncherEndpoint {
    commands: Receiver<LauncherCommand>,
    events: Sender<LauncherEvent>,
    repaint: Repaint,
}

impl LauncherEndpoint {
    /// Wait for the next command. Returns `None` once the UI's link is gone.
    pub fn recv(&self) -> Option<LauncherCommand> {
        self.commands.recv().ok()
    }

    /// The next command if one is already queued, without waiting.
    pub fn try_recv(&self) -> Option<LauncherCommand> {
        self.commands.try_recv().ok()
    }

    /// Send `event` to the UI and wake it. Returns `false` if the UI has gone.
    pub fn emit(&self, event: LauncherEvent) -> bool {
        let sent = self.events.send(event).is_ok();
        (self.repaint)();
        sent
    }
}

impl LauncherEndpoint {
    /// Something that sends events to the UI as this endpoint does, for work
    /// that finishes on another thread.
    pub fn emitter(&self) -> LauncherEmitter {
        LauncherEmitter {
            events: self.events.clone(),
            repaint: Repaint::clone(&self.repaint),
        }
    }
}

/// Sends events to the UI from a thread other than the launcher's.
pub struct LauncherEmitter {
    events: Sender<LauncherEvent>,
    repaint: Repaint,
}

impl LauncherEmitter {
    /// Send `event` to the UI and wake it. Returns `false` if the UI has gone.
    pub fn emit(&self, event: LauncherEvent) -> bool {
        let sent = self.events.send(event).is_ok();
        (self.repaint)();
        sent
    }
}

/// Create a connected launcher link and endpoint.
///
/// The real launcher service uses this; UI tests use it to stand in for the
/// service, reading commands from the endpoint and emitting events.
pub fn launcher_channel(repaint: Repaint) -> (LauncherLink, LauncherEndpoint) {
    let (command_tx, command_rx) = mpsc::channel();
    let (event_tx, event_rx) = mpsc::channel();
    let link = LauncherLink {
        commands: command_tx,
        events: event_rx,
    };
    let endpoint = LauncherEndpoint {
        commands: command_rx,
        events: event_tx,
        repaint,
    };
    (link, endpoint)
}

#[cfg(test)]
mod tests;
