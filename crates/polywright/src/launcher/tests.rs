use std::ffi::OsString;
use std::io;
use std::sync::Mutex;
use std::time::Duration;

use polywright_backend::fake::FakeCredentials;
use polywright_core::manifest::ProjectManifest;
use polywright_core::recents::{MAX_RECENTS, RecentsError};
use polywright_core::settings::{DEFAULT_MODEL, SettingsError};
use polywright_core::store::{FsStateStore, StateStore};
use polywright_core::{CardStatus, launcher_channel};
use polywright_testkit::{TempProject, tracing_guard, wait_until};

use super::*;

/// The real installation, in this user's folders.
fn real() -> Profile {
    Profile::real(polywright_core::profile::BaseDirs::system())
}

/// A Leviath that takes everything.
fn leviath() -> Arc<super::user::tests::FakeLeviath> {
    Arc::new(super::user::tests::FakeLeviath::default())
}

fn stamp() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000)
}

fn earlier(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + seconds)
}

/// A folder name that is not valid Unicode, on any system.
#[cfg(unix)]
fn non_unicode() -> OsString {
    use std::os::unix::ffi::OsStringExt;
    OsString::from_vec(vec![b'a', 0xff])
}

/// A folder name that is not valid Unicode, on any system.
#[cfg(windows)]
fn non_unicode() -> OsString {
    use std::os::windows::ffi::OsStringExt;
    OsString::from_wide(&[0x61, 0xD800])
}

/// Answers the picker with a fixed folder, and remembers what it was asked.
struct FakePicker {
    answer: Option<PathBuf>,
    asked: Mutex<Vec<(String, PathBuf)>>,
}

impl FolderPicker for FakePicker {
    fn pick_folder(&self, title: &str, start: &Path) -> Option<PathBuf> {
        self.asked
            .lock()
            .unwrap()
            .push((title.to_string(), start.to_path_buf()));
        self.answer.clone()
    }
}

/// Remembers every program started, and optionally refuses to start any.
struct FakeSpawner {
    fails: bool,
    started: Mutex<Vec<(OsString, Vec<OsString>)>>,
}

impl Spawner for FakeSpawner {
    fn spawn(&self, program: &OsStr, args: &[OsString]) -> io::Result<()> {
        self.started
            .lock()
            .unwrap()
            .push((program.to_os_string(), args.to_vec()));
        if self.fails {
            Err(io::Error::other("secret operating system detail"))
        } else {
            Ok(())
        }
    }
}

/// Recents that read from memory but cannot be saved.
struct UnsavableRecents(MemoryRecentsStore);

impl RecentsStore for UnsavableRecents {
    fn load(&self) -> Vec<RecentEntry> {
        self.0.load()
    }

    fn save(&self, _entries: &[RecentEntry]) -> Result<(), RecentsError> {
        Err(RecentsError::Io {
            path: PathBuf::from("recents.toml"),
            source: io::Error::other("disk full"),
        })
    }
}

/// Settings that fail to load, to save, or both.
struct BrokenSettings {
    loads: bool,
    saves: bool,
    inner: MemorySettingsStore,
}

impl SettingsStore for BrokenSettings {
    fn load(&self) -> Result<UserSettings, SettingsError> {
        if self.loads {
            Err(SettingsError::Invalid {
                path: PathBuf::from("settings.toml"),
                message: "expected a table".to_string(),
            })
        } else {
            self.inner.load()
        }
    }

    fn save(&self, settings: &UserSettings) -> Result<(), SettingsError> {
        if self.saves {
            Err(SettingsError::Io {
                path: PathBuf::from("settings.toml"),
                source: io::Error::other("read-only"),
            })
        } else {
            self.inner.save(settings)
        }
    }
}

struct Rig {
    recents: Arc<MemoryRecentsStore>,
    settings: Arc<MemorySettingsStore>,
    picker: Arc<FakePicker>,
    spawner: Arc<FakeSpawner>,
    launcher: Launcher,
}

impl Rig {
    fn new() -> Self {
        Self::build(None, false, "linux")
    }

    fn answering(folder: &Path) -> Self {
        Self::build(Some(folder.to_path_buf()), false, "linux")
    }

    fn refusing_to_spawn() -> Self {
        Self::build(None, true, "linux")
    }

    fn on(os: &'static str) -> Self {
        Self::build(None, false, os)
    }

    fn build(answer: Option<PathBuf>, spawn_fails: bool, os: &'static str) -> Self {
        let recents = Arc::new(MemoryRecentsStore::default());
        let settings = Arc::new(MemorySettingsStore::default());
        let picker = Arc::new(FakePicker {
            answer,
            asked: Mutex::new(Vec::new()),
        });
        let spawner = Arc::new(FakeSpawner {
            fails: spawn_fails,
            started: Mutex::new(Vec::new()),
        });
        let launcher = Launcher::new(LauncherParts {
            recents: recents.clone(),
            settings: settings.clone(),
            picker: picker.clone(),
            spawner: spawner.clone(),
            exe: PathBuf::from("/apps/polywright"),
            os,
            now: stamp,
            credentials: Arc::new(FakeCredentials::new(None)),
            task_runner: Arc::new(unchecked),
            providers: leviath(),
            profile: real(),
            report: crate::report::tests::idle(),
        });
        Self {
            recents,
            settings,
            picker,
            spawner,
            launcher,
        }
    }

