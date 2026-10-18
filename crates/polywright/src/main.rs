//! The `polywright` binary: the composition root that wires real I/O (streams,
//! environment, logger, audio device, eframe) and the real service parts
//! (project store, git, settings file, OS credential store, Leviath, Meta's
//! API) into the tested library. Excluded from the coverage gate, so it stays
//! thin. No `windows_subsystem` attribute: it would detach the one binary
//! from the console on Windows and swallow the CLI's output.

use std::io::{BufReader, IsTerminal};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, OnceLock};
use std::time::SystemTime;

use polywright::audio_out::{self, PlayerSlot};
use polywright::launcher::{self, FolderPicker, LauncherParts, SystemSpawner};
use polywright::parts::{self, Makers};
use polywright::{
    Doorbell, Host, POLL_INTERVAL, SHUTDOWN_TIMEOUT, ServiceRequest, ServiceThreads, SystemEnv,
    logging, run_from,
};
use polywright_core::recents::FileRecentsStore;
use polywright_core::settings::FileSettingsStore;
use polywright_core::store::FsStateStore;
use polywright_core::vcs::GitVcs;
use polywright_core::{Project, Repaint};
use polywright_leviath::LeviathBackend;
use polywright_llm::{KeyringCredentials, MetaReasoner};
use polywright_project_agent::{ServiceParts, ViewValidator};
use polywright_ui::{APP_NAME, LaunchConfig, PolyWrightApp, native_options};

fn main() -> ExitCode {
    // Dropped last, once every service has shut down: queued log lines reach
    // stderr before the process exits.
    let _logs = logging::FlushOnDrop;
    // Every service runs on one of these threads. Once `run_from` returns,
    // every link is gone (a headless command drops its own; the window's app
    // is dropped before `run_native` returns), so each service is shutting
    // its backend down, and Leviath's sidecar with it: wait for that.
    let services = ServiceThreads::default();
    let code = run(&services);
    services.join(SHUTDOWN_TIMEOUT);
    ExitCode::from(code)
}

fn run(services: &ServiceThreads) -> u8 {
    let (mut out, mut err) = (std::io::stdout(), std::io::stderr());
    let stdin = std::io::stdin();
    let stdin_is_terminal = stdin.is_terminal();
    // Headless commands wait on this bell; the service rings it where the
    // window would repaint, and `chat` rings it for each line typed.
    let bell = Doorbell::default();
    let run_service =
        |request: ServiceRequest| services.spawn(service_parts(request.project), bell.repaint());
    let wait = || bell.wait(POLL_INTERVAL);
    let launch = |cfg: LaunchConfig| launch_gui(cfg, services);
    let recents = launcher::recents_store(FileRecentsStore::default_path());
    let host = Host {
        out: &mut out,
        err: &mut err,
        stdin: Box::new(BufReader::new(stdin)),
        stdin_is_terminal,
        env: &SystemEnv,
        install_logging: &logging::install,
        launch_gui: &launch,
        recents: &*recents,
        run_service: &run_service,
        wait: &wait,
        wake: bell.repaint(),
    };
    run_from(std::env::args_os().collect(), host)
}

/// The real service parts for `project`.
fn service_parts(project: Project) -> ServiceParts {
    let validate_view: ViewValidator = Arc::new(|view| {
        polywright_a2ui::parse(view)
            .and_then(|surface| polywright_a2ui::render(&surface).map(|_| ()))
            .map_err(|e| e.to_string())
    });
    let makers = Makers {
        store: &|root| Arc::new(FsStateStore::new(root)),
        vcs: &|root| Arc::new(GitVcs::new(root)),
        settings_path: FileSettingsStore::default_path(),
        file_settings: &|path| Arc::new(FileSettingsStore::at(path)),
        credentials: &|| Arc::new(KeyringCredentials::system()),
        backend: &|config| Arc::new(LeviathBackend::new(config)),
        reasoner: &|credentials, settings, base_url| {
            Arc::new(MetaReasoner::new(credentials, settings, base_url))
        },
        catalog: &polywright_agents::catalog,
        validate_view,
    };
    parts::build(project, &SystemEnv, makers)
}

/// The system's folder dialog. `rfd` shows the native one on macOS and Windows,
/// and goes through the desktop portal on Linux. The launcher calls this on its
/// own thread, so the window never waits for the dialog.
struct RfdPicker;

impl FolderPicker for RfdPicker {
    fn pick_folder(&self, title: &str, start: &Path) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_title(title)
            .set_directory(start)
            .pick_folder()
    }
}

/// The real launcher: its files in the user's config directory, the system's
/// folder dialog, and this program for new windows.
fn launcher_parts() -> LauncherParts {
    LauncherParts {
        recents: launcher::recents_store(FileRecentsStore::default_path()),
        settings: launcher::settings_store(FileSettingsStore::default_path()),
        picker: Arc::new(RfdPicker),
        spawner: Arc::new(SystemSpawner::default()),
        exe: launcher::program_path(std::env::current_exe()),
        os: std::env::consts::OS,
        now: SystemTime::now,
    }
}

/// Open the default output and render the cues on their own thread, so a
/// slow or Bluetooth device and the synthesis never delay the window, and keep
/// the device open; until the player is published, cues are dropped.
fn open_audio(players: PlayerSlot) {
    let opener = move || match rodio::DeviceSinkBuilder::open_default_sink() {
        Ok(sink) => {
            audio_out::publish_player(&players, sink.mixer().clone());
            loop {
                std::thread::park(); // `sink` must outlive every cue.
            }
        }
        Err(e) => tracing::warn!("no audio output, so cues are silent: {e:?}"),
    };
    let thread = std::thread::Builder::new().name("polywright-audio".to_string());
    if let Err(e) = thread.spawn(opener) {
        tracing::warn!("could not start the audio thread, so cues are silent: {e}");
    }
}

/// Open the window on a service from `services`. `run_native` drops the app,
/// and with it the service's link, before it returns; `main` then waits for
/// the service to shut down.
fn launch_gui(cfg: LaunchConfig, services: &ServiceThreads) -> anyhow::Result<()> {
    let players: PlayerSlot = Arc::new(OnceLock::new());
    open_audio(Arc::clone(&players));
    let cues = audio_out::cue_sink(players);
    let options = native_options(&cfg);
    let app: eframe::AppCreator<'_> = Box::new(move |cc| {
        let ctx = cc.egui_ctx.clone();
        let repaint: Repaint = Arc::new(move || ctx.request_repaint());
        // The launcher is built and held ready, on its own thread, which stops
        // when this link is dropped. NOT WIRED YET: the integration lead passes
        // it to the app as `Services { launcher, .. }` once `PolyWrightApp::new`
        // takes `Services`, and starts a project's service from the app's
        // `open_project` instead of here. Until then the start page has nobody
        // to talk to, so a window with no project cannot open (see below).
        let _launcher = services.spawn_launcher(launcher_parts(), Arc::clone(&repaint));
        let Some(project) = cfg.project.clone() else {
            return Err("the start page is not wired into the window yet".into());
        };
        let link = services.spawn(service_parts(project), repaint);
        let app = PolyWrightApp::new(&cc.egui_ctx, cc.storage, cfg, link, cues);
        Ok(Box::new(app))
    });
    // `eframe::Error` is neither Send nor Sync, so it is carried as text.
    eframe::run_native(APP_NAME, options, app).map_err(|e| anyhow::anyhow!("{e}"))
}
