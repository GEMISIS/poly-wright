//! The `polywright` binary: the composition root that wires real I/O (streams,
//! environment, logger, audio device, eframe) and the real service parts
//! (project store, git, settings file, OS credential store, Leviath, and the
//! Project Agent on Leviath's providers) into the tested library, each in the
//! profile the command line names
//! (the real installation, or the sandbox: see `polywright::profile`).
//! Excluded from the coverage gate, so it stays thin.
//!
//! No `windows_subsystem` attribute: it would detach the one binary from the
//! console on Windows and swallow the CLI's output. The Start Menu runs the
//! `polywright-app` launcher instead, which starts this program with no
//! console (`polywright::detach::launch_app`).

use std::ffi::OsString;
use std::io::{BufReader, IsTerminal};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, OnceLock};
use std::time::SystemTime;

use polywright::audio_out::{self, PlayerSlot, TrackSlot};
use polywright::launcher::{self, FolderPicker, LauncherParts, SystemSpawner};
use polywright::notify::OsNotifier;
use polywright::parts::{self, Makers};
use polywright::profile::{SandboxTools, leviath_isolation};
use polywright::report::{self, ReportParts, SystemFacts};
use polywright::{
    Doorbell, Host, POLL_INTERVAL, SHUTDOWN_TIMEOUT, ServiceRequest, ServiceThreads, SystemEnv,
    crash, detach, logging, run_from,
};
use polywright_core::capability::ConnectHow;
use polywright_core::evidence::Surroundings;
use polywright_core::profile::{BaseDirs, Profile};
use polywright_core::provider_commands::LeviathError;
use polywright_core::provider_view::LeviathView;
use polywright_core::settings::FileSettingsStore;
use polywright_core::setup::PreferenceChange;
use polywright_core::store::FsStateStore;
use polywright_core::vcs::GitVcs;
use polywright_core::{Project, Repaint, Secret};
use polywright_landing::FsLander;
use polywright_leviath::Rage;
use polywright_leviath::{LeviathBackend, LeviathParts};
use polywright_llm::{
    CredsScope, LayeredCredentials, LeviathKeychain, LeviathReasoner, UserCredsSource,
};
use polywright_project_agent::{LiveGpu, ServiceParts};
use polywright_ui::{
    APP_ID, APP_NAME, LaunchConfig, NativeMenu, Notification, Notifier, PolyWrightApp, Services,
    WebPanels, native_options,
};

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
    let stdout_is_terminal = out.is_terminal();
    let from_terminal =
        detach::from_terminal(stdin_is_terminal, stdout_is_terminal, err.is_terminal());
    // Headless commands wait on this bell; the service rings it where the
    // window would repaint, and `chat` rings it for each line typed.
    let bell = Doorbell::default();
    let run_service = |request: ServiceRequest| {
        let parts = service_parts(request.project, &request.profile, None);
        services.spawn(parts, bell.repaint())
    };
    let wait = || bell.wait(POLL_INTERVAL);
    let launch = |cfg: LaunchConfig| launch_gui(cfg, Arc::clone(services));
    let exe = own_program();
    let detach = |args: &[OsString]| Ok(detach::spawn(&exe, args)?);
    let recents = |profile: &Profile| launcher::recents_store(profile.recents_path());
    let log_file = |profile: &Profile| logging::profile_log_file(profile, std::env::consts::OS);
    let host = Host {
        out: &mut out,
        err: &mut err,
        stdin: Box::new(BufReader::new(stdin)),
        stdin_is_terminal,
        stdout_is_terminal,
        from_terminal,
        env: &SystemEnv,
        dirs: BaseDirs::system(),
        os: std::env::consts::OS,
        install_logging: &logging::install_for,
        log_file: &log_file,
        launch_gui: &launch,
        detach: &detach,
        dev_build: cfg!(debug_assertions),
        recents: &recents,
        sandbox_tools: &SystemSandboxTools,
        run_service: &run_service,
        report_parts: &report_parts,
        wait: &wait,
        wake: bell.repaint(),
        spawn_app: &polywright::surface_test::spawn_app,
    };
    run_from(std::env::args_os().collect(), host)
}