    /// A launcher whose stores are `recents` and `settings`.
    fn with_stores(recents: Arc<dyn RecentsStore>, settings: Arc<dyn SettingsStore>) -> Launcher {
        Launcher::new(LauncherParts {
            recents,
            settings,
            picker: Arc::new(FakePicker {
                answer: None,
                asked: Mutex::new(Vec::new()),
            }),
            spawner: Arc::new(FakeSpawner {
                fails: false,
                started: Mutex::new(Vec::new()),
            }),
            exe: PathBuf::from("/apps/polywright"),
            os: "linux",
            now: stamp,
            credentials: Arc::new(FakeCredentials::new(None)),
            task_runner: Arc::new(unchecked),
            providers: leviath(),
            profile: real(),
            report: crate::report::tests::idle(),
        })
    }

    fn run(&self, command: LauncherCommand) -> Vec<LauncherEvent> {
        self.launcher.handle(command)
    }

    fn started(&self) -> Vec<(OsString, Vec<OsString>)> {
        self.spawner.started.lock().unwrap().clone()
    }

    fn recent_names(&self) -> Vec<String> {
        self.recents.load().into_iter().map(|e| e.name).collect()
    }
}

fn entry(path: &Path, name: &str, when: SystemTime) -> RecentEntry {
    RecentEntry {
        path: path.to_path_buf(),
        name: name.to_string(),
        last_opened: when.into(),
    }
}

fn refusal(events: &[LauncherEvent]) -> (&LauncherSubject, &str) {
    match events {
        [LauncherEvent::Refused { about, message }] => (about, message),
        other => panic!("expected one refusal, got {other:?}"),
    }
}

fn opened(events: Vec<LauncherEvent>) -> (Project, bool) {
    match <[LauncherEvent; 1]>::try_from(events) {
        Ok([LauncherEvent::ProjectOpened { project, new }]) => (project, new),
        other => panic!("expected one ProjectOpened, got {other:?}"),
    }
}

fn args(list: &[&str]) -> Vec<OsString> {
    list.iter().map(OsString::from).collect()
}

// --- Recents -------------------------------------------------------------

#[test]
fn loading_answers_with_cards_newest_first_then_the_defaults() {
    let ready = TempProject::named("todo-web");
    FsStateStore::new(ready.path())
        .init(&ProjectManifest::named("Todo Web"))
        .unwrap();
    let plain = TempProject::named("plain");
    let rig = Rig::new();
    rig.recents
        .save(&[
            entry(plain.path(), "plain", earlier(2)),
            entry(ready.path(), "todo-web", earlier(1)),
            entry(&plain.path().join("gone"), "gone", earlier(0)),
        ])
        .unwrap();
    let events = rig.run(LauncherCommand::LoadRecents);
    assert_eq!(events.len(), 2, "{events:?}");
    let LauncherEvent::Recents(cards) = &events[0] else {
        panic!("{events:?}");
    };
    let shown: Vec<_> = cards.iter().map(|c| (c.name.as_str(), &c.status)).collect();
    assert_eq!(
        shown,
        [
            ("plain", &CardStatus::NotSetUp),
            ("Todo Web", &CardStatus::Ready),
            ("gone", &CardStatus::Missing),
        ]
    );
    assert_eq!(cards[0].last_opened, earlier(2));
    assert_eq!(
        events[1],
        LauncherEvent::Defaults {
            projects_folder: default_projects_folder_for_tests()
        }
    );
}

fn default_projects_folder_for_tests() -> PathBuf {
    polywright_core::settings::default_projects_folder()
}

#[test]
fn a_sandbox_creates_projects_in_its_own_folder_and_its_windows_stay_in_it() {
    let dirs = polywright_core::profile::BaseDirs {
        data: Some(PathBuf::from("/data")),
        ..Default::default()
    };
    let rig = Rig::new();
    let spawner = Arc::new(FakeSpawner {
        fails: false,
        started: Mutex::new(Vec::new()),
    });
    let launcher = Launcher::new(LauncherParts {
        spawner: spawner.clone(),
        profile: Profile::sandbox(dirs).unwrap(),
        ..rig.launcher.parts
    });
    let events = launcher.handle(LauncherCommand::LoadRecents);
    assert_eq!(
        events[1],
        LauncherEvent::Defaults {
            projects_folder: PathBuf::from("/data/dev.polywright.app/profiles/sandbox/Projects")
        }
    );
    launcher.handle(LauncherCommand::OpenWindow(WindowRequest::Start));
    assert_eq!(
        spawner.started.lock().unwrap()[0].1,
        vec![OsString::from("--detached"), OsString::from("--sandbox")]
    );
}

#[test]
fn loading_with_no_recents_answers_with_an_empty_list() {
    let rig = Rig::new();
    let events = rig.run(LauncherCommand::LoadRecents);
    assert_eq!(events[0], LauncherEvent::Recents(Vec::new()));
}

#[test]
fn the_defaults_use_the_chosen_projects_folder() {
    let rig = Rig::new();
    rig.settings
        .save(&UserSettings {
            projects_folder: Some(PathBuf::from("/work/projects")),
            ..UserSettings::default()
        })
        .unwrap();
    let events = rig.run(LauncherCommand::LoadRecents);
    assert_eq!(
        events[1],
        LauncherEvent::Defaults {
            projects_folder: PathBuf::from("/work/projects")
        }
    );
}

#[test]
fn unreadable_settings_fall_back_to_the_default_folder() {
    let _trace = tracing_guard();
    let launcher = Rig::with_stores(
        Arc::new(MemoryRecentsStore::default()),
        Arc::new(BrokenSettings {
            loads: true,
            saves: false,
            inner: MemorySettingsStore::default(),
        }),
    );
    let events = launcher.handle(LauncherCommand::LoadRecents);
    assert_eq!(
        events[1],
        LauncherEvent::Defaults {
            projects_folder: default_projects_folder_for_tests()
        }
    );
}

