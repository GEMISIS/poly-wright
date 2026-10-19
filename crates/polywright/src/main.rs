//! The `polywright` binary: the composition root that wires real I/O (streams,
//! environment, logger, audio device, eframe) and the real service parts
//! (project store, git, settings file, OS credential store, Leviath, Meta's
//! API) into the tested library. Excluded from the coverage gate, so it stays
//! thin. No `windows_subsystem` attribute: it would detach the one binary
//! from the console on Windows and swallow the CLI's output.

use std::ffi::OsString;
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
    detach, logging, run_from,
};
use polywright_core::recents::FileRecentsStore;
use polywright_core::settings::FileSettingsStore;
use polywright_core::store::FsStateStore;
use polywright_core::vcs::GitVcs;
use polywright_core::{Project, Repaint};
use polywright_leviath::{LeviathBackend, LeviathParts};
use polywright_llm::{KeyringCredentials, MetaReasoner};
use polywright_project_agent::{ServiceParts, ViewValidator};
use polywright_ui::{APP_NAME, LaunchConfig, NativeMenu, PolyWrightApp, Services, native_options};

fn main() -> ExitCode {
    // Dropped last, once every service has shut down: queued log lines reach
    // stderr before the process exits.
    let _logs = logging::FlushOnDrop;
    // Every service runs on one of these threads. Once `run_from` returns,
    // every link is gone (a headless command drops its own; the window's app
    // is dropped before `run_native` returns), so each service is shutting
    // its backend down, and Leviath's sidecar with it: wait for that.
    let services = Arc::new(ServiceThreads::default());
    let code = run(&services);
    services.join(SHUTDOWN_TIMEOUT);
    ExitCode::from(code)
}

