//! The stage a scene plays on: the real app in a wgpu-backed kittest harness,
//! with the fake project service's endpoint for the scene to script.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use anyhow::Result;
use eframe::egui::accesskit::Role;
use eframe::egui::{self, Theme};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use panel_egui::cutoff::Cut;
use polywright_audio::Heard;
use polywright_core::launcher::{LauncherEndpoint, launcher_channel};
use polywright_core::{Event, Project, WorkerEndpoint, channel};
use polywright_ui::{LaunchConfig, PolyWrightApp, Services, SoundOut};

use crate::scenes::Launch;

/// Where the scripted project lives. Never read: the service is fake.
pub const ROOT: &str = "/Users/sam/Projects/northstar";

/// eframe storage in memory, so a scene can start with saved preferences.
#[derive(Default)]
pub struct MemoryStorage {
    values: BTreeMap<String, String>,
}

impl eframe::Storage for MemoryStorage {
    fn get_string(&self, key: &str) -> Option<String> {
        self.values.get(key).cloned()
    }
    fn set_string(&mut self, key: &str, value: String) {
        self.values.insert(key.to_string(), value);
    }
    fn remove_string(&mut self, key: &str) {
        self.values.remove(key);
    }
    fn flush(&mut self) {}
}

/// What the gallery's sound output does with a play.
#[derive(Clone, Copy)]
enum Script {
    /// It plays, heard this far in, in milliseconds.
    Heard(u64),
    /// It played to its end, this far in.
    Ended(u64),
    /// There is no sound output.
    Silent,
}

impl Default for Script {
    fn default() -> Self {
        Self::Heard(0)
    }
}

/// The app's sound output: a fake, so the gallery never opens a device or
/// makes a sound. A play is heard where the scene says, ends where it
/// says, or, on a computer the scene gives no sound output, says so.
#[derive(Clone, Default)]
pub struct GallerySound(Arc<Mutex<Script>>);

impl GallerySound {
    /// A play is heard this far in, in milliseconds.
    pub fn heard_at(&self, ms: u64) {
        *self.0.lock().expect("sound") = Script::Heard(ms);
    }

    /// A play has played to its end, this far in.
    pub fn ended_at(&self, ms: u64) {
        *self.0.lock().expect("sound") = Script::Ended(ms);
    }

    /// There is no sound output: a play says so.
    pub fn silent(&self) {
        *self.0.lock().expect("sound") = Script::Silent;
    }
}

impl SoundOut for GallerySound {
    fn ready(&self) -> bool {
        true
    }

    fn play(&self, _path: &std::path::Path, _from_ms: u64) -> Result<(), String> {
        match *self.0.lock().expect("sound") {
            Script::Silent => Err(polywright_audio::NO_OUTPUT.to_owned()),
            _ => Ok(()),
        }
    }

    fn stop(&self) {}

    fn heard(&self) -> Heard {
        match *self.0.lock().expect("sound") {
            Script::Heard(ms) => Heard::Playing(ms),
            Script::Ended(ms) => Heard::Ended(ms),
            Script::Silent => Heard::Quiet,
        }
    }
}

/// The app under the camera, its fake project services and its fake
/// launcher.
pub struct Stage {
    pub harness: Harness<'static, PolyWrightApp>,
    /// The app's sound output, for the scene to script.
    pub sound: GallerySound,
    endpoints: Arc<Mutex<Vec<WorkerEndpoint>>>,
    pub launcher: LauncherEndpoint,
    /// Whether the scene rests the pointer on a control, to show its hover.
    hovering: bool,
    /// The panels' model, answering what they ask, once a scene gave one.
    model: Option<crate::model::Model>,
}

/// The project every scene opens.
pub fn project() -> Project {
    Project {
        root: PathBuf::from(ROOT),
        name: "Northstar".to_string(),
    }
}