#[test]
fn touching_moves_the_project_to_the_top_and_says_nothing() {
    let _trace = tracing_guard();
    let a = TempProject::named("a");
    let b = TempProject::named("b");
    let rig = Rig::new();
    assert!(
        rig.run(LauncherCommand::Touch(a.path().to_path_buf()))
            .is_empty()
    );
    assert!(
        rig.run(LauncherCommand::Touch(b.path().to_path_buf()))
            .is_empty()
    );
    assert!(
        rig.run(LauncherCommand::Touch(a.path().to_path_buf()))
            .is_empty()
    );
    assert_eq!(rig.recent_names(), ["a", "b"]);
    let entries = rig.recents.load();
    assert_eq!(entries[0].path, Project::open(a.path()).unwrap().root);
    assert_eq!(SystemTime::from(entries[0].last_opened), stamp());
}

#[test]
fn touching_a_folder_that_cannot_be_opened_changes_nothing() {
    let _trace = tracing_guard();
    let temp = TempProject::new();
    let rig = Rig::new();
    let events = rig.run(LauncherCommand::Touch(temp.path().join("gone")));
    assert!(events.is_empty());
    assert!(rig.recents.load().is_empty());
}

#[test]
fn the_list_never_grows_past_twenty() {
    let rig = Rig::new();
    let temps: Vec<_> = (0..MAX_RECENTS + 3)
        .map(|n| TempProject::named(&format!("p{n}")))
        .collect();
    for temp in &temps {
        rig.run(LauncherCommand::Touch(temp.path().to_path_buf()));
    }
    let names = rig.recent_names();
    assert_eq!(names.len(), MAX_RECENTS);
    assert_eq!(names[0], format!("p{}", MAX_RECENTS + 2));
    assert_eq!(names[MAX_RECENTS - 1], "p3");
}

#[test]
fn forgetting_removes_one_project_and_answers_with_the_list() {
    let a = TempProject::named("a");
    let b = TempProject::named("b");
    let rig = Rig::new();
    rig.recents
        .save(&[
            entry(a.path(), "a", earlier(2)),
            entry(b.path(), "b", earlier(1)),
        ])
        .unwrap();
    let events = rig.run(LauncherCommand::Forget(a.path().to_path_buf()));
    let [LauncherEvent::Recents(cards)] = events.as_slice() else {
        panic!("{events:?}");
    };
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].name, "b");
    assert_eq!(rig.recent_names(), ["b"]);
    // Forgetting something that is not there changes nothing.
    let events = rig.run(LauncherCommand::Forget(a.path().to_path_buf()));
    assert!(matches!(events.as_slice(), [LauncherEvent::Recents(c)] if c.len() == 1));
}

#[test]
fn clearing_empties_the_list() {
    let a = TempProject::named("a");
    let rig = Rig::new();
    rig.recents
        .save(&[entry(a.path(), "a", earlier(1))])
        .unwrap();
    let events = rig.run(LauncherCommand::ClearRecents);
    assert_eq!(events, [LauncherEvent::Recents(Vec::new())]);
    assert!(rig.recents.load().is_empty());
}

#[test]
fn a_list_that_cannot_be_saved_is_refused_in_plain_words() {
    let _trace = tracing_guard();
    let a = TempProject::named("a");
    let recents = UnsavableRecents(MemoryRecentsStore::with(vec![entry(
        a.path(),
        "a",
        earlier(1),
    )]));
    let launcher = Rig::with_stores(Arc::new(recents), Arc::new(MemorySettingsStore::default()));
    for command in [
        LauncherCommand::Forget(a.path().to_path_buf()),
        LauncherCommand::ClearRecents,
    ] {
        let events = launcher.handle(command);
        let (about, message) = refusal(&events);
        assert_eq!(about, &LauncherSubject::Recents);
        assert_eq!(message, "Couldn't update your recent projects.");
    }
}

// --- Picking folders -----------------------------------------------------

#[test]
fn the_picker_is_asked_for_each_purpose_and_its_answer_is_passed_on() {
    let folder = TempProject::new();
    let rig = Rig::answering(folder.path());
    for purpose in [
        PickPurpose::OpenProject,
        PickPurpose::ProjectsFolder,
        PickPurpose::NewProjectLocation,
    ] {
        let events = rig.run(LauncherCommand::PickFolder(purpose));
        assert_eq!(
            events,
            [LauncherEvent::FolderPicked {
                purpose,
                path: Some(folder.path().to_path_buf()),
            }]
        );
    }
    let asked = rig.picker.asked.lock().unwrap();
    let titles: Vec<_> = asked.iter().map(|(title, _)| title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "Open a project folder",
            "Choose where new projects are created",
            "Choose where to create the project",
        ]
    );
    assert_eq!(asked[0].1, default_projects_folder_for_tests());
}

#[test]
fn the_picker_starts_in_the_chosen_projects_folder() {
    let rig = Rig::new();
    rig.settings
        .save(&UserSettings {
            projects_folder: Some(PathBuf::from("/work/projects")),
            ..UserSettings::default()
        })
        .unwrap();
    rig.run(LauncherCommand::PickFolder(PickPurpose::OpenProject));
    assert_eq!(
        rig.picker.asked.lock().unwrap()[0].1,
        PathBuf::from("/work/projects")
    );
}

#[test]
fn cancelling_the_picker_answers_with_no_path() {
    let rig = Rig::new();
    let events = rig.run(LauncherCommand::PickFolder(PickPurpose::OpenProject));
    assert_eq!(
        events,
        [LauncherEvent::FolderPicked {
            purpose: PickPurpose::OpenProject,
            path: None,
        }]
    );
}

// --- Opening a project ---------------------------------------------------