/// The program new windows run: this one, or the AppImage it came in.
fn own_program() -> PathBuf {
    let var = |name: &str| std::env::var(name).ok();
    launcher::own_program(std::env::current_exe(), var("APPIMAGE"), var("APPDIR"))
}

/// The real `lev` parts for `profile`: in a sandbox, every `lev` runs in the
/// sandbox's own Leviath home.
fn leviath_parts(profile: &Profile) -> LeviathParts {
    let isolation = leviath_isolation(profile, std::env::consts::OS, &SystemEnv);
    LeviathParts::system().isolated(isolation)
}

/// The user's provider credentials, as far as `profile` may use them:
/// Leviath's own (its keychain only for the real installation), then
/// PolyWright's own items.
fn credentials(profile: &Profile) -> LayeredCredentials {
    let scope = CredsScope::for_profile(profile, std::env::consts::OS);
    let keychain = profile.as_sandbox().is_none().then(leviath_keychain);
    LayeredCredentials::system_in(scope, keychain)
}

/// Leviath's keychain, opened the way `lev` opens it, when its config keeps
/// secrets there.
fn leviath_keychain() -> LeviathKeychain {
    Box::new(|| {
        let open = UserCredsSource::system()
            .and_then(|source| source.keychain)
            .ok_or_else(|| "there is no home folder to find Leviath's keychain from".to_string())?;
        open()
    })
}

/// The sandbox's daemon and keychain item, for `sandbox reset`. Refuses the
/// real installation's outright.
struct SystemSandboxTools;

impl SandboxTools for SystemSandboxTools {
    fn stop_daemon(&self, profile: &Profile) -> Result<String, String> {
        profile.as_sandbox().ok_or("not the sandbox")?;
        polywright_leviath::stop_daemon_now(&leviath_parts(profile))
    }

    fn forget_key(&self, profile: &Profile) -> Result<bool, String> {
        profile.as_sandbox().ok_or("not the sandbox")?;
        credentials(profile).forget_own().map_err(|e| e.to_string())
    }
}

