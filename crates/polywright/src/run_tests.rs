use std::cell::RefCell;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use polywright_core::conversation::{ConversationKind, CreatorMode, Role};
use polywright_core::profile::BaseDirs;
use polywright_core::recents::{MemoryRecentsStore, RecentEntry, RecentsError};
use polywright_core::setup::KeyOrigin;
use polywright_core::{Command, ConversationId, Event, Secret};
use polywright_testkit::{TempProject, tracing_guard, wait_until};

use super::*;
use crate::fakes::{ClosedPipe, FakeService, Step, ready_report};
use crate::logging::{DEFAULT_FILTER, LogSource};

/// An environment with a chosen working directory (or none: it was deleted),
/// a chosen `POLYWRIGHT_LOG` and `POLYWRIGHT_SANDBOX`, and these names set.
#[derive(Default)]
struct FakeEnv {
    cwd: Option<PathBuf>,
    log: Option<String>,
    sandbox: Option<String>,
}

impl FakeEnv {
    fn at(cwd: &Path) -> Self {
        Self {
            cwd: Some(cwd.to_path_buf()),
            ..Self::default()
        }
    }
}

impl Env for FakeEnv {
    fn current_dir(&self) -> io::Result<PathBuf> {
        self.cwd
            .clone()
            .ok_or_else(|| io::Error::other("the directory was deleted"))
    }

    fn var(&self, key: &str) -> Option<String> {
        match key {
            logging::ENV_VAR => self.log.clone(),
            polywright_core::profile::SANDBOX_ENV => self.sandbox.clone(),
            other => panic!("only POLYWRIGHT_LOG and POLYWRIGHT_SANDBOX are read, not {other}"),
        }
    }

    fn names(&self) -> Vec<String> {
        vec!["META_AI_API_KEY".to_string(), "PATH".to_string()]
    }
}

/// Records what a reset asked of the sandbox's daemon and keychain item.
#[derive(Default)]
struct FakeTools {
    calls: RefCell<Vec<String>>,
}

impl SandboxTools for FakeTools {
    fn stop_daemon(&self, profile: &Profile) -> Result<String, String> {
        self.calls
            .borrow_mut()
            .push(format!("stop {}", profile.label().unwrap_or_default()));
        Ok("daemon stopped".to_string())
    }

    fn forget_key(&self, profile: &Profile) -> Result<bool, String> {
        self.calls
            .borrow_mut()
            .push(format!("forget {}", profile.label().unwrap_or_default()));
        Ok(false)
    }
}

/// Recents that read as empty and cannot be saved.
struct UnsavableRecents;

impl RecentsStore for UnsavableRecents {
    fn load(&self) -> Vec<RecentEntry> {
        Vec::new()
    }

    fn save(&self, _entries: &[RecentEntry]) -> Result<(), RecentsError> {
        Err(RecentsError::Io {
            path: PathBuf::from("recents.toml"),
            source: io::Error::other("disk full"),
        })
    }
}

/// How the seams behave in one run.
struct Seams {
    install_fails: bool,
    launch_fails: bool,
    /// Whether starting the window's own process fails.
    detach_fails: bool,
    /// Whether this is a development build.
    dev_build: bool,
    /// Where the window's own process would log.
    log_file: Option<PathBuf>,
    recents_fail: bool,
    /// What stdin holds.
    stdin: &'static [u8],
    /// Whether stdin is a terminal.
    terminal: bool,
    /// Whether stdout is a terminal.
    out_terminal: bool,
    /// Whether any of the standard streams is a terminal: false when
    /// Finder, the Start Menu or a desktop entry started PolyWright.
    from_terminal: bool,
    /// The service headless commands talk to. The default one says nothing,
    /// and panics if anything waits on it.
    service: FakeService,
    /// The user's folders.
    dirs: BaseDirs,
}

impl Default for Seams {
    fn default() -> Self {
        Self {
            install_fails: false,
            launch_fails: false,
            detach_fails: false,
            dev_build: true,
            log_file: Some(PathBuf::from("/logs/polywright.log")),
            recents_fail: false,
            stdin: b"",
            terminal: false,
            out_terminal: true,
            from_terminal: true,
            service: FakeService::silent(Vec::new()),
            dirs: BaseDirs::default(),
        }
    }
}

/// What one run did.
struct Outcome {
    code: u8,
    out: String,
    err: String,
    installs: Vec<LogSpec>,
    /// Where each install sent the log.
    targets: Vec<LogTarget>,
    launches: Vec<LaunchConfig>,
    /// The arguments of every window process started.
    detached: Vec<Vec<OsString>>,
    /// The recent projects after the run.
    recents: Vec<RecentEntry>,
    /// The projects the service was started on.
    started: Vec<Project>,
    /// The commands the service received.
    commands: Vec<Command>,
    /// The profile each service was started in.
    profiles: Vec<Profile>,
    /// What a reset asked of the sandbox tools.
    tools: Vec<String>,
}

fn args(list: &[&str]) -> Vec<OsString> {
    std::iter::once("polywright")
        .chain(list.iter().copied())
        .map(OsString::from)
        .collect()
}