#[test]
fn opening_a_folder_answers_with_the_project_and_records_it() {
    let temp = TempProject::named("todo-web");
    let rig = Rig::new();
    let (project, new) = opened(rig.run(LauncherCommand::OpenProject(temp.path().to_path_buf())));
    assert_eq!(project, Project::open(temp.path()).unwrap());
    assert!(!new);
    assert_eq!(rig.recent_names(), ["todo-web"]);
    assert_eq!(SystemTime::from(rig.recents.load()[0].last_opened), stamp());
}

#[test]
fn a_missing_folder_is_refused_by_name() {
    let _trace = tracing_guard();
    let temp = TempProject::new();
    let missing = temp.path().join("todo-web");
    let rig = Rig::new();
    let events = rig.run(LauncherCommand::OpenProject(missing.clone()));
    let (about, message) = refusal(&events);
    assert_eq!(about, &LauncherSubject::Open(missing));
    assert_eq!(
        message,
        "Couldn't open “todo-web” — the folder no longer exists."
    );
    assert!(rig.recents.load().is_empty());
}

#[test]
fn a_file_is_refused_as_not_a_folder() {
    let _trace = tracing_guard();
    let temp = TempProject::new().with_file("notes.txt", "hi");
    let rig = Rig::new();
    let events = rig.run(LauncherCommand::OpenProject(temp.path().join("notes.txt")));
    let (_, message) = refusal(&events);
    assert_eq!(message, "Couldn't open “notes.txt” — it isn't a folder.");
}

#[test]
fn a_folder_the_system_will_not_open_is_refused_without_its_error_text() {
    let _trace = tracing_guard();
    let rig = Rig::new();
    let events = rig.run(LauncherCommand::OpenProject(PathBuf::from("bad\0path")));
    let (_, message) = refusal(&events);
    assert_eq!(
        message,
        "Couldn't open “bad\0path” — PolyWright isn't allowed to open it."
    );
}

#[test]
fn a_root_folder_is_named_by_its_whole_path() {
    assert_eq!(label(Path::new("/")), "/");
    assert_eq!(label(Path::new("/work/todo-web")), "todo-web");
}

#[test]
fn a_project_still_opens_when_the_recents_cannot_be_saved() {
    let _trace = tracing_guard();
    let temp = TempProject::named("todo-web");
    let launcher = Rig::with_stores(
        Arc::new(UnsavableRecents(MemoryRecentsStore::default())),
        Arc::new(MemorySettingsStore::default()),
    );
    let (project, new) =
        opened(launcher.handle(LauncherCommand::OpenProject(temp.path().to_path_buf())));
    assert_eq!(project.name, "todo-web");
    assert!(!new);
}

// --- Creating a project --------------------------------------------------

fn create(rig: &Rig, parent: &Path, name: &str) -> Vec<LauncherEvent> {
    rig.run(LauncherCommand::CreateProject {
        parent: parent.to_path_buf(),
        name: name.to_string(),
    })
}

#[test]
fn creating_makes_the_folder_and_opens_it_as_new() {
    let parent = TempProject::new();
    let rig = Rig::new();
    let (project, new) = opened(create(&rig, parent.path(), "  Northstar "));
    assert!(new);
    assert_eq!(project.name, "Northstar");
    assert!(parent.path().join("Northstar").is_dir());
    assert_eq!(rig.recent_names(), ["Northstar"]);
}

#[test]
fn creating_makes_missing_parent_folders_too() {
    let temp = TempProject::new();
    let parent = temp.path().join("Projects").join("deep");
    let rig = Rig::new();
    let (project, new) = opened(create(&rig, &parent, "app"));
    assert!(new);
    assert!(project.root.ends_with(Path::new("Projects/deep/app")));
}

#[test]
fn an_existing_empty_folder_is_used() {
    let parent = TempProject::new().with_dir("Northstar");
    let rig = Rig::new();
    let (project, new) = opened(create(&rig, parent.path(), "Northstar"));
    assert!(new);
    assert_eq!(project.name, "Northstar");
}

#[test]
fn a_folder_with_files_in_it_is_refused_and_left_alone() {
    let parent = TempProject::new().with_file("Northstar/keep.txt", "mine");
    let rig = Rig::new();
    let events = create(&rig, parent.path(), "Northstar");
    let (about, message) = refusal(&events);
    assert_eq!(
        about,
        &LauncherSubject::NotEmpty(parent.path().join("Northstar"))
    );
    assert_eq!(
        message,
        "“Northstar” already exists and isn't empty. Choose another name, or open that folder instead."
    );
    assert_eq!(
        std::fs::read_to_string(parent.path().join("Northstar/keep.txt")).unwrap(),
        "mine"
    );
    assert!(rig.recents.load().is_empty());
}

#[test]
fn a_file_with_that_name_is_refused() {
    let parent = TempProject::new().with_file("Northstar", "a file");
    let rig = Rig::new();
    let events = create(&rig, parent.path(), "Northstar");
    let (about, message) = refusal(&events);
    assert_eq!(about, &LauncherSubject::Create);
    assert_eq!(
        message,
        "“Northstar” already exists and isn't a folder. Choose another name."
    );
}

#[test]
fn a_parent_that_cannot_hold_a_folder_is_refused_without_the_system_error() {
    let _trace = tracing_guard();
    let temp = TempProject::new().with_file("blocker", "a file");
    let rig = Rig::new();
    let events = create(&rig, &temp.path().join("blocker"), "Northstar");
    let (about, message) = refusal(&events);
    assert_eq!(about, &LauncherSubject::Create);
    assert_eq!(
        message,
        "Couldn't create “Northstar” — PolyWright can't write to that location."
    );
}