/// The real service parts for `project`, in `profile`, drawing written panels
/// on the window's GPU in `live_gpu` when it shares one.
fn service_parts(project: Project, profile: &Profile, live_gpu: Option<LiveGpu>) -> ServiceParts {
    let makers = Makers {
        store: &|root| Arc::new(FsStateStore::new(root)),
        vcs: &|root| Arc::new(GitVcs::new(root)),
        landing_dir: profile.landing_dir(),
        lander: &|root, dir| Arc::new(FsLander::new(root, dir)),
        settings_path: profile.settings_path(),
        file_settings: &|path| Arc::new(FileSettingsStore::at(path)),
        credentials: &|| Arc::new(credentials(profile)),
        backend: &|config| Arc::new(LeviathBackend::with_parts(config, leviath_parts(profile))),
        reasoner: &|credentials| Arc::new(LeviathReasoner::new(credentials)),
        catalog: &polywright_agents::catalog,
        surroundings: Surroundings {
            apps: polywright_core::programs::install_folders(dirs::home_dir().as_deref()),
            home: dirs::home_dir(),
            projects: profile.projects_folder(),
            path: std::env::var_os("PATH")
                .map(|path| std::env::split_paths(&path).collect())
                .unwrap_or_default(),
        },
    };
    // Built panels are drawn on the window's GPU when it shares one.
    let gpu = live_gpu.as_ref().map(|live| live.gpu.clone());
    let camera = polywright::panel_shot::OffscreenCamera::new(gpu);
    ServiceParts {
        panel_camera: Some(Arc::new(camera)),
        ..parts::build(project, makers)
    }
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

/// The real launcher, in `profile`: its files in the profile's config
/// folder, the system's folder dialog, this program for new windows, the OS
/// credential store, Leviath's own preflight for the task runner, and
/// Leviath's settings servers for everything about providers.
fn launcher_parts(profile: &Profile) -> LauncherParts {
    let checked = profile.clone();
    LauncherParts {
        recents: launcher::recents_store(profile.recents_path()),
        settings: launcher::settings_store(profile.settings_path()),
        picker: Arc::new(RfdPicker),
        spawner: Arc::new(SystemSpawner::default()),
        exe: own_program(),
        os: std::env::consts::OS,
        now: SystemTime::now,
        credentials: Arc::new(credentials(profile)),
        task_runner: Arc::new(move || polywright_leviath::check_now(&leviath_parts(&checked))),
        providers: Arc::new(LeviathSettings {
            profile: profile.clone(),
        }),
        report: report_parts(profile),
        profile: profile.clone(),
    }
}

/// Leviath's own settings about providers, in `profile`'s Leviath home:
/// each call starts a short-lived settings server.
struct LeviathSettings {
    profile: Profile,
}

impl LeviathSettings {
    fn parts(&self) -> LeviathParts {
        leviath_parts(&self.profile)
    }
}

impl launcher::ProviderSettings for LeviathSettings {
    fn read(&self) -> Result<LeviathView, String> {
        let ((known, order), states) =
            polywright_leviath::read_providers_now(&self.parts()).map_err(|e| e.to_string())?;
        Ok(LeviathView {
            states,
            ..LeviathView::of(known, order)
        })
    }

    fn share_key(&self, provider: &str, key: &Secret) -> Result<PreferenceChange, LeviathError> {
        polywright_leviath::share_key_now(&self.parts(), provider, key).map_err(LeviathError::from)
    }

    fn append(&self, provider: &str) -> Result<PreferenceChange, LeviathError> {
        polywright_leviath::append_now(&self.parts(), provider).map_err(LeviathError::from)
    }

    fn sign_in(
        &self,
        provider: &str,
        open: &dyn Fn(String),
    ) -> Result<PreferenceChange, LeviathError> {
        let how = ConnectHow::SignIn {
            provider: provider.to_string(),
        };
        polywright_leviath::connect_now(&self.parts(), &how, None, open).map_err(LeviathError::from)
    }

    fn withdraw(&self, provider: &str) -> Result<bool, LeviathError> {
        polywright_leviath::withdraw_now(&self.parts(), provider).map_err(LeviathError::from)
    }

    fn sign_out(&self, provider: &str) -> Result<(), LeviathError> {
        polywright_leviath::sign_out_now(&self.parts(), provider).map_err(LeviathError::from)
    }

    fn forget_key(&self, provider: &str) -> Result<(), LeviathError> {
        polywright_leviath::forget_key_now(&self.parts(), provider).map_err(LeviathError::from)
    }
}

/// What bug reports are built from in `profile`, with `lev rage` run in
/// the profile's own Leviath home.
fn report_parts(profile: &Profile) -> ReportParts {
    let leviath = profile.clone();
    let rage = Arc::new(move |which: &Rage, out: &Path| {
        polywright_leviath::rage_now(&leviath_parts(&leviath), which, out)
    });
    ReportParts::for_profile(profile, COMMIT, rage, stored_keys(profile))
}

/// Reads every key and token `profile` may use, so bug and crash reports replace
/// them wherever they appear. Called off the UI thread.
fn stored_keys(profile: &Profile) -> Arc<crash::KeyReader> {
    let profile = profile.clone();
    Arc::new(move || report::stored_keys(&credentials(&profile)))
}

/// The commit this build was made from, when the build said.
const COMMIT: Option<&str> = option_env!("POLYWRIGHT_COMMIT");

/// Open the default output and render the cues on their own thread, so a
/// slow or Bluetooth device and the synthesis never delay the window, and keep
/// the device open; until the player is published, cues are dropped. The
/// sound files the user plays go to the same output's mixer; with no
/// device, playing one says there is no sound output.
fn open_audio(players: PlayerSlot, tracks: TrackSlot) {
    let unstarted = Arc::clone(&tracks);
    let opener = move || match rodio::DeviceSinkBuilder::open_default_sink() {
        Ok(sink) => {
            audio_out::publish_tracks(&tracks, Some(sink.mixer().clone()));
            audio_out::publish_player(&players, sink.mixer().clone());
            loop {
                std::thread::park(); // `sink` must outlive every cue.
            }
        }
        Err(e) => {
            audio_out::publish_tracks(&tracks, None);
            tracing::warn!("no audio output, so cues are silent: {e:?}");
        }
    };
    let thread = std::thread::Builder::new().name("polywright-audio".to_string());
    if let Err(e) = thread.spawn(opener) {
        // No output will ever open: a Play says so rather than wait.
        audio_out::publish_tracks(&unstarted, None);
        tracing::warn!("could not start the audio thread, so cues are silent: {e}");
    }
}

/// Open the window, starting each project's service on `services` as the
/// window opens it. `run_native` drops the app, and with it every service's
/// link, before it returns; `main` then waits for the services to shut down.
fn launch_gui(cfg: LaunchConfig, services: Arc<ServiceThreads>) -> anyhow::Result<()> {
    // Crash capture: a panic hook, and this window's session marker, held
    // until the window closes (a clean exit).
    let log_file = logging::profile_log_file(&cfg.profile, std::env::consts::OS);
    let facts =
        SystemFacts::this_build(&cfg.profile, COMMIT).crash_facts(cfg.profile.dirs().home.clone());
    let keys = crash::Keys::default();
    crash::read_keys(&keys, stored_keys(&cfg.profile));
    let _session = crash::start(log_file, facts, logging::flush, keys);
    let test_crash = std::env::var_os(crash::TEST_CRASH_ENV);
    if crash::test_crash_requested(cfg!(debug_assertions), test_crash.as_deref()) {
        panic!("{}", crash::TEST_CRASH_MESSAGE);
    }
    let players: PlayerSlot = Arc::new(OnceLock::new());
    let tracks: TrackSlot = Arc::new(OnceLock::new());
    open_audio(Arc::clone(&players), Arc::clone(&tracks));
    let cues = audio_out::cue_sink(players);
    let speaker = audio_out::Speaker(tracks);
    let options = native_options(&cfg);
    let profile = cfg.profile.clone();
    let app: eframe::AppCreator<'_> = Box::new(move |cc| {
        let ctx = cc.egui_ctx.clone();
        let repaint: Repaint = Arc::new({
            let ctx = ctx.clone();
            move || ctx.request_repaint()
        });
        // The launcher runs on its own thread, which stops when the app,
        // which holds this link, is dropped.
        let launcher = services.spawn_launcher(launcher_parts(&profile), repaint);
        let threads = Arc::clone(&services);
        // Live app views share the window's GPU when it renders with wgpu.
        let live_gpu = cc
            .wgpu_render_state
            .as_ref()
            .map(|state| polywright::gpu::live_gpu(&state.device, &state.queue, &state.renderer));
        let open_project = Box::new(move |project: Project| {
            let ctx = ctx.clone();
            let repaint: Repaint = Arc::new(move || ctx.request_repaint());
            threads.spawn(service_parts(project, &profile, live_gpu.clone()), repaint)
        });
        let services = Services {
            launcher,
            open_project,
            native_menu: native_menu(&cc.egui_ctx),
            web_panels: web_panels(&cc.egui_ctx),
            notifier: Some(notifier(&cc.egui_ctx)),
            sound: Box::new(speaker),
        };
        let app = PolyWrightApp::new(&cc.egui_ctx, cc.storage, cfg, services, cues);
        Ok(Box::new(app))
    });
    // `eframe::Error` is neither Send nor Sync, so it is carried as text.
    eframe::run_native(APP_NAME, options, app).map_err(|e| anyhow::anyhow!("{e}"))
}