impl Stage {
    /// A fresh app opened as `launch` asks, in a `w`×`h` window in `theme`,
    /// with `storage` as the last run's preferences.
    pub fn new(
        launch: Launch,
        storage: MemoryStorage,
        size: (f32, f32),
        theme: Theme,
        scale: f32,
    ) -> Self {
        let endpoints = Arc::new(Mutex::new(Vec::new()));
        let opened = Arc::clone(&endpoints);
        let open_project = Box::new(move |_project: Project| {
            let (link, endpoint) = channel(Arc::new(|| {}));
            opened.lock().expect("endpoints").push(endpoint);
            link
        });
        let on_project = matches!(launch, Launch::Project | Launch::Creator);
        let config = LaunchConfig {
            project: on_project.then(project),
            debug_ui: false,
            exit_after_frames: None,
            launched_at: Instant::now(),
            creator: launch == Launch::Creator,
            dev_build: true,
            profile: polywright_core::profile::Profile::real(
                polywright_core::profile::BaseDirs::system(),
            ),
        };
        let (launcher, launcher_endpoint) = launcher_channel(Arc::new(|| {}));
        // What the launcher says the user has set up, before the first frame.
        let user = match launch {
            Launch::FirstRun => Some(crate::fixtures::new_user()),
            Launch::Returning => None,
            Launch::Start | Launch::Project | Launch::Creator => {
                Some(crate::fixtures::ready_user())
            }
        };
        if let Some(user) = user {
            launcher_endpoint.emit(polywright_core::launcher::LauncherEvent::UserSetup(user));
        }
        let sound = GallerySound::default();
        sound.heard_at(0);
        let sound_out = Box::new(sound.clone());
        let mut harness = Harness::builder()
            .with_size(egui::vec2(size.0, size.1))
            .with_pixels_per_point(scale)
            .with_theme(theme)
            .with_max_steps(64)
            .with_render_cursor(false)
            // macOS, where the menus live in the system menu bar; the menu
            // strip scenes switch to Linux to show it in the window.
            .with_os(egui::os::OperatingSystem::Mac)
            .wgpu()
            .build_eframe(move |cc| {
                let services = Services {
                    launcher,
                    open_project,
                    native_menu: None,
                    web_panels: None,
                    notifier: None,
                    sound: sound_out,
                };
                let cues = Box::new(|_, _| {});
                PolyWrightApp::new(&cc.egui_ctx, Some(&storage), config, services, cues)
            });
        harness.input_mut().system_theme = Some(theme);
        harness.step();
        Self {
            harness,
            sound,
            endpoints,
            launcher: launcher_endpoint,
            hovering: false,
            model: None,
        }
    }

    /// Send `event` as the project service would.
    pub fn emit(&self, event: Event) {
        if let Some(endpoint) = self.endpoints.lock().expect("endpoints").last() {
            endpoint.emit(event);
        }
    }

    /// Drop every command the app has sent so far.
    pub fn drain_commands(&self) {
        if let Some(endpoint) = self.endpoints.lock().expect("endpoints").last() {
            while endpoint.try_recv().is_some() {}
        }
    }

    /// The panels' model from now on: every [`Stage::settle`] answers the
    /// panel commands the app sent from it.
    pub fn use_model(&mut self, model: crate::model::Model) {
        self.model = Some(model);
    }

    /// The panels' model, once a scene gave one.
    pub fn model(&self) -> Option<&crate::model::Model> {
        self.model.as_ref()
    }

    /// Settle, answering what the panels ask until they ask for nothing
    /// more.
    pub fn serve(&mut self) {
        self.settle();
    }

    /// Answer the panel commands the app sent from the model, the way the
    /// worker's panel host would, drawing between rounds, until it asks for
    /// nothing more. Every other command is dropped.
    fn answer_panels(&mut self) {
        let Some(model) = self.model.take() else {
            return;
        };
        for _ in 0..16 {
            let mut commands = Vec::new();
            if let Some(endpoint) = self.endpoints.lock().expect("endpoints").last() {
                while let Some(command) = endpoint.try_recv() {
                    commands.push(command);
                }
            }
            let answers: Vec<Event> = commands
                .iter()
                .filter_map(|command| match command {
                    polywright_core::Command::Panel(command) => Some(model.answer(command)),
                    _ => None,
                })
                .flatten()
                .map(Event::Panel)
                .collect();
            if answers.is_empty() {
                break;
            }
            for event in answers {
                self.emit(event);
            }
            self.harness.run_steps(4);
        }
        self.model = Some(model);
    }