#[test]
fn bad_names_are_refused_before_anything_is_made() {
    let parent = TempProject::new();
    let rig = Rig::new();
    for (name, expected) in [
        ("", NameProblem::Empty),
        ("   ", NameProblem::Empty),
        (&"x".repeat(81), NameProblem::TooLong),
        ("a/b", NameProblem::BadCharacter),
        ("a\\b", NameProblem::BadCharacter),
        ("..", NameProblem::Dots),
        ("a..b", NameProblem::Dots),
    ] {
        let events = create(&rig, parent.path(), name);
        let (about, message) = refusal(&events);
        assert_eq!(about, &LauncherSubject::Create, "{name:?}");
        assert_eq!(message, expected.message(), "{name:?}");
    }
    assert_eq!(std::fs::read_dir(parent.path()).unwrap().count(), 0);
}

// --- Windows -------------------------------------------------------------

#[test]
fn a_new_window_runs_this_program_with_the_right_arguments() {
    let temp = TempProject::named("todo-web");
    let rig = Rig::new();
    let canonical = Project::open(temp.path()).unwrap().root;
    for request in [
        WindowRequest::Start,
        WindowRequest::NewProject,
        WindowRequest::Project(temp.path().to_path_buf()),
    ] {
        assert!(rig.run(LauncherCommand::OpenWindow(request)).is_empty());
    }
    let program = OsString::from("/apps/polywright");
    assert_eq!(
        rig.started(),
        [
            (program.clone(), args(&["--detached"])),
            (program.clone(), args(&["--detached", "--new-project"])),
            (
                program,
                vec![
                    OsString::from("--detached"),
                    OsString::from("open"),
                    canonical.into_os_string()
                ]
            ),
        ]
    );
}

#[test]
fn a_project_window_for_a_missing_folder_is_refused_and_not_started() {
    let _trace = tracing_guard();
    let temp = TempProject::new();
    let missing = temp.path().join("todo-web");
    let rig = Rig::new();
    let events = rig.run(LauncherCommand::OpenWindow(WindowRequest::Project(
        missing.clone(),
    )));
    let (about, message) = refusal(&events);
    assert_eq!(about, &LauncherSubject::Open(missing));
    assert_eq!(
        message,
        "Couldn't open “todo-web” — the folder no longer exists."
    );
    assert!(rig.started().is_empty());
}

#[test]
fn a_window_that_cannot_start_is_refused_without_the_system_error() {
    let _trace = tracing_guard();
    let rig = Rig::refusing_to_spawn();
    let events = rig.run(LauncherCommand::OpenWindow(WindowRequest::Start));
    let (about, message) = refusal(&events);
    assert_eq!(about, &LauncherSubject::Window);
    assert_eq!(message, "Couldn't open a new window. Try again.");
    assert!(!message.contains("secret"));
}

// --- Showing a folder ----------------------------------------------------

#[test]
fn revealing_runs_the_file_manager_for_this_system() {
    let temp = TempProject::named("todo-web");
    let path = temp.path().to_path_buf();
    for (os, program) in [
        ("macos", "open"),
        ("windows", "explorer"),
        ("linux", "xdg-open"),
    ] {
        let rig = Rig::on(os);
        assert!(rig.run(LauncherCommand::Reveal(path.clone())).is_empty());
        let invocation = reveal_invocation(os, &path);
        assert_eq!(
            rig.started(),
            [(OsString::from(program), invocation.args)],
            "{os}"
        );
    }
}

#[test]
fn revealing_a_missing_folder_is_refused() {
    let temp = TempProject::new();
    let rig = Rig::new();
    let events = rig.run(LauncherCommand::Reveal(temp.path().join("todo-web")));
    let (about, message) = refusal(&events);
    assert_eq!(about, &LauncherSubject::Reveal);
    assert_eq!(
        message,
        "Couldn't show “todo-web” — the folder no longer exists."
    );
    assert!(rig.started().is_empty());
}

#[test]
fn a_file_manager_that_cannot_start_is_refused() {
    let _trace = tracing_guard();
    let temp = TempProject::named("todo-web");
    let rig = Rig::refusing_to_spawn();
    let events = rig.run(LauncherCommand::Reveal(temp.path().to_path_buf()));
    let (about, message) = refusal(&events);
    assert_eq!(about, &LauncherSubject::Reveal);
    assert_eq!(message, "Couldn't show “todo-web” in the file manager.");
    assert!(!message.contains("secret"));
}

#[test]
fn opening_a_file_starts_the_system_s_opener_on_it() {
    let temp = TempProject::named("todo-web");
    let file = temp.path().join("plan.pdf");
    std::fs::write(&file, b"%PDF").unwrap();
    for (os, program) in [
        ("macos", "open"),
        ("windows", "explorer"),
        ("linux", "xdg-open"),
    ] {
        let rig = Rig::on(os);
        assert!(rig.run(LauncherCommand::OpenFile(file.clone())).is_empty());
        let args = vec![file.clone().into_os_string()];
        assert_eq!(rig.started(), [(OsString::from(program), args)], "{os}");
    }
}

#[test]
fn a_file_the_system_would_run_is_shown_in_the_file_manager_and_never_started() {
    let temp = TempProject::named("todo-web");
    let script = temp.path().join("build.command");
    std::fs::write(&script, b"#!/bin/sh\n").unwrap();
    let rig = Rig::on("macos");
    assert!(
        rig.run(LauncherCommand::OpenFile(script.clone()))
            .is_empty()
    );
    let shown = reveal_invocation("macos", &script);
    assert_eq!(rig.started(), [(OsString::from("open"), shown.args)]);
    assert_eq!(rig.started()[0].1[0], OsString::from("-R"));
}