/// Desktop notifications through the system's own service, each on a thread
/// of its own, waking the window when one is clicked.
fn notifier(ctx: &eframe::egui::Context) -> Box<dyn Notifier> {
    let ctx = ctx.clone();
    let repaint: Repaint = Arc::new(move || ctx.request_repaint());
    Box::new(OsNotifier::new(Arc::new(show_notification), repaint))
}

/// Show `note` through notify-rust, and wait until it is clicked or goes
/// away; returns whether it was clicked. Notification Center on macOS
/// ([`attribute_notifications`]), the freedesktop notification service on
/// Linux (a click is its "default" action, which most servers support),
/// and a toast on Windows, under PowerShell's name, since PolyWright
/// registers no app id of its own with the Start menu yet.
fn show_notification(note: &Notification) -> bool {
    attribute_notifications();
    let shown = notify_rust::Notification::new()
        .appname(APP_NAME)
        .summary(&note.title)
        .body(&note.body)
        .action("default", "Open")
        .show();
    let handle = match shown {
        Ok(handle) => handle,
        Err(e) => {
            tracing::warn!("could not show a notification: {e}");
            return false;
        }
    };
    let mut clicked = false;
    let waited = handle.wait_for_response(|response: &notify_rust::NotificationResponse| {
        clicked = matches!(
            response,
            notify_rust::NotificationResponse::Default
                | notify_rust::NotificationResponse::Action(_)
        );
    });
    if let Err(e) = waited {
        tracing::debug!("lost track of a notification: {e}");
    }
    clicked
}

