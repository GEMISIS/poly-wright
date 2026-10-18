//! The `polywright` binary: the composition root that wires real I/O (streams,
//! environment, logger, audio device, eframe) and the real service parts
//! (project store, git, settings file, OS credential store, Leviath, Meta's
//! API) into the tested library. Excluded from the coverage gate, so it stays
//! thin. No `windows_subsystem` attribute: it would detach the one binary
//! from the console on Windows and swallow the CLI's output.

use std::io::IsTerminal;
use std::process::ExitCode;
use std::sync::{Arc, OnceLock};

use polywright::audio_out::{self, PlayerSlot};
use polywright::parts::{self, Makers};
use polywright::{Doorbell, Host, POLL_INTERVAL, ServiceRequest, SystemEnv, logging, run_from};
use polywright_core::settings::FileSettingsStore;
use polywright_core::store::FsStateStore;
use polywright_core::vcs::GitVcs;
use polywright_core::{Project, Repaint};
use polywright_leviath::LeviathBackend;
use polywright_llm::{KeyringCredentials, MetaReasoner};
use polywright_project_agent::{ServiceParts, ViewValidator, spawn_service};
use polywright_ui::{APP_NAME, LaunchConfig, PolyWrightApp, native_options};

fn main() -> ExitCode {
    // Dropped last, once `run_from` has returned: queued log lines reach
    // stderr before the process exits.
    let _logs = logging::FlushOnDrop;
    let (mut out, mut err) = (std::io::stdout(), std::io::stderr());
    let stdin = std::io::stdin();
    let stdin_is_terminal = stdin.is_terminal();
    let mut input = stdin.lock();
    // Headless commands wait on this bell; the service rings it where the
    // window would repaint.
    let bell = Doorbell::default();
    let run_service =
        |request: ServiceRequest| spawn_service(service_parts(request.project), bell.repaint());
    let wait = || bell.wait(POLL_INTERVAL);
    let host = Host {
        out: &mut out,
        err: &mut err,
        stdin: &mut input,
        stdin_is_terminal,
        env: &SystemEnv,
        install_logging: &logging::install,
        launch_gui: &launch_gui,
        run_service: &run_service,
        wait: &wait,
    };
    ExitCode::from(run_from(std::env::args_os().collect(), host))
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

fn launch_gui(cfg: LaunchConfig) -> anyhow::Result<()> {
    let players: PlayerSlot = Arc::new(OnceLock::new());
    open_audio(Arc::clone(&players));
    let cues = audio_out::cue_sink(players);
    let options = native_options(&cfg);
    let app: eframe::AppCreator<'_> = Box::new(move |cc| {
        let ctx = cc.egui_ctx.clone();
        let repaint: Repaint = Arc::new(move || ctx.request_repaint());
        let link = spawn_service(service_parts(cfg.project.clone()), repaint);
        let app = PolyWrightApp::new(&cc.egui_ctx, cc.storage, cfg, link, cues);
        Ok(Box::new(app))
    });
    // `eframe::Error` is neither Send nor Sync, so it is carried as text.
    eframe::run_native(APP_NAME, options, app).map_err(|e| anyhow::anyhow!("{e}"))
}