#[test]
fn opening_a_file_that_is_gone_or_a_folder_is_refused() {
    let temp = TempProject::named("todo-web");
    let rig = Rig::new();
    for path in [temp.path().join("gone.pdf"), temp.path().to_path_buf()] {
        let events = rig.run(LauncherCommand::OpenFile(path));
        let (about, message) = refusal(&events);
        assert_eq!(about, &LauncherSubject::OpenFile);
        assert!(
            message.ends_with("the file is no longer there."),
            "{message}"
        );
    }
    assert!(rig.started().is_empty());
}

#[test]
fn an_app_that_cannot_start_is_refused() {
    let _trace = tracing_guard();
    let temp = TempProject::named("todo-web");
    let file = temp.path().join("plan.pdf");
    std::fs::write(&file, b"%PDF").unwrap();
    let rig = Rig::refusing_to_spawn();
    let events = rig.run(LauncherCommand::OpenFile(file));
    let (about, message) = refusal(&events);
    assert_eq!(about, &LauncherSubject::OpenFile);
    assert_eq!(
        message,
        "Couldn't open “plan.pdf”: no app could be started for it."
    );
}

// --- The projects folder -------------------------------------------------

#[test]
fn choosing_a_projects_folder_saves_it_and_announces_it() {
    let rig = Rig::new();
    let folder = PathBuf::from("/work/projects");
    let events = rig.run(LauncherCommand::SetProjectsFolder(folder.clone()));
    assert_eq!(
        events,
        [LauncherEvent::Defaults {
            projects_folder: folder.clone()
        }]
    );
    let saved = rig.settings.load().unwrap();
    assert_eq!(saved.projects_folder, Some(folder));
    assert_eq!(saved.model, DEFAULT_MODEL, "other settings are kept");
}

#[test]
fn a_folder_whose_name_cannot_be_saved_is_refused() {
    let rig = Rig::new();
    let odd = PathBuf::from("/work").join(non_unicode());
    let events = rig.run(LauncherCommand::SetProjectsFolder(odd));
    let (about, message) = refusal(&events);
    assert_eq!(about, &LauncherSubject::Settings);
    assert!(
        message.starts_with("Couldn't use “a") && message.ends_with("can't save."),
        "{message}"
    );
    assert_eq!(rig.settings.load().unwrap().projects_folder, None);
}

#[test]
fn unreadable_settings_are_left_alone_and_the_folder_is_refused() {
    let _trace = tracing_guard();
    let launcher = Rig::with_stores(
        Arc::new(MemoryRecentsStore::default()),
        Arc::new(BrokenSettings {
            loads: true,
            saves: false,
            inner: MemorySettingsStore::default(),
        }),
    );
    let events = launcher.handle(LauncherCommand::SetProjectsFolder(PathBuf::from("/work")));
    let (about, message) = refusal(&events);
    assert_eq!(about, &LauncherSubject::Settings);
    assert_eq!(
        message,
        "Couldn't save the projects folder — your saved settings couldn't be read."
    );
}

#[test]
fn settings_that_cannot_be_written_refuse_the_folder() {
    let _trace = tracing_guard();
    let launcher = Rig::with_stores(
        Arc::new(MemoryRecentsStore::default()),
        Arc::new(BrokenSettings {
            loads: false,
            saves: true,
            inner: MemorySettingsStore::default(),
        }),
    );
    let events = launcher.handle(LauncherCommand::SetProjectsFolder(PathBuf::from("/work")));
    let (_, message) = refusal(&events);
    assert_eq!(message, "Couldn't save “work” as the projects folder.");
}

// --- The service loop and its parts --------------------------------------

#[test]
fn the_service_answers_on_its_own_thread_until_the_link_is_dropped() {
    let _trace = tracing_guard();
    let rig = Rig::new();
    let Rig {
        recents,
        settings,
        picker,
        spawner,
        ..
    } = rig;
    let parts = LauncherParts {
        recents,
        settings,
        picker,
        spawner,
        exe: PathBuf::from("/apps/polywright"),
        os: "linux",
        now: stamp,
        credentials: Arc::new(FakeCredentials::new(None)),
        task_runner: Arc::new(unchecked),
        providers: leviath(),
        profile: real(),
        report: crate::report::tests::idle(),
    };
    let (link, endpoint) = launcher_channel(Arc::new(|| {}));
    let thread = std::thread::spawn(move || run_launcher(parts, &endpoint));
    assert!(link.send(LauncherCommand::LoadRecents));
    let mut got = Vec::new();
    wait_until("the recents and the defaults", &mut || {
        got.extend(link.drain());
        got.len() == 2
    });
    assert!(matches!(got[0], LauncherEvent::Recents(_)));
    assert!(matches!(got[1], LauncherEvent::Defaults { .. }));
    // The task runner's check answers from a thread of its own.
    assert!(link.send(LauncherCommand::CheckTaskRunner));
    let mut checked = Vec::new();
    wait_until("the task runner's check", &mut || {
        checked.extend(link.drain());
        !checked.is_empty()
    });
    assert!(
        matches!(&checked[0], LauncherEvent::UserSetup(setup) if setup.task_runner == BackendStatus::Unknown),
        "{checked:?}"
    );
    // A sign-in's page reaches the window before the sign-in is done.
    assert!(link.send(LauncherCommand::SignIn("codex".to_string())));
    let mut signed = Vec::new();
    wait_until("the sign-in", &mut || {
        signed.extend(link.drain());
        signed.len() == 3
    });
    assert_eq!(
        signed[0],
        LauncherEvent::OpenInBrowser {
            url: super::user::tests::SIGN_IN_PAGE.to_string()
        }
    );
    assert!(matches!(signed[1], LauncherEvent::UserSetup(_)));
    assert!(matches!(signed[2], LauncherEvent::ProviderDone { .. }));
    drop(link);
    thread.join().unwrap();
}