/// macOS names the app a notification comes from by its bundle id, which an
/// unbundled `cargo run` binary does not have. The bundled app uses its own
/// (its icon, and a click brings it forward); an unbundled one borrows
/// Terminal's, so its notifications show under Terminal's name and a click
/// brings Terminal forward too, just before PolyWright's window. Set once,
/// before the first notification, so mac-notification-sys never looks one
/// up itself.
#[cfg(target_os = "macos")]
fn attribute_notifications() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let bundled = std::env::current_exe()
            .is_ok_and(|exe| exe.to_string_lossy().contains(".app/Contents/MacOS/"));
        let app = if bundled {
            APP_ID
        } else {
            "com.apple.Terminal"
        };
        if let Err(e) = notify_rust::set_application(app) {
            tracing::warn!("notifications may show under another app's name: {e}");
        }
    });
}

/// Only macOS names an app by a bundle id.
#[cfg(not(target_os = "macos"))]
fn attribute_notifications() {
    let _ = APP_ID;
}

/// Web views' host: the system webview (WKWebView, WebView2) as children of
/// the window. Linux has none yet: its web views draw as placeholders.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn web_panels(ctx: &eframe::egui::Context) -> Option<Box<dyn WebPanels>> {
    Some(Box::new(web_host::WryPanels::new(ctx.clone())))
}

/// Web views' host: Linux has none yet (WebKitGTK child webviews need GTK's
/// event loop beside winit's, and X11), so its web views draw as
/// placeholders.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn web_panels(_ctx: &eframe::egui::Context) -> Option<Box<dyn WebPanels>> {
    None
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

/// The macOS menu bar, through `muda`: the app's menu model built as an
/// NSMenu, changed in place when only labels, enabled and check states
/// change (the shell's `menu::diff`), and rebuilt only when its structure
/// does. Each chosen item is handed back to the app as its `MenuAction`.
/// There is no Edit menu: its key equivalents would take Cmd+C and Cmd+V
/// away from the text fields.
#[cfg(target_os = "macos")]
mod mac_menu {
    use std::collections::HashMap;
    use std::sync::mpsc::{self, Receiver};

    use muda::accelerator::Accelerator;
    use muda::{CheckMenuItem, MenuId, PredefinedMenuItem, Submenu};
    use polywright_ui::menu::accelerator;
    use polywright_ui::{
        ItemChange, Menu, MenuAction, MenuChange, MenuItem, MenuPath, NativeMenu, StandardItem,
    };

    /// An item kept so it can be changed in place.
    enum Handle {
        /// A menu, in the bar or nested.
        Submenu(Submenu),
        /// A command.
        Item(muda::MenuItem),
        /// A command with a check mark.
        Check(CheckMenuItem),
    }

    /// What building a bar made: each command's action by id, and each
    /// item's handle by its path.
    #[derive(Default)]
    struct Built {
        actions: HashMap<MenuId, MenuAction>,
        handles: HashMap<MenuPath, Handle>,
    }