fn run_seams(list: &[&str], env: &FakeEnv, seams: &Seams, out: &mut dyn Write) -> Outcome {
    let _trace = tracing_guard();
    let installs = RefCell::new(Vec::new());
    let targets = RefCell::new(Vec::new());
    let launches = RefCell::new(Vec::new());
    let detached = RefCell::new(Vec::new());
    let install = |spec: &LogSpec, target: &LogTarget| {
        installs.borrow_mut().push(spec.clone());
        targets.borrow_mut().push(target.clone());
        if seams.install_fails {
            anyhow::bail!("a global subscriber is already set");
        }
        Ok(())
    };
    let launch = |config: LaunchConfig| {
        launches.borrow_mut().push(config);
        if seams.launch_fails {
            anyhow::bail!("no display");
        }
        Ok(())
    };
    let detach = |args: &[OsString]| {
        detached.borrow_mut().push(args.to_vec());
        if seams.detach_fails {
            anyhow::bail!("no such program");
        }
        Ok(())
    };
    let mut captured = Vec::new();
    let mut err = Vec::new();
    let mut tee = Tee {
        inner: out,
        copy: &mut captured,
    };
    let memory = Arc::new(MemoryRecentsStore::default());
    let recents = |_profile: &Profile| -> Arc<dyn RecentsStore> {
        if seams.recents_fail {
            Arc::new(UnsavableRecents)
        } else {
            memory.clone()
        }
    };
    let log_file = |profile: &Profile| {
        profile
            .log_dir()
            .map(|dir| dir.join(logging::LOG_FILE_NAME))
            .or_else(|| seams.log_file.clone())
    };
    let tools = FakeTools::default();
    let start = |request: ServiceRequest| seams.service.start(request);
    // `chat` and `new --cli` read stdin on a thread, and their prompt waits
    // on the service until a line arrives. A wait while that thread still
    // has lines to hand over is spent on it, so the fake service plays its
    // steps as if the script had been typed ahead, as a pipe has.
    let reads_lines = list.first() == Some(&"chat") || list.contains(&"--cli");
    let lines = crate::fakes::typed_lines(seams.stdin).len();
    let read = Arc::new(AtomicUsize::new(0));
    let wake: polywright_core::Repaint = {
        let read = Arc::clone(&read);
        Arc::new(move || {
            read.fetch_add(1, Ordering::SeqCst);
        })
    };
    let wait = || {
        let reading = reads_lines && read.load(Ordering::SeqCst) < lines;
        wait_until("stdin read", &mut || {
            !reading || read.load(Ordering::SeqCst) >= lines
        });
        if !reading {
            seams.service.wait();
        }
    };
    let code = run_from(
        args(list),
        Host {
            out: &mut tee,
            err: &mut err,
            stdin: Box::new(seams.stdin),
            stdin_is_terminal: seams.terminal,
            stdout_is_terminal: seams.out_terminal,
            from_terminal: seams.from_terminal,
            env,
            dirs: seams.dirs.clone(),
            os: "linux",
            install_logging: &install,
            log_file: &log_file,
            launch_gui: &launch,
            detach: &detach,
            dev_build: seams.dev_build,
            recents: &recents,
            sandbox_tools: &tools,
            run_service: &start,
            report_parts: &|_| crate::report::tests::idle(),
            wait: &wait,
            wake,
            spawn_app: &crate::surface_test::tests::fake_spawn,
        },
    );
    Outcome {
        code,
        out: String::from_utf8(captured).unwrap(),
        err: String::from_utf8(err).unwrap(),
        installs: installs.into_inner(),
        targets: targets.into_inner(),
        launches: launches.into_inner(),
        detached: detached.into_inner(),
        recents: memory.load(),
        started: seams
            .service
            .requests
            .borrow()
            .iter()
            .map(|request| request.project.clone())
            .collect(),
        commands: seams.service.commands.borrow().clone(),
        profiles: seams
            .service
            .requests
            .borrow()
            .iter()
            .map(|request| request.profile.clone())
            .collect(),
        tools: tools.calls.into_inner(),
    }
}

/// Forwards to `inner` and keeps a copy of whatever it accepted.
struct Tee<'a, 'b> {
    inner: &'a mut dyn Write,
    copy: &'b mut Vec<u8>,
}

impl Write for Tee<'_, '_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let written = self.inner.write(buf)?;
        self.copy.extend_from_slice(&buf[..written]);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

fn run_in(list: &[&str], env: &FakeEnv) -> Outcome {
    run_seams(list, env, &Seams::default(), &mut io::sink())
}

fn run(list: &[&str]) -> Outcome {
    run_in(list, &FakeEnv::default())
}

fn path_arg(path: &Path) -> &str {
    path.to_str().expect("temp paths are Unicode")
}

#[test]
fn help_goes_to_stdout_and_succeeds() {
    let outcome = run(&["--help"]);
    assert_eq!(outcome.code, EXIT_OK);
    assert!(outcome.out.contains("Usage: polywright"), "{}", outcome.out);
    assert!(outcome.out.contains("open"), "{}", outcome.out);
    assert!(outcome.out.contains("POLYWRIGHT_LOG"), "{}", outcome.out);
    assert_eq!(outcome.err, "");
    assert!(outcome.installs.is_empty(), "help never installs logging");
}