/// A task runner that has not been checked.
fn unchecked() -> BackendStatus {
    BackendStatus::Unknown
}

/// Recent projects that can't be read for a bug in reading them.
struct BrokenRecents;

impl RecentsStore for BrokenRecents {
    fn load(&self) -> Vec<RecentEntry> {
        panic!("a bug in reading the recent projects")
    }

    fn save(&self, _: &[RecentEntry]) -> Result<(), RecentsError> {
        Ok(())
    }
}

/// A task runner whose check has a bug.
fn broken_check() -> BackendStatus {
    panic!("a bug in checking the task runner")
}

/// A bug while handling one command, on the launcher's thread or a slow
/// command's own, fails just that command, as a refusal of what it was
/// about, and the next is answered as usual.
#[test]
fn a_bug_in_one_command_fails_just_that_command() {
    let _trace = tracing_guard();
    let Rig {
        settings,
        picker,
        spawner,
        ..
    } = Rig::new();
    let parts = LauncherParts {
        recents: Arc::new(BrokenRecents),
        settings,
        picker,
        spawner,
        exe: PathBuf::from("/apps/polywright"),
        os: "linux",
        now: stamp,
        credentials: Arc::new(FakeCredentials::new(None)),
        task_runner: Arc::new(broken_check),
        providers: leviath(),
        profile: real(),
        report: crate::report::tests::idle(),
    };
    let (link, endpoint) = launcher_channel(Arc::new(|| {}));
    let thread = std::thread::spawn(move || run_launcher(parts, &endpoint));
    let answer = |command: LauncherCommand| {
        assert!(link.send(command));
        let mut got = Vec::new();
        wait_until("an answer", &mut || {
            got.extend(link.drain());
            !got.is_empty()
        });
        got
    };
    for (command, subject) in [
        (LauncherCommand::LoadRecents, LauncherSubject::Recents),
        (LauncherCommand::CheckTaskRunner, LauncherSubject::UserSetup),
    ] {
        let named = polywright_core::contain::named(&command);
        let events = answer(command);
        let (about, message) = refusal(&events);
        assert_eq!(about, &subject);
        assert!(
            message.contains(&format!("while handling “{named}”")),
            "{message}"
        );
        assert!(message.contains("crash report was saved"), "{message}");
    }
    let picked = answer(LauncherCommand::PickFolder(PickPurpose::OpenProject));
    assert!(
        matches!(picked[..], [LauncherEvent::FolderPicked { .. }]),
        "{picked:?}"
    );
    drop(link);
    thread.join().unwrap();
}

#[test]
fn a_failed_command_is_refused_as_what_it_was_about() {
    use LauncherCommand as C;
    use LauncherSubject as S;
    let path = PathBuf::from("/work/x");
    let cases = [
        (C::LoadRecents, S::Recents),
        (C::Touch(path.clone()), S::Recents),
        (C::Forget(path.clone()), S::Recents),
        (C::ClearRecents, S::Recents),
        (C::ListBundleItems { project: None }, S::Recents),
        (C::LoadCrashes, S::Recents),
        (C::DismissCrash("1".to_string()), S::Recents),
        (C::PickFolder(PickPurpose::OpenProject), S::Picker),
        (C::OpenProject(path.clone()), S::Open(path.clone())),
        (
            C::CreateProject {
                parent: path.clone(),
                name: "x".to_string(),
            },
            S::Create,
        ),
        (C::OpenWindow(WindowRequest::Start), S::Window),
        (C::Reveal(path.clone()), S::Reveal),
        (C::OpenFile(path.clone()), S::OpenFile),
        (C::SetProjectsFolder(path.clone()), S::Settings),
        (
            C::StoreProviderKey {
                provider: "openrouter".to_string(),
                key: polywright_core::Secret::new("k".to_string()),
            },
            S::Provider("openrouter".to_string()),
        ),
        (
            C::SignIn("codex".to_string()),
            S::Provider("codex".to_string()),
        ),
        (
            C::SignOut("codex".to_string()),
            S::Provider("codex".to_string()),
        ),
        (
            C::LetSpecialistsUse("codex".to_string()),
            S::Provider("codex".to_string()),
        ),
        (
            C::ForgetKey("codex".to_string()),
            S::Provider("codex".to_string()),
        ),
        (
            C::SetDefaultProvider("codex".to_string()),
            S::Provider("codex".to_string()),
        ),
        (C::LoadUserSetup, S::UserSetup),
        (C::CheckTaskRunner, S::UserSetup),
        (
            C::SetAutonomy(polywright_core::decision::AutonomyLevel::default()),
            S::UserSetup,
        ),
        (C::SetRunWithoutAsking(true), S::UserSetup),
        (C::SetOnboarding(1), S::UserSetup),
    ];
    for (command, subject) in cases {
        assert_eq!(bug_subject(&command), Some(subject), "{command:?}");
    }
    let bundle = polywright_core::diagnostics::BundleRequest {
        project: None,
        items: Vec::new(),
        title: String::new(),
        description: String::new(),
        display_scale: None,
    };
    assert_eq!(bug_subject(&C::BuildBundle(bundle)), None);
    assert_eq!(
        bug_event(None, "a bug".to_string()),
        LauncherEvent::BundleBuilt(Err("a bug".to_string()))
    );
}

#[test]
fn recents_and_settings_are_files_when_the_system_has_a_config_directory() {
    let temp = TempProject::new();
    let recents = recents_store(Some(temp.path().join("recents.toml")));
    recents
        .save(&[entry(temp.path(), "x", earlier(1))])
        .unwrap();
    assert!(temp.path().join("recents.toml").is_file());
    let settings = settings_store(Some(temp.path().join("settings.toml")));
    settings.save(&UserSettings::default()).unwrap();
    assert!(temp.path().join("settings.toml").is_file());
}