    /// The menu bar shown, and what each of its items does.
    pub(crate) struct MacMenu {
        /// The bar; it must outlive its time in NSApp's main menu.
        bar: Option<muda::Menu>,
        /// Each command's action and each item's handle.
        built: Built,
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
                built: Built::default(),
                chosen,
            }
        }
    }

    impl NativeMenu for MacMenu {
        fn sync(&mut self, menus: &[Menu]) {
            let bar = muda::Menu::new();
            let mut built = Built::default();
            for (index, menu) in menus.iter().enumerate() {
                let submenu = build(menu, vec![index], &mut built);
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
            tracing::debug!(count, "the menu bar was rebuilt");
            self.bar = Some(bar);
            self.built = built;
        }

        fn update(&mut self, changes: &[ItemChange]) {
            for change in changes {
                let Some(handle) = self.built.handles.get(&change.path) else {
                    continue;
                };
                match (handle, &change.change) {
                    (Handle::Submenu(menu), MenuChange::Label(text)) => menu.set_text(escape(text)),
                    (Handle::Item(item), MenuChange::Label(text)) => item.set_text(escape(text)),
                    (Handle::Check(item), MenuChange::Label(text)) => item.set_text(escape(text)),
                    (Handle::Item(item), MenuChange::Enabled(on)) => item.set_enabled(*on),
                    (Handle::Check(item), MenuChange::Enabled(on)) => item.set_enabled(*on),
                    (Handle::Check(item), MenuChange::Checked(on)) => item.set_checked(*on),
                    (Handle::Item(item), MenuChange::Action(action)) => {
                        self.built.actions.insert(item.id().clone(), action.clone());
                    }
                    (Handle::Check(item), MenuChange::Action(action)) => {
                        self.built.actions.insert(item.id().clone(), action.clone());
                    }
                    _ => {}
                }
            }
            let count = changes.len();
            tracing::trace!(count, "menu items were changed in place");
        }

        fn take_actions(&mut self) -> Vec<MenuAction> {
            self.chosen
                .try_iter()
                .filter_map(|id| self.built.actions.get(&id).cloned())
                .collect()
        }
    }

    /// `menu`, at `path`, as a submenu, recording each command's action and
    /// each item's handle in `built`.
    fn build(menu: &Menu, path: MenuPath, built: &mut Built) -> Submenu {
        let submenu = Submenu::new(escape(&menu.label), true);
        for (index, item) in menu.items.iter().enumerate() {
            let mut at = path.clone();
            at.push(index);
            let added = match item {
                MenuItem::Action {
                    label,
                    action,
                    shortcut,
                    enabled,
                    checked,
                } => {
                    let id = MenuId::new(format!("polywright-{}", built.actions.len()));
                    built.actions.insert(id.clone(), action.clone());
                    let keys = shortcut
                        .and_then(|shortcut| accelerator(&shortcut).parse::<Accelerator>().ok());
                    match checked {
                        Some(on) => {
                            let item =
                                CheckMenuItem::with_id(id, escape(label), *enabled, *on, keys);
                            let added = submenu.append(&item);
                            built.handles.insert(at, Handle::Check(item));
                            added
                        }
                        None => {
                            let item = muda::MenuItem::with_id(id, escape(label), *enabled, keys);
                            let added = submenu.append(&item);
                            built.handles.insert(at, Handle::Item(item));
                            added
                        }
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
                MenuItem::Submenu(inner) => submenu.append(&build(inner, at, built)),
                MenuItem::Separator => submenu.append(&PredefinedMenuItem::separator()),
            };
            if let Err(e) = added {
                tracing::warn!("could not add a menu item: {e}");
            }
        }
        built.handles.insert(path, Handle::Submenu(submenu.clone()));
        submenu
    }

    /// `text` with its ampersands doubled, since muda reads one as a
    /// mnemonic marker.
    fn escape(text: &str) -> String {
        text.replace('&', "&&")
    }
}

/// Web views' host on macOS and Windows, through `wry`: everything they may
/// do is decided by `panel_web`; this only makes the webviews and carries
/// messages.
///
/// Each view is a child webview of the window, made hidden and placed by
/// its host, which parks a covered view off-window at its size rather than
/// hiding it. It is served only by the `polywright:` protocol, answered on
/// a thread of its own so no read waits on the window; it may navigate only
/// within its own folder, opens no windows, downloads nothing, gets no
/// device permissions, and keeps no storage between runs.
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod web_host {
    use std::borrow::Cow;

    use panel_web::{
        Emitted, Frame, Host, Messenger, PageProblems, PanelView, PixelRect, Response, Server,
        Signal, UrlStyle, Urls, WebPage, WebStats,
    };
    use polywright_ui::WebPanels;
    use wry::dpi::{PhysicalPosition, PhysicalSize};
    use wry::{
        NewWindowResponse, PermissionResponse, Rect, RequestAsyncResponder, WebView, WebViewBuilder,
    };

    /// The custom protocol's scheme.
    const SCHEME: &str = "polywright";

    /// How this system's webview spells the protocol's addresses.
    #[cfg(target_os = "macos")]
    const STYLE: UrlStyle = UrlStyle::Custom;
    /// How this system's webview spells the protocol's addresses.
    #[cfg(target_os = "windows")]
    const STYLE: UrlStyle = UrlStyle::Https;

    /// How far past the window's top left corner a parked view goes, in
    /// physical pixels, beyond its own size.
    const PARK_MARGIN: i32 = 64;

    /// The host, with `wry` webviews.
    pub(crate) struct WryPanels {
        /// The views.
        pipe: Host<WryView>,
        /// What answers the protocol, cloned into each view's handler.
        server: Server,
        /// The window, woken by each page message so an emit (a 60 Hz
        /// cursor) reaches its pipes while egui would otherwise sleep.
        wake: eframe::egui::Context,
    }

    impl WryPanels {
        pub(crate) fn new(wake: eframe::egui::Context) -> Self {
            let pipe = Host::new(Urls::new(SCHEME, STYLE));
            let server = pipe.server();
            Self { pipe, server, wake }
        }
    }

    impl WebPanels for WryPanels {
        fn sync(&mut self, window: &eframe::Frame, frame: &Frame) -> Vec<(String, String)> {
            let messenger = self.pipe.messenger();
            let server = &self.server;
            let wake = &self.wake;
            let failures = self.pipe.sync(frame, &mut |page, script| {
                build(window, page, script, &messenger, server, wake)
            });
            for (view, why) in &failures {
                tracing::warn!(%view, %why, "a web view could not be made");
            }
            failures
        }

        fn focused(&self) -> Option<String> {
            self.pipe.focused().map(str::to_owned)
        }

        fn deliver(&mut self, key: &str, port: &str, signal: &Signal) -> Result<(), String> {
            self.pipe.deliver(key, port, signal)
        }

        fn drain(&mut self) -> Vec<Emitted> {
            let emitted = self.pipe.drain();
            for problem in self.pipe.take_problems() {
                tracing::warn!(view = %problem.key, why = %problem.why, "a web view's message was refused");
            }
            emitted
        }

        fn take_page_problems(&mut self) -> Vec<PageProblems> {
            self.pipe.take_page_problems()
        }

        fn files_changed(&mut self, paths: &[String]) {
            self.pipe.files_changed(paths);
        }

        fn stats(&self) -> WebStats {
            self.pipe.stats()
        }

        fn next_wake(&self) -> Option<f64> {
            self.pipe.next_wake()
        }
    }

    /// One webview.
    struct WryView(WebView);

    impl PanelView for WryView {
        fn set_bounds(&self, bounds: PixelRect) {
            let rect = Rect {
                position: PhysicalPosition::new(bounds.x, bounds.y).into(),
                size: PhysicalSize::new(bounds.width, bounds.height).into(),
            };
            if let Err(e) = self.0.set_bounds(rect) {
                tracing::warn!("a web view could not be moved: {e}");
            }
        }

        fn set_visible(&self, visible: bool) {
            if let Err(e) = self.0.set_visible(visible) {
                tracing::warn!("a web view could not be shown or hidden: {e}");
            }
        }

        fn evaluate(&self, script: &str) {
            if let Err(e) = self.0.evaluate_script(script) {
                tracing::warn!("a web view's page could not be told something: {e}");
            }
        }

        fn focus_parent(&self) {
            if let Err(e) = self.0.focus_parent() {
                tracing::warn!("the keyboard could not be taken back from a web view: {e}");
            }
        }

        /// Just past the window's top left corner, at the view's size: it
        /// stays visible to the system, so its page keeps its timers and
        /// animation frames and comes back with a move, never a repaint.
        fn park(&self, bounds: PixelRect) {
            let width = i32::try_from(bounds.width).unwrap_or(i32::MAX / 2);
            let height = i32::try_from(bounds.height).unwrap_or(i32::MAX / 2);
            self.set_bounds(PixelRect {
                x: -width.saturating_add(PARK_MARGIN),
                y: -height.saturating_add(PARK_MARGIN),
                ..bounds
            });
        }
    }

    /// Answer a protocol request on a thread of its own with `answer`, so
    /// no read waits on the window.
    fn respond_later(
        responder: RequestAsyncResponder,
        answer: impl FnOnce() -> Response + Send + 'static,
    ) {
        let reply = move || {
            let response = answer();
            let mut http = wry::http::Response::builder().status(response.status);
            for (name, value) in &response.headers {
                http = http.header(*name, value.as_str());
            }
            match http.body(Cow::<'static, [u8]>::Owned(response.body)) {
                Ok(http) => responder.respond(http),
                Err(e) => tracing::warn!("a web view's response could not be made: {e}"),
            }
        };
        let thread = std::thread::Builder::new().name("polywright-web-serve".to_owned());
        if let Err(e) = thread.spawn(reply) {
            tracing::warn!("a web view's request could not be answered: {e}");
        }
    }

    /// What every webview is denied, made hidden at a 1x1 rectangle until
    /// its host places it.
    fn locked_down(builder: WebViewBuilder<'_>) -> WebViewBuilder<'_> {
        let builder = builder
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .with_download_started_handler(|_, _| false)
            .with_permission_handler(|_| PermissionResponse::Deny)
            .with_incognito(true)
            .with_transparent(true)
            .with_visible(false)
            .with_devtools(cfg!(debug_assertions))
            .with_bounds(Rect {
                position: PhysicalPosition::new(0, 0).into(),
                size: PhysicalSize::new(1, 1).into(),
            });
        #[cfg(target_os = "windows")]
        let builder = {
            use wry::WebViewBuilderExtWindows;
            builder.with_https_scheme(true)
        };
        builder
    }

    /// The `Range` header of `request`, if it has one: a player asks for
    /// its file in parts.
    fn range<B>(request: &wry::http::Request<B>) -> Option<String> {
        request
            .headers()
            .get("range")
            .and_then(|range| range.to_str().ok())
            .map(str::to_owned)
    }

    /// Make `page`'s webview, hidden, as a child of `window`, with its
    /// bridge `script` run before the page (none for a served site),
    /// answering the protocol with `server` and posting its messages to
    /// `messenger`, each waking `wake`.
    fn build(
        window: &eframe::Frame,
        page: &WebPage,
        script: Option<String>,
        messenger: &Messenger,
        server: &Server,
        wake: &eframe::egui::Context,
    ) -> Result<WryView, String> {
        let wake = wake.clone();
        let urls = server.urls();
        let served = page.clone();
        let own = page.clone();
        let key = page.key.clone();
        let messenger = messenger.clone();
        let server = server.clone();
        let builder = match script {
            Some(script) => WebViewBuilder::new().with_initialization_script(script),
            None => WebViewBuilder::new(),
        };
        let builder = builder
            .with_asynchronous_custom_protocol(SCHEME.to_owned(), move |_, request, responder| {
                let page = served.clone();
                let server = server.clone();
                let method = request.method().to_string();
                let uri = request.uri().to_string();
                let range = range(&request);
                respond_later(responder, move || {
                    server.serve(&page, &method, &uri, range.as_deref())
                });
            })
            .with_ipc_handler(move |request| {
                let url = request.uri().to_string();
                messenger.post(&key, &url, request.into_body());
                wake.request_repaint();
            })
            .with_navigation_handler(move |url| urls.is_own(&url, &own))
            .with_url(urls.page_url(page));
        locked_down(builder)
            .build_as_child(window)
            .map(WryView)
            .map_err(|e| e.to_string())
    }
}