fn run(services: &Arc<ServiceThreads>) -> u8 {
    let (mut out, mut err) = (std::io::stdout(), std::io::stderr());
    let stdin = std::io::stdin();
    let stdin_is_terminal = stdin.is_terminal();
    // Headless commands wait on this bell; the service rings it where the
    // window would repaint, and `chat` rings it for each line typed.
    let bell = Doorbell::default();
    let run_service =
        |request: ServiceRequest| services.spawn(service_parts(request.project), bell.repaint());
    let wait = || bell.wait(POLL_INTERVAL);
    let launch = |cfg: LaunchConfig| launch_gui(cfg, Arc::clone(services));
    let exe = launcher::program_path(std::env::current_exe());
    let detach = |args: &[OsString]| Ok(detach::spawn(&exe, args)?);
    let recents = launcher::recents_store(FileRecentsStore::default_path());
    let host = Host {
        out: &mut out,
        err: &mut err,
        stdin: Box::new(BufReader::new(stdin)),
        stdin_is_terminal,
        env: &SystemEnv,
        install_logging: &logging::install_for,
        log_file: logging::default_log_file(),
        launch_gui: &launch,
        detach: &detach,
        dev_build: cfg!(debug_assertions),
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
/// folder dialog, this program for new windows, the OS credential store, and
/// Leviath's own preflight for the task runner.
fn launcher_parts() -> LauncherParts {
    LauncherParts {
        recents: launcher::recents_store(FileRecentsStore::default_path()),
        settings: launcher::settings_store(FileSettingsStore::default_path()),
        picker: Arc::new(RfdPicker),
        spawner: Arc::new(SystemSpawner::default()),
        exe: launcher::program_path(std::env::current_exe()),
        os: std::env::consts::OS,
        now: SystemTime::now,
        credentials: Arc::new(KeyringCredentials::system()),
        task_runner: Arc::new(|| polywright_leviath::check_now(&LeviathParts::system())),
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

/// Open the window, starting each project's service on `services` as the
/// window opens it. `run_native` drops the app, and with it every service's
/// link, before it returns; `main` then waits for the services to shut down.
fn launch_gui(cfg: LaunchConfig, services: Arc<ServiceThreads>) -> anyhow::Result<()> {
    let players: PlayerSlot = Arc::new(OnceLock::new());
    open_audio(Arc::clone(&players));
    let cues = audio_out::cue_sink(players);
    let options = native_options(&cfg);
    let app: eframe::AppCreator<'_> = Box::new(move |cc| {
        let ctx = cc.egui_ctx.clone();
        let repaint: Repaint = Arc::new({
            let ctx = ctx.clone();
            move || ctx.request_repaint()
        });
        // The launcher runs on its own thread, which stops when the app,
        // which holds this link, is dropped.
        let launcher = services.spawn_launcher(launcher_parts(), repaint);
        let threads = Arc::clone(&services);
        let open_project = Box::new(move |project: Project| {
            let ctx = ctx.clone();
            let repaint: Repaint = Arc::new(move || ctx.request_repaint());
            threads.spawn(service_parts(project), repaint)
        });
        let services = Services {
            launcher,
            open_project,
            native_menu: native_menu(&cc.egui_ctx),
        };
        let app = PolyWrightApp::new(&cc.egui_ctx, cc.storage, cfg, services, cues);
        Ok(Box::new(app))
    });
    // `eframe::Error` is neither Send nor Sync, so it is carried as text.
    eframe::run_native(APP_NAME, options, app).map_err(|e| anyhow::anyhow!("{e}"))
}

/// The system menu bar on macOS. Windows and Linux draw the menus in the
/// window instead, so they have none.
#[cfg(target_os = "macos")]
fn native_menu(ctx: &eframe::egui::Context) -> Option<Box<dyn NativeMenu>> {
    Some(Box::new(mac_menu::MacMenu::new(ctx.clone())))
}

/// The system menu bar on macOS. Windows and Linux draw the menus in the
/// window instead, so they have none.
#[cfg(not(target_os = "macos"))]
fn native_menu(_ctx: &eframe::egui::Context) -> Option<Box<dyn NativeMenu>> {
    None
}

/// The macOS menu bar, through `muda`: the app's menu model rebuilt as an
/// NSMenu whenever it changes, and each chosen item handed back to the app
/// as its `MenuAction`. There is no Edit menu: its key equivalents would
/// take Cmd+C and Cmd+V away from the text fields.
#[cfg(target_os = "macos")]
mod mac_menu {
    use std::collections::HashMap;
    use std::sync::mpsc::{self, Receiver};

    use muda::accelerator::Accelerator;
    use muda::{CheckMenuItem, MenuId, PredefinedMenuItem, Submenu};
    use polywright_ui::menu::accelerator;
    use polywright_ui::{Menu, MenuAction, MenuItem, NativeMenu, StandardItem};

    /// The menu bar shown, and what each of its items does.
    pub(crate) struct MacMenu {
        /// The bar; it must outlive its time in NSApp's main menu.
        bar: Option<muda::Menu>,
        /// Each item's command, by its id.
        actions: HashMap<MenuId, MenuAction>,
        /// The ids of the items chosen, from muda's handler.
        chosen: Receiver<MenuId>,
    }

    impl MacMenu {
        /// A menu bar that wakes the window whenever an item is chosen.
        pub(crate) fn new(ctx: eframe::egui::Context) -> Self {
            let (sender, chosen) = mpsc::channel();
            muda::MenuEvent::set_event_handler(Some(move |event: muda::MenuEvent| {
                if sender.send(event.id).is_ok() {
                    ctx.request_repaint();
                }
            }));
            Self {
                bar: None,
                actions: HashMap::new(),
                chosen,
            }
        }
    }

    impl NativeMenu for MacMenu {
        fn sync(&mut self, menus: &[Menu]) {
            let bar = muda::Menu::new();
            let mut actions = HashMap::new();
            for menu in menus {
                let submenu = build(menu, &mut actions);
                if let Err(e) = bar.append(&submenu) {
                    tracing::warn!("could not add the {} menu: {e}", menu.label);
                }
                match menu.label.as_str() {
                    "Window" => submenu.set_as_windows_menu_for_nsapp(),
                    "Help" => submenu.set_as_help_menu_for_nsapp(),
                    _ => {}
                }
            }
            bar.init_for_nsapp();
            let count = menus.len();
            tracing::debug!(count, "the menu bar was updated");
            self.bar = Some(bar);
            self.actions = actions;
        }

        fn take_actions(&mut self) -> Vec<MenuAction> {
            self.chosen
                .try_iter()
                .filter_map(|id| self.actions.get(&id).cloned())
                .collect()
        }
    }

    /// `menu` as a submenu, recording each command's id in `actions`.
    fn build(menu: &Menu, actions: &mut HashMap<MenuId, MenuAction>) -> Submenu {
        let submenu = Submenu::new(escape(&menu.label), true);
        for item in &menu.items {
            let added = match item {
                MenuItem::Action {
                    label,
                    action,
                    shortcut,
                    enabled,
                    checked,
                } => {
                    let id = MenuId::new(format!("polywright-{}", actions.len()));
                    actions.insert(id.clone(), action.clone());
                    let keys = shortcut
                        .and_then(|shortcut| accelerator(&shortcut).parse::<Accelerator>().ok());
                    match checked {
                        Some(on) => submenu.append(&CheckMenuItem::with_id(
                            id,
                            escape(label),
                            *enabled,
                            *on,
                            keys,
                        )),
                        None => submenu.append(&muda::MenuItem::with_id(
                            id,
                            escape(label),
                            *enabled,
                            keys,
                        )),
                    }
                }
                MenuItem::Standard(StandardItem::Hide) => {
                    submenu.append(&PredefinedMenuItem::hide(None))
                }
                MenuItem::Standard(StandardItem::HideOthers) => {
                    submenu.append(&PredefinedMenuItem::hide_others(None))
                }
                MenuItem::Standard(StandardItem::ShowAll) => {
                    submenu.append(&PredefinedMenuItem::show_all(None))
                }
                MenuItem::Submenu(inner) => submenu.append(&build(inner, actions)),
                MenuItem::Separator => submenu.append(&PredefinedMenuItem::separator()),
            };
            if let Err(e) = added {
                tracing::warn!("could not add a menu item: {e}");
            }
        }
        submenu
    }

    /// `text` with its ampersands doubled, since muda reads one as a
    /// mnemonic marker.
    fn escape(text: &str) -> String {
        text.replace('&', "&&")
    }
}