#[test]
fn recents_and_settings_are_kept_in_memory_without_a_config_directory() {
    let _trace = tracing_guard();
    let recents = recents_store(None);
    recents
        .save(&[entry(Path::new("/work/x"), "x", earlier(1))])
        .unwrap();
    assert_eq!(recents.load().len(), 1);
    let settings = settings_store(None);
    let custom = UserSettings {
        effort: "high".to_string(),
        ..UserSettings::default()
    };
    settings.save(&custom).unwrap();
    assert_eq!(settings.load().unwrap(), custom);
}

#[test]
fn the_program_path_falls_back_to_the_path_lookup() {
    let _trace = tracing_guard();
    assert_eq!(
        program_path(Ok(PathBuf::from("/apps/polywright"))),
        PathBuf::from("/apps/polywright")
    );
    assert_eq!(
        program_path(Err(io::Error::other("unknown"))),
        PathBuf::from("polywright")
    );
}

#[test]
fn inside_an_appimage_new_windows_run_the_appimage() {
    let mounted = || Ok(PathBuf::from("/tmp/.mount_PolyAb/usr/bin/polywright"));
    let image = || Some("/home/sam/PolyWright.AppImage".to_string());
    let dir = || Some("/tmp/.mount_PolyAb".to_string());
    assert_eq!(
        own_program(mounted(), image(), dir()),
        PathBuf::from("/home/sam/PolyWright.AppImage")
    );
    assert_eq!(
        own_program(Ok(PathBuf::from("/usr/bin/polywright")), image(), dir()),
        PathBuf::from("/usr/bin/polywright"),
        "variables inherited from another AppImage"
    );
    assert_eq!(
        own_program(mounted(), Some(String::new()), dir()),
        PathBuf::from("/tmp/.mount_PolyAb/usr/bin/polywright")
    );
    assert_eq!(
        own_program(mounted(), None, None),
        PathBuf::from("/tmp/.mount_PolyAb/usr/bin/polywright")
    );
}

// --- Bug reports and crashes --------------------------------------------

#[test]
fn bug_reports_are_listed_and_built_from_the_reports_parts() {
    let temp = tempfile::tempdir().unwrap();
    let rig = Rig::new();
    let launcher = Launcher::new(LauncherParts {
        report: crate::report::tests::machine(temp.path()),
        ..rig.launcher.parts
    });
    let events = launcher.handle(LauncherCommand::ListBundleItems { project: None });
    let [LauncherEvent::BundleItems(items)] = events.as_slice() else {
        panic!("{events:?}");
    };
    assert_eq!(items.len(), 5);
    let request = polywright_core::diagnostics::BundleRequest {
        project: None,
        items: vec![polywright_core::diagnostics::BundleItemKind::SystemInfo],
        title: String::new(),
        description: String::new(),
        display_scale: None,
    };
    let events = launcher.handle(LauncherCommand::BuildBundle(request));
    let [
        LauncherEvent::BundleBuilt(Ok(result)),
        LauncherEvent::BundleFiles { path, files },
    ] = events.as_slice()
    else {
        panic!("{events:?}");
    };
    assert!(result.path.exists());
    assert_eq!(path, &result.path);
    let names: Vec<&str> = files.iter().map(|file| file.name.as_str()).collect();
    assert_eq!(
        names,
        ["README.md", "system.md"],
        "as the bug filer reads them"
    );

    // A report that cannot be made has no files to show.
    let failing = Launcher::new(LauncherParts {
        report: crate::report::tests::idle(),
        ..Rig::new().launcher.parts
    });
    let request = polywright_core::diagnostics::BundleRequest {
        project: None,
        items: Vec::new(),
        title: String::new(),
        description: String::new(),
        display_scale: None,
    };
    assert!(matches!(
        failing
            .handle(LauncherCommand::BuildBundle(request))
            .as_slice(),
        [LauncherEvent::BundleBuilt(Err(_))]
    ));
}

#[test]
fn crashes_are_offered_until_dismissed() {
    let temp = tempfile::tempdir().unwrap();
    let rig = Rig::new();
    let launcher = Launcher::new(LauncherParts {
        report: crate::report::tests::machine(temp.path()),
        ..rig.launcher.parts
    });
    let events = launcher.handle(LauncherCommand::LoadCrashes);
    let [LauncherEvent::Crashes(crashes)] = events.as_slice() else {
        panic!("{events:?}");
    };
    assert_eq!(crashes.len(), 1);
    let id = crashes[0].id.clone();
    assert!(
        launcher
            .handle(LauncherCommand::DismissCrash(id))
            .is_empty()
    );
    assert_eq!(
        launcher.handle(LauncherCommand::LoadCrashes),
        [LauncherEvent::Crashes(Vec::new())]
    );
}

#[test]
fn without_a_log_folder_there_are_no_crashes_to_offer_or_dismiss() {
    let _trace = tracing_guard();
    let rig = Rig::new();
    assert_eq!(
        rig.run(LauncherCommand::LoadCrashes),
        [LauncherEvent::Crashes(Vec::new())]
    );
    assert!(
        rig.run(LauncherCommand::DismissCrash("x".to_string()))
            .is_empty()
    );
    // A crashes folder that cannot be written only logs the failure.
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(temp.path().join("file"), "").unwrap();
    let launcher = Launcher::new(LauncherParts {
        report: crate::report::ReportParts {
            log_file: Some(temp.path().join("file/polywright.log")),
            ..crate::report::tests::idle()
        },
        ..rig.launcher.parts
    });
    assert!(
        launcher
            .handle(LauncherCommand::DismissCrash("x".to_string()))
            .is_empty()
    );
}