    /// Drag with the primary button from `from` to `to`, in steps.
    pub fn drag(&mut self, from: egui::Pos2, to: egui::Pos2) {
        self.harness.hover_at(from);
        self.harness.step();
        self.harness.drag_at(from);
        self.harness.step();
        for step in 1..=6 {
            self.harness
                .hover_at(from + (to - from) * (step as f32 / 6.0));
            self.harness.step();
        }
        self.harness.drop_at(to);
        self.settle();
    }

    /// Click the tab named `label`, such as a panel's row in the nav.
    pub fn click_tab(&mut self, label: &str) {
        let tab = self
            .harness
            .query_all_by_label(label)
            .find(|node| node.accesskit_node().role() == Role::Tab);
        match tab {
            Some(node) => node.click(),
            None => eprintln!("    (no tab named {label:?})"),
        }
        self.settle();
    }

    /// Let the app draw a few frames.
    pub fn settle(&mut self) {
        self.harness.run_steps(8);
        self.answer_panels();
    }

    /// Click the control named `label`, if there is one: the first node so
    /// named that is not plain text.
    pub fn click(&mut self, label: &str) {
        let control = self
            .harness
            .query_all_by_label(label)
            .find(|node| node.accesskit_node().role() != Role::Label);
        match control {
            Some(node) => node.click(),
            None => eprintln!("    (no control named {label:?})"),
        }
        self.settle();
    }

    /// Type `text` into the field of `role` named `label`.
    pub fn type_into(&mut self, role: Role, label: &str, text: &str) {
        let field = self.harness.get_by_role_and_label(role, label);
        field.focus();
        field.type_text(text);
        self.settle();
    }

    /// Send `event` as the launcher would, and let the app draw it.
    pub fn launcher_says(&mut self, event: polywright_core::launcher::LauncherEvent) {
        self.launcher.emit(event);
        self.settle();
    }

    /// Rest the pointer on the control named `label`, if there is one.
    pub fn hover(&mut self, label: &str) {
        let control = self
            .harness
            .query_all_by_label(label)
            .find(|node| node.accesskit_node().role() != Role::Label);
        match control {
            Some(node) => node.hover(),
            None => eprintln!("    (no control named {label:?})"),
        }
        self.hovering = true;
        self.settle();
    }

    /// The picture.
    pub fn render(&mut self) -> Result<image::RgbaImage> {
        if !self.hovering {
            self.harness.remove_cursor();
        }
        self.harness.run_steps(24);
        self.harness.render().map_err(anyhow::Error::msg)
    }
}

/// What the last frame drawn with `ctx` measured as cut off in its
/// panels and blocking them ([`panel_egui::cutoff::cut_off`]). A cut
/// accepted as it is (a chart too wide for the whole panel) is no fault of
/// the panel's.
pub fn cut_off(ctx: &egui::Context) -> Vec<Cut> {
    panel_egui::cutoff::cut_off(ctx)
        .into_iter()
        .filter(|cut| cut.blocks)
        .collect()
}

/// A harness drawing `ui` alone, styled like the app, for the components
/// scene: the picture, and what it measured as cut off ([`cut_off`]).
pub fn render_ui(
    ui_fn: fn(&mut egui::Ui),
    size: (f32, f32),
    theme: Theme,
    scale: f32,
) -> Result<(image::RgbaImage, Vec<Cut>)> {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(size.0, size.1))
        .with_pixels_per_point(scale)
        .with_theme(theme)
        .with_max_steps(64)
        .with_render_cursor(false)
        .wgpu()
        .with_context_setup(move |ctx| {
            let appearance = match theme {
                Theme::Dark => polywright_ui::theme::Appearance::Dark,
                Theme::Light => polywright_ui::theme::Appearance::Light,
            };
            polywright_ui::theme::install(ctx, appearance);
        })
        .build_ui(move |ui| {
            let p = polywright_ui::theme::colors(ui);
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(p.base).inner_margin(24))
                .show(ui, ui_fn);
        });
    harness.run_steps(24);
    let image = harness.render().map_err(anyhow::Error::msg)?;
    Ok((image, cut_off(&harness.ctx)))
}