#[test]
fn version_goes_to_stdout_and_succeeds() {
    let outcome = run(&["-V"]);
    assert_eq!(outcome.code, EXIT_OK);
    assert_eq!(
        outcome.out,
        format!("polywright {}\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn an_unknown_flag_is_a_usage_error_on_stderr() {
    let outcome = run(&["--nope"]);
    assert_eq!(outcome.code, EXIT_USAGE);
    assert_eq!(outcome.out, "");
    assert!(
        outcome
            .err
            .starts_with("error: unexpected argument '--nope'"),
        "{}",
        outcome.err
    );
}

#[test]
fn an_invalid_log_flag_is_a_usage_error() {
    let outcome = run(&["--log", "polywright=loud", "info", "."]);
    assert_eq!(outcome.code, EXIT_USAGE);
    assert!(
        outcome
            .err
            .starts_with("error: invalid log filter \"polywright=loud\" from --log: "),
        "{}",
        outcome.err
    );
    assert!(outcome.installs.is_empty());
}

#[test]
fn an_invalid_environment_filter_is_a_usage_error() {
    let env = FakeEnv {
        log: Some("polywright=loud".to_string()),
        ..FakeEnv::default()
    };
    let outcome = run_in(&["info", "."], &env);
    assert_eq!(outcome.code, EXIT_USAGE);
    assert!(
        outcome.err.contains("from POLYWRIGHT_LOG"),
        "{}",
        outcome.err
    );
}

#[test]
fn the_log_flag_works_before_and_after_a_subcommand() {
    let temp = TempProject::named("demo");
    let dir = path_arg(temp.path());
    for list in [
        ["--log", "debug", "info", dir],
        ["info", dir, "--log", "debug"],
    ] {
        let outcome = run(&list);
        assert_eq!(outcome.code, EXIT_OK, "{list:?}: {}", outcome.err);
        assert_eq!(
            outcome.installs,
            [LogSpec {
                filter: "debug".to_string(),
                source: LogSource::Flag,
            }]
        );
    }
}

#[test]
fn the_environment_filter_applies_without_the_flag() {
    let temp = TempProject::named("demo");
    let env = FakeEnv {
        log: Some("trace".to_string()),
        ..FakeEnv::default()
    };
    let outcome = run_in(&["info", path_arg(temp.path())], &env);
    assert_eq!(outcome.code, EXIT_OK);
    assert_eq!(outcome.installs[0].source, LogSource::Env);
}

#[test]
fn a_failed_logging_install_warns_and_carries_on() {
    let temp = TempProject::named("demo");
    let seams = Seams {
        install_fails: true,
        ..Seams::default()
    };
    let outcome = run_seams(
        &["info", path_arg(temp.path())],
        &FakeEnv::default(),
        &seams,
        &mut io::sink(),
    );
    assert_eq!(outcome.code, EXIT_OK);
    assert_eq!(
        outcome.err,
        "warning: logging is disabled: a global subscriber is already set\n"
    );
    assert_eq!(outcome.installs[0].filter, DEFAULT_FILTER);
    assert!(outcome.out.starts_with("demo\n"), "{}", outcome.out);
}

#[test]
fn window_options_before_a_subcommand_are_refused() {
    for list in [
        ["--debug-ui", "info", "."].as_slice(),
        ["--exit-after-frames", "3", "open", "."].as_slice(),
    ] {
        let outcome = run(list);
        assert_eq!(outcome.code, EXIT_USAGE, "{list:?}");
        assert!(
            outcome.err.starts_with(
                "error: window options such as --exit-after-frames apply only to opening a window"
            ),
            "{list:?}: {}",
            outcome.err
        );
        assert!(outcome.launches.is_empty());
    }
}

#[test]
fn window_options_after_info_are_unknown() {
    let outcome = run(&["info", "--debug-ui"]);
    assert_eq!(outcome.code, EXIT_USAGE);
    assert!(
        outcome
            .err
            .starts_with("error: unexpected argument '--debug-ui'"),
        "{}",
        outcome.err
    );
}

#[test]
fn info_prints_a_summary_of_the_given_folder() {
    let temp = TempProject::named("demo")
        .with_file("index.html", "")
        .with_dir("src");
    let outcome = run(&["info", path_arg(temp.path())]);
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert!(outcome.out.starts_with("demo\n"), "{}", outcome.out);
    assert!(
        outcome.out.contains("    src/\n    index.html\n"),
        "{}",
        outcome.out
    );
    assert_eq!(outcome.err, "");
    assert!(outcome.launches.is_empty(), "info never opens a window");
}

#[test]
fn info_json_is_parseable() {
    let temp = TempProject::named("demo").with_file("index.html", "");
    let outcome = run(&["info", path_arg(temp.path()), "--json"]);
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    let value: serde_json::Value = serde_json::from_str(&outcome.out).unwrap();
    assert_eq!(value["name"], "demo");
    assert_eq!(value["entries"][0]["name"], "index.html");
}

#[test]
fn info_defaults_to_the_working_directory() {
    let temp = TempProject::named("here");
    let outcome = run_in(&["info"], &FakeEnv::at(temp.path()));
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert!(outcome.out.starts_with("here\n"), "{}", outcome.out);
}

#[test]
fn info_fails_without_a_working_directory() {
    let outcome = run(&["info"]);
    assert_eq!(outcome.code, EXIT_FAILURE);
    assert_eq!(
        outcome.err,
        "error: could not read the current directory: the directory was deleted\n"
    );
}

#[test]
fn info_fails_on_a_missing_folder() {
    let temp = TempProject::new();
    let missing = temp.path().join("missing");
    let outcome = run(&["info", path_arg(&missing)]);
    assert_eq!(outcome.code, EXIT_FAILURE);
    assert!(outcome.err.starts_with("error: "), "{}", outcome.err);
    assert!(outcome.err.ends_with("does not exist\n"), "{}", outcome.err);
    assert_eq!(outcome.out, "");
}

#[test]
fn info_fails_when_stdout_is_closed() {
    let temp = TempProject::named("demo");
    let outcome = run_seams(
        &["info", path_arg(temp.path())],
        &FakeEnv::default(),
        &Seams::default(),
        &mut ClosedPipe,
    );
    assert_eq!(outcome.code, EXIT_FAILURE);
    assert!(
        outcome
            .err
            .starts_with("error: could not write the summary: "),
        "{}",
        outcome.err
    );
}

#[test]
fn the_bare_command_opens_the_start_page_with_its_window_options() {
    let before = Instant::now();
    let outcome = run(&["--debug-ui", "--exit-after-frames", "5"]);
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert_eq!(outcome.launches.len(), 1);
    let config = &outcome.launches[0];
    assert_eq!(config.project, None, "no project: the start page");
    assert!(config.debug_ui);
    assert_eq!(config.exit_after_frames, Some(5));
    assert!(!config.creator);
    assert!(config.launched_at >= before);
    assert!(config.launched_at <= Instant::now());
}

#[test]
fn the_bare_command_neither_reads_the_working_directory_nor_records_a_project() {
    let temp = TempProject::named("here");
    let outcome = run_in(&["--foreground"], &FakeEnv::at(temp.path()));
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert_eq!(outcome.launches[0].project, None);
    assert!(outcome.recents.is_empty());
    // With no working directory at all it still opens.
    assert_eq!(run(&[]).code, EXIT_OK);
}

#[test]
fn the_new_project_flag_opens_the_start_page_on_the_new_project_form() {
    let outcome = run(&["--new-project", "--wait"]);
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    let config = &outcome.launches[0];
    assert_eq!(config.project, None);
    assert!(config.creator, "on the start page this opens the form");
    let outcome = run(&["--new-project", "--debug-ui", "--detached"]);
    assert!(outcome.launches[0].debug_ui);
}

#[test]
fn the_new_project_flag_is_refused_beside_a_command() {
    for list in [
        ["--new-project", "open", "."].as_slice(),
        ["new", ".", "--new-project"].as_slice(),
        ["--new-project", "info"].as_slice(),
    ] {
        let outcome = run(list);
        assert_eq!(outcome.code, EXIT_USAGE, "{list:?}: {}", outcome.err);
        assert!(outcome.launches.is_empty(), "{list:?}");
    }
    let outcome = run(&["--new-project", "info"]);
    assert!(
        outcome.err.starts_with(
            "error: --new-project applies only to opening the start page; leave out the command"
        ),
        "{}",
        outcome.err
    );
}

#[test]
fn the_new_project_flag_is_not_advertised() {
    let help = run(&["--help"]).out;
    assert!(!help.contains("--new-project"), "{help}");
    assert!(help.contains("start page"), "{help}");
    assert!(help.contains("--debug-ui"), "{help}");
}

#[test]
fn open_launches_the_given_folder_with_default_options() {
    let temp = TempProject::named("demo");
    let outcome = run(&["open", path_arg(temp.path()), "--foreground"]);
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    let config = &outcome.launches[0];
    assert_eq!(config.project.as_ref().unwrap().name, "demo");
    assert!(!config.debug_ui);
    assert_eq!(config.exit_after_frames, None);
    assert_eq!(outcome.out, "");
    assert_eq!(outcome.err, "");
}

#[test]
fn open_takes_its_own_window_options() {
    let temp = TempProject::named("demo");
    let outcome = run(&["open", path_arg(temp.path()), "--debug-ui", "--foreground"]);
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert!(outcome.launches[0].debug_ui);
}

#[test]
fn open_fails_on_a_missing_folder_without_launching() {
    let temp = TempProject::new();
    let missing = temp.path().join("missing");
    let outcome = run(&["open", path_arg(&missing)]);
    assert_eq!(outcome.code, EXIT_FAILURE);
    assert!(outcome.err.ends_with("does not exist\n"), "{}", outcome.err);
    assert!(outcome.launches.is_empty());
}

#[test]
fn open_defaults_to_the_working_directory() {
    let temp = TempProject::named("here");
    let outcome = run_in(&["open", "--foreground"], &FakeEnv::at(temp.path()));
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert_eq!(
        outcome.launches[0].project,
        Some(Project::open(temp.path()).unwrap())
    );
}

#[test]
fn open_fails_without_a_working_directory() {
    let outcome = run(&["open"]);
    assert_eq!(outcome.code, EXIT_FAILURE);
    assert!(
        outcome
            .err
            .starts_with("error: could not read the current directory"),
        "{}",
        outcome.err
    );
    assert!(outcome.launches.is_empty());
}

#[test]
fn open_records_the_project_in_the_recents() {
    let temp = TempProject::named("demo");
    let outcome = run(&["--detached", "open", path_arg(temp.path())]);
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert_eq!(outcome.recents.len(), 1);
    assert_eq!(
        outcome.recents[0].path,
        Project::open(temp.path()).unwrap().root
    );
    assert_eq!(outcome.recents[0].name, "demo");
}

#[test]
fn a_project_that_cannot_open_is_not_recorded() {
    let temp = TempProject::new();
    let outcome = run(&["open", path_arg(&temp.path().join("missing"))]);
    assert_eq!(outcome.code, EXIT_FAILURE);
    assert!(outcome.recents.is_empty());
}

#[test]
fn the_window_opens_even_when_the_recents_cannot_be_saved() {
    let temp = TempProject::named("demo");
    let seams = Seams {
        recents_fail: true,
        ..Seams::default()
    };
    let outcome = run_seams(
        &["open", path_arg(temp.path()), "--foreground"],
        &FakeEnv::default(),
        &seams,
        &mut io::sink(),
    );
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert_eq!(outcome.launches.len(), 1);
    assert!(outcome.recents.is_empty());
}

#[test]
fn a_window_that_cannot_open_is_a_failure() {
    let temp = TempProject::named("demo");
    let seams = Seams {
        launch_fails: true,
        ..Seams::default()
    };
    let outcome = run_seams(
        &["open", path_arg(temp.path()), "--foreground"],
        &FakeEnv::default(),
        &seams,
        &mut io::sink(),
    );
    assert_eq!(outcome.code, EXIT_FAILURE);
    assert_eq!(
        outcome.err,
        "error: could not open the window: no display\n"
    );
    assert_eq!(outcome.launches.len(), 1);
}

fn run_with(list: &[&str], env: &FakeEnv, seams: Seams) -> Outcome {
    run_seams(list, env, &seams, &mut io::sink())
}

/// A service for `chat`: it sets up and opens a conversation.
fn conversing() -> FakeService {
    FakeService::new(
        |command| match command {
            Command::LoadSetup => vec![Event::Setup(ready_report())],
            Command::OpenConversation => vec![Event::ConversationOpened {
                conversation: ConversationId("conv_1".to_string()),
                messages: vec![crate::fakes::text(Role::Agent, "Welcome back.")],
                kind: ConversationKind::ProjectAgent,
            }],
            _ => Vec::new(),
        },
        Vec::new(),
    )
}

/// The new-project interview responds to the terminal start command.
fn creating() -> FakeService {
    FakeService::new(
        |command| match command {
            Command::LoadSetup => vec![Event::Setup(ready_report())],
            Command::StartCreator(CreatorMode::NewProject) => vec![Event::ConversationOpened {
                conversation: ConversationId("creator_1".to_string()),
                messages: vec![crate::fakes::text(Role::Agent, "What are you making?")],
                kind: ConversationKind::Creator(CreatorMode::NewProject),
            }],
            _ => Vec::new(),
        },
        Vec::new(),
    )
}

/// The ready report with OpenRouter's key in Leviath's keychain item.
fn keyed_report() -> polywright_core::setup::SetupReport {
    let mut report = ready_report();
    report.providers = vec![polywright_core::setup::ProviderReport {
        id: "openrouter".to_string(),
        name: "OpenRouter".to_string(),
        auth: polywright_core::capability::ProviderAuth::ApiKey,
        state: polywright_core::setup::ProviderCredential::Key {
            origin: KeyOrigin::LeviathKeychain,
        },
        is_default: true,
        is_ready_for_specialists: true,
    }];
    report
}

/// A service for `setup` and `key`: every request gets the ready report,
/// with OpenRouter's key found.
fn reporting() -> FakeService {
    FakeService::new(
        |command| match command {
            Command::CheckSetup | Command::StoreProviderKey { .. } => {
                vec![Event::Setup(keyed_report())]
            }
            Command::CheckAgentBlueprints => vec![Event::AgentBlueprints {
                rows: Err("Update Leviath".to_string()),
                installed: None,
            }],
            _ => Vec::new(),
        },
        Vec::new(),
    )
}

#[test]
fn chat_talks_to_the_service_on_the_given_folder() {
    let temp = TempProject::named("demo");
    let seams = Seams {
        stdin: b"/quit\n",
        service: conversing(),
        ..Seams::default()
    };
    let outcome = run_with(&["chat", path_arg(temp.path())], &FakeEnv::default(), seams);
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    let project = Project::open(temp.path()).unwrap();
    assert_eq!(outcome.started, std::slice::from_ref(&project));
    assert!(
        outcome.out.starts_with(&format!(
            "PolyWright chat: demo ({})\nSetup:\n",
            project.root.display()
        )),
        "{}",
        outcome.out
    );
    assert!(
        outcome.out.contains("agent: Welcome back.\n"),
        "{}",
        outcome.out
    );
    assert!(
        outcome.out.ends_with(crate::chat::PROMPT),
        "{}",
        outcome.out
    );
    assert_eq!(
        outcome.commands,
        [
            Command::LoadSetup,
            Command::OpenConversation,
            Command::LoadInbox,
            Command::LoadTasks,
            Command::ReadWorkspace,
        ]
    );
    assert!(outcome.launches.is_empty(), "chat never opens a window");
}

#[test]
fn chat_defaults_to_the_working_directory() {
    let temp = TempProject::named("here");
    let seams = Seams {
        service: conversing(),
        ..Seams::default()
    };
    let outcome = run_with(&["chat"], &FakeEnv::at(temp.path()), seams);
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert_eq!(outcome.started[0].name, "here");
}

#[test]
fn chat_on_a_missing_folder_starts_nothing() {
    let temp = TempProject::new();
    let missing = temp.path().join("missing");
    let outcome = run(&["chat", path_arg(&missing)]);
    assert_eq!(outcome.code, EXIT_FAILURE);
    assert!(outcome.err.ends_with("does not exist\n"), "{}", outcome.err);
    assert!(outcome.started.is_empty());
}

#[test]
fn chat_fails_when_stdout_is_closed() {
    let temp = TempProject::named("demo");
    let outcome = run_seams(
        &["chat", path_arg(temp.path())],
        &FakeEnv::default(),
        &Seams::default(),
        &mut ClosedPipe,
    );
    assert_eq!(outcome.code, EXIT_FAILURE);
    assert_eq!(
        outcome.err,
        "error: could not write the output: broken pipe\n"
    );
}

#[test]
fn chat_fails_when_the_service_stops() {
    let temp = TempProject::named("demo");
    let seams = Seams {
        service: FakeService::silent(vec![Step::Stop]),
        ..Seams::default()
    };
    let outcome = run_with(&["chat", path_arg(temp.path())], &FakeEnv::default(), seams);
    assert_eq!(outcome.code, EXIT_FAILURE);
    assert_eq!(
        outcome.err,
        format!("error: {}\n", crate::headless::SERVICE_STOPPED)
    );
}

/// A service whose reply streams in pieces, as run 8's did.
fn streaming() -> FakeService {
    let conversation = || ConversationId("conv_1".to_string());
    let turn = || polywright_core::TurnId("turn_1".to_string());
    FakeService::new(
        move |command| match command {
            Command::LoadSetup => vec![Event::Setup(ready_report())],
            Command::OpenConversation => vec![Event::ConversationOpened {
                conversation: conversation(),
                messages: Vec::new(),
                kind: ConversationKind::ProjectAgent,
            }],
            Command::SendMessage { .. } => {
                let mut events = vec![Event::TurnStarted {
                    conversation: conversation(),
                    turn: turn(),
                }];
                events.extend(["Created", " **Forest", " Temple**", "."].map(|piece| {
                    Event::ReplyDelta {
                        conversation: conversation(),
                        turn: turn(),
                        text: piece.to_string(),
                    }
                }));
                events.push(Event::TurnFinished {
                    conversation: conversation(),
                    turn: turn(),
                });
                events
            }
            _ => Vec::new(),
        },
        Vec::new(),
    )
}

#[test]
fn chat_and_new_cli_log_to_the_profile_s_file_with_or_without_a_terminal() {
    // In run 8 `new --cli` logged to the file and `chat` to stderr, among
    // what the user reads: one rule now, the file, for both, beside the
    // window's own.
    let file = LogTarget::File(PathBuf::from("/logs/polywright-chat.log"));
    for from_terminal in [true, false] {
        let temp = TempProject::named("demo");
        let seams = Seams {
            from_terminal,
            service: conversing(),
            ..Seams::default()
        };
        let outcome = run_with(&["chat", path_arg(temp.path())], &FakeEnv::default(), seams);
        assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
        assert_eq!(outcome.targets, std::slice::from_ref(&file), "chat");
        assert_eq!(outcome.err, "", "nothing is logged on stderr");

        let dir = temp.path().join("fresh");
        let seams = Seams {
            from_terminal,
            service: creating(),
            ..Seams::default()
        };
        let outcome = run_with(
            &["new", path_arg(&dir), "--cli"],
            &FakeEnv::default(),
            seams,
        );
        assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
        assert_eq!(outcome.targets, std::slice::from_ref(&file), "new --cli");
    }
    // With no log file on the system, a conversation logs on stderr.
    let temp = TempProject::named("demo");
    let seams = Seams {
        log_file: None,
        service: conversing(),
        ..Seams::default()
    };
    let outcome = run_with(&["chat", path_arg(temp.path())], &FakeEnv::default(), seams);
    assert_eq!(outcome.targets, [LogTarget::Stderr]);
    // Other commands keep logging on stderr.
    assert_eq!(run(&["info"]).targets, [LogTarget::Stderr]);
}

#[test]
fn a_conversation_asked_for_a_log_says_where_it_goes() {
    // `--log debug` on a chat printed nothing anywhere the user looked.
    let temp = TempProject::named("demo");
    let seams = Seams {
        service: conversing(),
        ..Seams::default()
    };
    let list = ["chat", path_arg(temp.path()), "--log", "debug"];
    let outcome = run_with(&list, &FakeEnv::default(), seams);
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert_eq!(outcome.err, "log: /logs/polywright-chat.log\n");
    // POLYWRIGHT_LOG asks the same way.
    let env = FakeEnv {
        log: Some("info".to_string()),
        ..FakeEnv::default()
    };
    let seams = Seams {
        service: conversing(),
        ..Seams::default()
    };
    let outcome = run_with(&["chat", path_arg(temp.path())], &env, seams);
    assert_eq!(outcome.err, "log: /logs/polywright-chat.log\n");
    // Logging to stderr already, it says nothing more.
    let seams = Seams {
        log_file: None,
        service: conversing(),
        ..Seams::default()
    };
    let outcome = run_with(&list, &FakeEnv::default(), seams);
    assert_eq!(outcome.err, "");
}

#[test]
fn chat_into_a_pipe_prints_a_reply_whole_and_into_a_terminal_streams_it() {
    for out_terminal in [false, true] {
        let temp = TempProject::named("demo");
        let seams = Seams {
            stdin: b"hello\n/quit\n",
            out_terminal,
            service: streaming(),
            ..Seams::default()
        };
        let outcome = run_with(&["chat", path_arg(temp.path())], &FakeEnv::default(), seams);
        assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
        assert!(
            outcome
                .out
                .contains("agent: Created **Forest Temple**.\nyou> "),
            "{}",
            outcome.out
        );
    }
}

#[test]
fn setup_json_prints_the_service_report() {
    let temp = TempProject::named("demo");
    let seams = Seams {
        service: reporting(),
        ..Seams::default()
    };
    let outcome = run_with(
        &["setup", path_arg(temp.path()), "--json"],
        &FakeEnv::default(),
        seams,
    );
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    let value: serde_json::Value = serde_json::from_str(&outcome.out).unwrap();
    assert_eq!(value["name"], "demo");
    assert_eq!(value["model_override"], "openai/gpt-4.1");
    assert_eq!(value["backend"]["state"], "ready");
    assert_eq!(value["connected"], true);
    assert_eq!(value["providers"][0]["id"], "openrouter");
    assert_eq!(
        outcome.commands,
        [Command::CheckSetup, Command::CheckAgentBlueprints]
    );
    assert_eq!(outcome.err, "");
}

#[test]
fn setup_prints_a_human_report_for_the_working_directory() {
    let temp = TempProject::named("here");
    let seams = Seams {
        service: reporting(),
        ..Seams::default()
    };
    let outcome = run_with(&["setup"], &FakeEnv::at(temp.path()), seams);
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert!(
        outcome.out.starts_with("here\n  path:     "),
        "{}",
        outcome.out
    );
    assert!(
        outcome.out.contains("  Leviath:  ready (lev 0.6.4)\n"),
        "{}",
        outcome.out
    );
}

#[test]
fn setup_fails_without_a_working_directory() {
    let outcome = run(&["setup"]);
    assert_eq!(outcome.code, EXIT_FAILURE);
    assert!(
        outcome
            .err
            .starts_with("error: could not read the current directory"),
        "{}",
        outcome.err
    );
    assert!(outcome.started.is_empty());
}

#[test]
fn key_stores_the_key_from_stdin_through_the_service() {
    let temp = TempProject::named("here");
    let seams = Seams {
        stdin: b"sk-test\n",
        service: reporting(),
        ..Seams::default()
    };
    let outcome = run_with(
        &["key", "--provider", "openrouter"],
        &FakeEnv::at(temp.path()),
        seams,
    );
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert_eq!(
        outcome.commands,
        [Command::StoreProviderKey {
            provider: "openrouter".to_string(),
            key: Secret::new("sk-test".to_string()),
        }]
    );
    assert_eq!(outcome.started[0].name, "here");
    assert_eq!(
        outcome.out,
        "Stored the OpenRouter key in Leviath; specialists can use it.\n"
    );
    assert!(!outcome.out.contains("sk-test"), "the key is never printed");
}

#[test]
fn key_forget_removes_the_key_through_the_service_reading_no_stdin() {
    let temp = TempProject::named("here");
    let forgetting = FakeService::new(
        |command| match command {
            Command::LoadSetup => vec![Event::Setup(keyed_report())],
            Command::ForgetKey(provider) => vec![
                Event::Setup(polywright_core::setup::SetupReport {
                    providers: Vec::new(),
                    ..keyed_report()
                }),
                Event::ProviderDone {
                    provider: provider.clone(),
                    note: None,
                },
            ],
            _ => Vec::new(),
        },
        Vec::new(),
    );
    let seams = Seams {
        terminal: true,
        service: forgetting,
        ..Seams::default()
    };
    let outcome = run_with(&["key", "--forget"], &FakeEnv::at(temp.path()), seams);
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert_eq!(
        outcome.commands,
        [
            Command::LoadSetup,
            Command::ForgetKey("openrouter".to_string())
        ]
    );
    assert_eq!(
        outcome.out,
        "Removed the OpenRouter key from Leviath and PolyWright.\n"
    );
    // Without a working directory, nothing starts.
    let outcome = run_with(&["key", "--forget"], &FakeEnv::default(), Seams::default());
    assert_eq!(outcome.code, EXIT_FAILURE);
    assert!(outcome.started.is_empty());
    // A sign-in provider has no key to forget.
    let outcome = run(&["key", "--forget", "--provider", "codex"]);
    assert_eq!(outcome.code, EXIT_USAGE);
    assert!(
        outcome.err.contains("connects with a sign-in"),
        "{}",
        outcome.err
    );
    assert!(outcome.started.is_empty());
}

#[test]
fn key_without_a_key_on_stdin_is_a_usage_error() {
    let outcome = run(&["key"]);
    assert_eq!(outcome.code, EXIT_USAGE);
    assert_eq!(outcome.err, format!("error: {}\n", key::KEY_USAGE));
    assert!(outcome.started.is_empty(), "nothing starts without a key");
}

#[test]
fn key_for_a_provider_not_offered_is_a_usage_error() {
    let seams = Seams {
        stdin: b"sk-test\n",
        ..Seams::default()
    };
    let outcome = run_with(&["key", "--provider", "meta"], &FakeEnv::default(), seams);
    assert_eq!(outcome.code, EXIT_USAGE);
    assert!(outcome.started.is_empty(), "nothing starts for it");
    assert!(!outcome.err.contains("meta"), "{}", outcome.err);
}

#[test]
fn key_refuses_a_terminal() {
    let seams = Seams {
        stdin: b"sk-test\n",
        terminal: true,
        ..Seams::default()
    };
    let outcome = run_with(&["key"], &FakeEnv::default(), seams);
    assert_eq!(outcome.code, EXIT_USAGE);
    assert_eq!(
        outcome.err,
        format!("error: {}\n", key::NOT_FROM_A_TERMINAL)
    );
}

#[test]
fn key_fails_without_a_working_directory() {
    let seams = Seams {
        stdin: b"sk-test\n",
        ..Seams::default()
    };
    let outcome = run_with(&["key"], &FakeEnv::default(), seams);
    assert_eq!(outcome.code, EXIT_FAILURE);
    assert!(outcome.started.is_empty());
}

#[test]
fn new_creates_the_folder_and_opens_the_project_creator() {
    let temp = TempProject::new();
    let dir = temp.path().join("fresh").join("app");
    let outcome = run(&["new", path_arg(&dir), "--exit-after-frames", "2"]);
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert!(dir.is_dir());
    let config = &outcome.launches[0];
    assert_eq!(config.project, Some(Project::open(&dir).unwrap()));
    assert!(config.creator);
    assert_eq!(config.exit_after_frames, Some(2));
    assert!(!config.debug_ui);
}

#[test]
fn new_accepts_an_existing_folder() {
    let temp = TempProject::named("existing").with_file("README.md", "");
    let outcome = run(&["new", path_arg(temp.path()), "--debug-ui", "--wait"]);
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert!(outcome.launches[0].creator);
    assert!(outcome.launches[0].debug_ui);
    assert_eq!(outcome.recents.len(), 1, "new projects are recorded too");
}

#[test]
fn new_cli_runs_the_creator_interview_and_prints_its_messages() {
    let temp = TempProject::new();
    let dir = temp.path().join("fresh").join("bakery");
    let seams = Seams {
        stdin: b"/quit\n",
        service: creating(),
        ..Seams::default()
    };
    let outcome = run_with(
        &["new", path_arg(&dir), "--cli"],
        &FakeEnv::default(),
        seams,
    );
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert!(dir.is_dir());
    assert!(outcome.launches.is_empty(), "--cli opened a window");
    assert!(outcome.out.contains("The Project Creator's interview"));
    assert!(outcome.out.contains("What are you making?"));
    assert!(
        outcome
            .commands
            .contains(&Command::StartCreator(CreatorMode::NewProject))
    );
    assert!(!outcome.commands.contains(&Command::OpenConversation));
}

/// A whole new project set up from a script: the keychain hint and the
/// retired-rules note come before the setup report; accepting the proposal
/// starts setting up, whose media step holds on a model request; the
/// script allows the web search and approves the script it finds; setting
/// up then finishes.
fn setting_up() -> FakeService {
    use polywright_core::capability::{
        CapabilityStatus, ConnectHow, ContentNeed, Direction, ModelRoute, ScoutFinding,
    };
    use polywright_core::progress::Doing;
    use polywright_core::worker::NoticeLevel;
    use polywright_core::{CapabilityRequestId, CreationProgress, CreationStep, StepState, TurnId};
    let creator = ConversationId("creator_1".to_string());
    let request = CapabilityRequestId("cap_1".to_string());
    let progress = |step, state| {
        Event::CreationProgress(CreationProgress {
            step,
            state,
            detail: None,
            retries: Vec::new(),
        })
    };
    let notice = |text: &str| Event::Notice {
        level: NoticeLevel::Info,
        text: text.to_string(),
    };
    let script = ConnectHow::Script {
        name: "acme".to_string(),
        source: "fn inference(state, request) { () }".to_string(),
        base_url: None,
        models: vec!["tune-1".to_string()],
        needs_key: false,
        steps: Vec::new(),
    };
    let (asked, found) = (request.clone(), request.clone());
    FakeService::new(
        move |command| match command {
            Command::LoadSetup => vec![
                notice(
                    "Reading the Meta key from the keychain (dev.leviath.lev): approve the \
                     macOS prompt if one appears.",
                ),
                notice("PolyWright no longer keeps routing rules of its own."),
            ],
            Command::StartCreator(CreatorMode::NewProject) => vec![Event::ConversationOpened {
                conversation: creator.clone(),
                messages: vec![crate::fakes::text(Role::Agent, "What are you making?")],
                kind: ConversationKind::Creator(CreatorMode::NewProject),
            }],
            Command::SendMessage { .. } => vec![
                Event::TurnStarted {
                    conversation: creator.clone(),
                    turn: TurnId("turn_1".to_string()),
                },
                Event::TurnFinished {
                    conversation: creator.clone(),
                    turn: TurnId("turn_1".to_string()),
                },
                progress(CreationStep::SaveConfig, StepState::Done),
                progress(CreationStep::Jobs, StepState::Running),
                Event::CreationDoing {
                    step: CreationStep::Jobs,
                    doing: Doing {
                        stage: Some("build".to_string()),
                        tool: Some("write_file".to_string()),
                    },
                },
                Event::CapabilityNeeded {
                    request: asked.clone(),
                    for_what: "Theme composer".to_string(),
                    needs: vec![ContentNeed {
                        mime: "audio/*".to_string(),
                        direction: Direction::Write,
                        why: String::new(),
                        purpose: Some("music".to_string()),
                    }],
                    status: CapabilityStatus::Unknown,
                    holds: None,
                },
            ],
            Command::AllowWebResearch { .. } => vec![Event::ScoutStarted {
                request: found.clone(),
            }],
            Command::ApproveScript { approve: true, .. } => vec![
                Event::CapabilityResolved {
                    request: found.clone(),
                    route: ModelRoute {
                        provider: "acme".to_string(),
                        model: "tune-1".to_string(),
                    },
                },
                progress(CreationStep::Jobs, StepState::Done),
                Event::CreationFinished {
                    conversation: ConversationId("agent_1".to_string()),
                    made: Vec::new(),
                },
            ],
            _ => Vec::new(),
        },
        vec![
            Step::Emit(vec![Event::Setup(ready_report())]),
            Step::Emit(vec![Event::ScoutFinished {
                request,
                unconnected: None,
                finding: Some(ScoutFinding {
                    summary: "Acme makes music.".to_string(),
                    how: script,
                    sources: Vec::new(),
                    serves: vec!["music".to_string()],
                }),
            }]),
        ],
    )
}

#[test]
fn new_cli_scripts_a_whole_setup_and_leaves_once_it_is_over() {
    let temp = TempProject::new();
    let dir = temp.path().join("tune");
    let seams = Seams {
        stdin: b"a music game\n/research\n/script approve 1\n",
        service: setting_up(),
        ..Seams::default()
    };
    let outcome = run_with(
        &["new", path_arg(&dir), "--cli"],
        &FakeEnv::default(),
        seams,
    );
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    let out = &outcome.out;
    for expected in [
        "note: Reading the Meta key from the keychain (dev.leviath.lev): approve the macOS \
         prompt if one appears.\n",
        "note: PolyWright no longer keeps routing rules of its own.\nSetup:\n",
        "setup: Save the configuration: done\nsetup: Jobs: running\n  Jobs: Building, \
         writing files\n",
        "model request 1, for Theme composer: needs a model that can write audio/* for music.\n",
        "/research 1 lets PolyWright search the web for one",
        "model request 1: searching the web for a model...\n",
        "model request 1: the web search found: Acme makes music.\n  Provider: acme; models: \
         tune-1; serves: music; Rhai script: needed.\n",
        "/script approve 1 runs it;",
        "model request 1 met: tune-1.\n",
        "Setup finished (workspace ready):\n  Save the configuration: done\n  Jobs: done\n",
        crate::chat::state::SET_UP,
    ] {
        assert!(out.contains(expected), "{expected:?} not in:\n{out}");
    }
    let commands = outcome.commands;
    assert!(commands.contains(&Command::AllowWebResearch {
        request: polywright_core::CapabilityRequestId("cap_1".to_string()),
        allow: true,
        brave_key: None,
    }));
    assert!(commands.contains(&Command::ApproveScript {
        request: polywright_core::CapabilityRequestId("cap_1".to_string()),
        approve: true,
    }));
}

#[test]
fn new_cli_fails_plainly_when_its_folder_or_output_fails() {
    // The folder can't be made: a file stands in its way.
    let temp = TempProject::new().with_file("file", "");
    let blocked = temp.path().join("file").join("app");
    let outcome = run(&["new", path_arg(&blocked), "--cli"]);
    assert_eq!(outcome.code, EXIT_FAILURE);
    assert!(
        outcome
            .err
            .starts_with(&format!("error: could not create {}: ", blocked.display())),
        "{}",
        outcome.err
    );
    // Output that can't be written ends it.
    let dir = temp.path().join("fresh");
    let closed = run_seams(
        &["new", path_arg(&dir), "--cli"],
        &FakeEnv::default(),
        &Seams::default(),
        &mut ClosedPipe,
    );
    assert_eq!(closed.code, EXIT_FAILURE);
    assert_eq!(
        closed.err,
        "error: could not write the output: broken pipe\n"
    );
}

#[test]
fn new_fails_when_the_folder_cannot_be_created() {
    let temp = TempProject::new().with_file("file", "");
    let dir = temp.path().join("file").join("app");
    let outcome = run(&["new", path_arg(&dir)]);
    assert_eq!(outcome.code, EXIT_FAILURE);
    assert!(
        outcome
            .err
            .starts_with(&format!("error: could not create {}: ", dir.display())),
        "{}",
        outcome.err
    );
    assert!(outcome.launches.is_empty());
}

#[test]
fn new_needs_a_folder() {
    let outcome = run(&["new"]);
    assert_eq!(outcome.code, EXIT_USAGE);
    assert!(outcome.err.contains("<DIR>"), "{}", outcome.err);
}

#[test]
fn open_never_starts_the_creator() {
    let temp = TempProject::named("demo");
    let outcome = run(&["open", path_arg(temp.path()), "--foreground"]);
    assert!(!outcome.launches[0].creator);
}

#[test]
fn the_new_commands_have_help() {
    for (command, needle) in [
        ("chat", "/answer N|TEXT"),
        ("chat", "/research [N] [key]"),
        ("new", "/script approve|decline [N]"),
        ("setup", "--json"),
        ("key", "--provider"),
        ("key", "--forget"),
        ("new", "<DIR>"),
    ] {
        let outcome = run(&[command, "--help"]);
        assert_eq!(outcome.code, EXIT_OK, "{command}");
        assert!(outcome.out.contains(needle), "{command}: {}", outcome.out);
    }
    let new_help = run(&["new", "--help"]);
    assert!(new_help.out.contains("--cli"), "{}", new_help.out);
}

#[test]
fn a_usage_error_names_itself() {
    let error = UsageError("pipe a key in".to_string());
    assert_eq!(error.to_string(), "pipe a key in");
    let source: &dyn std::error::Error = &error;
    assert!(source.source().is_none());
}

#[test]
fn chat_in_a_terminal_reads_stdin_on_its_own_thread() {
    // When the reader hands `/quit` over is up to its thread: during the
    // opening's waits, or at the first prompt. Either way the session ends
    // cleanly, having sent no more than the opening.
    let temp = TempProject::named("demo");
    let seams = Seams {
        stdin: b"/quit\nnever read\n",
        terminal: true,
        service: conversing(),
        ..Seams::default()
    };
    let outcome = run_with(&["chat", path_arg(temp.path())], &FakeEnv::default(), seams);
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    let opening = [
        Command::LoadSetup,
        Command::OpenConversation,
        Command::LoadInbox,
        Command::LoadTasks,
        Command::ReadWorkspace,
    ];
    assert!(
        opening.starts_with(&outcome.commands),
        "{:?}",
        outcome.commands
    );
}

#[test]
fn key_sends_only_the_store_never_a_check_again() {
    let temp = TempProject::named("here");
    let seams = Seams {
        stdin: b"sk-test\n",
        service: reporting(),
        ..Seams::default()
    };
    let outcome = run_with(&["key"], &FakeEnv::at(temp.path()), seams);
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert!(
        !outcome.commands.contains(&Command::LoadSetup)
            && !outcome.commands.contains(&Command::CheckSetup),
        "{:?}",
        outcome.commands
    );
}

#[test]
fn surface_test_reports_and_succeeds_only_when_the_client_passes() {
    let passed = run(&[
        "surface-test",
        "--size",
        "64x48",
        "--frames",
        "2",
        "--echo",
        "--",
        "fake",
        "--echo",
    ]);
    assert_eq!(passed.code, EXIT_OK, "{}", passed.err);
    assert!(passed.out.contains("handshake"), "{}", passed.out);
    let failed = run(&["surface-test", "--", "missing-app"]);
    assert_eq!(failed.code, EXIT_FAILURE);
    assert_eq!(
        failed.err,
        "error: missing-app failed the app view conformance test\n"
    );
    let shapeless = run(&["surface-test", "--size", "big", "--", "fake"]);
    assert_eq!(shapeless.code, EXIT_USAGE);
    let nothing = run(&["surface-test"]);
    assert_eq!(nothing.code, EXIT_USAGE);
}

#[test]
fn models_mcp_serves_the_agent_creators_model_tools() {
    let temp = tempfile::tempdir().unwrap();
    let dir = path_arg(temp.path());
    let seams = Seams {
        stdin: b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n",
        ..Seams::default()
    };
    let args = ["models-mcp", "--desk", dir];
    let outcome = run_with(&args, &FakeEnv::default(), seams);
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert!(outcome.out.contains("\"find_models\""), "{}", outcome.out);
    assert!(
        outcome.out.contains("\"register_mime_type\""),
        "{}",
        outcome.out
    );
    let unreadable = Seams {
        stdin: b"\xff\n",
        ..Seams::default()
    };
    let failed = run_with(&args, &FakeEnv::default(), unreadable);
    assert_eq!(failed.code, EXIT_FAILURE, "{}", failed.err);
    let help = run(&["--help"]);
    assert!(!help.out.contains("models-mcp"), "hidden: {}", help.out);
}

#[test]
fn context_mcp_serves_the_store_to_a_run() {
    let temp = tempfile::tempdir().unwrap();
    let dir = path_arg(temp.path());
    let seams = Seams {
        stdin: b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n",
        ..Seams::default()
    };
    let args = ["context-mcp", "--project", dir, "--run", "task_1"];
    let outcome = run_with(&args, &FakeEnv::default(), seams);
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    // A run with no desk is served the reads only.
    assert!(outcome.out.contains("\"read_item\""), "{}", outcome.out);
    assert!(
        !outcome.out.contains("\"propose_create\""),
        "{}",
        outcome.out
    );
    let unreadable = Seams {
        stdin: b"\xff\n",
        ..Seams::default()
    };
    let failed = run_with(&args, &FakeEnv::default(), unreadable);
    assert_eq!(failed.code, EXIT_FAILURE, "{}", failed.err);
    let help = run(&["--help"]);
    assert!(!help.out.contains("context-mcp"), "hidden: {}", help.out);
}

#[path = "run_window_tests.rs"]
mod window;

#[path = "run_profile_tests.rs"]
mod sandbox;
