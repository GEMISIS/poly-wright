//! A real project's panels drawn headless, as the app draws them, for an
//! audit of a live run and the tests over a landed project: the project's
//! store opened as the worker opens it (its kinds and items, with what
//! PolyWright keeps itself read in as items of the core kinds), every
//! panel of its `.polywright/panels/` parsed and laid out by panel-egui in
//! PolyWright's own theme under egui_kittest, its bindings resolved by the
//! store and its media read from the project's files
//! ([`polywright_project_agent::StoreMedia`]), and what it shows read back
//! through accesskit ([`listing`]).
//!
//! The project is only looked at: nothing is written into it, not even
//! what measuring its sounds and clips would keep
//! ([`Kept::only_in_memory`]), so an audit leaves a live run's project as
//! the run left it.
//!
//! A panel is drawn as its file says, or, asked to ([`Project::arranged`]),
//! as its arrangement compiles now: a panel kept as an arrangement is
//! compiled again only when its kind changes, so its file may be what an
//! older build made of it. An item can be picked for the lists that pick
//! one of its kind ([`Bench::pick`]), and every tab that isn't open is
//! there to be opened ([`unopened_tabs`]): a document's Write beside its
//! Read, a sprite's states, a panel's own tabs.
//!
//! Headless here: the harness is built by the caller
//! ([`Project::harness`] takes its builder), so `tools/render`, outside
//! the workspace with egui_kittest's `wgpu` feature, renders the same
//! panels to PNG while the tests in the workspace never need a GPU.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::{Harness, HarnessBuilder};
use leviath_core::mime::MimeRegistry;
use panel_egui::{FrameOutput, PanelView, Registry, Theme};
use panel_spec::Catalog;
use panel_spec::presets::PresetLayers;
use polywright_context::Store;
use polywright_context::measure::kept::Kept;
use polywright_context::transforms::Transforms;
use polywright_core::item::projected::WithCore;
use polywright_core::store::{FsStateStore, StateStore};
use polywright_core::worker::ModelSnapshot;
use polywright_project_agent::{arranged_panel, model_snapshot};
use polywright_ui::theme::{self, Appearance};

mod host;

pub use host::ProjectHost;

/// Where a project keeps its panels, under its root.
pub const PANELS_DIR: &str = ".polywright/panels";

/// The most frames a panel is given to settle: egui sizes some things
/// from the frame before (a split's panes, a row's height).
pub const MAX_STEPS: u64 = 64;

/// How far a scrolled picture is scrolled, in points per wheel step, and
/// how many steps: past the bottom of any panel the sizes are made at.
pub const SCROLL_STEP: f32 = 200.0;
/// How many wheel steps [`scroll_down`] sends.
pub const SCROLL_STEPS: usize = 12;

/// A project opened for drawing: its store, model and transforms, shared
/// by every panel drawn from it.
pub struct Project {
    /// The project folder.
    root: PathBuf,
    /// What it keeps on disk, read as the worker reads it.
    state: Arc<dyn StateStore>,
    /// Whether a panel kept as an arrangement is drawn as that compiles
    /// now, rather than as its file says.
    arranged: bool,
    /// Its model store, as the worker opens it.
    store: Arc<Store>,
    /// What views need of the model besides slices.
    model: Arc<ModelSnapshot>,
    /// What resolves bindings' transform steps (no heavy runner: a heavy
    /// step with nothing made yet is pending, as in the app before it
    /// runs).
    transforms: Arc<Transforms>,
}

impl Project {
    /// The project at `root`, which must have a `.polywright/` folder.
    pub fn open(root: &Path) -> Result<Self, String> {
        if !root.join(".polywright").is_dir() {
            return Err(format!(
                "{} is not a PolyWright project: no .polywright/ folder",
                root.display()
            ));
        }
        // Only looked at: what is measured of it stays in memory.
        Kept::only_in_memory(root);
        let state: Arc<dyn StateStore> = Arc::new(FsStateStore::new(root));
        let store = Store::new(Arc::new(WithCore::new(
            Arc::clone(&state),
            MimeRegistry::builtin(),
        )));
        let model = model_snapshot(&store);
        Ok(Self {
            root: root.to_path_buf(),
            state,
            arranged: false,
            store: Arc::new(store),
            model: Arc::new(model),
            transforms: Arc::new(Transforms::new(Catalog::builtin())),
        })
    }

    /// The project folder.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The project, drawing each panel it keeps as an arrangement as that
    /// compiles now (`arranged`), or every panel as its file says.
    #[must_use]
    pub fn arranged(mut self, arranged: bool) -> Self {
        self.arranged = arranged;
        self
    }

    /// The ids of its panels (`<id>.yaml` under [`PANELS_DIR`]), sorted.
    pub fn panels(&self) -> Result<Vec<String>, String> {
        let dir = self.root.join(PANELS_DIR);
        let entries = std::fs::read_dir(&dir)
            .map_err(|error| format!("can't list {}: {error}", dir.display()))?;
        let mut ids: Vec<String> = entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                name.strip_suffix(".yaml").map(str::to_owned)
            })
            .collect();
        ids.sort();
        Ok(ids)
    }

    /// The panel `id`: compiled from its arrangement, when the project
    /// keeps one and is drawn [`Project::arranged`]; else parsed from its
    /// file.
    pub fn panel(&self, id: &str) -> Result<panel_spec::PanelSpec, String> {
        let compiled = self
            .arranged
            .then(|| arranged_panel(&self.root, self.state.as_ref(), id))
            .flatten();
        if let Some(compiled) = compiled {
            return compiled.map_err(|why| format!("{id}: its arrangement: {why}"));
        }
        let path = self.root.join(PANELS_DIR).join(format!("{id}.yaml"));
        let text = std::fs::read_to_string(&path)
            .map_err(|error| format!("can't read {}: {error}", path.display()))?;
        panel_spec::parse_panel(&text).map_err(|error| format!("{id}: {}", error.message))
    }

    /// The panel `id` ready to draw: its view in PolyWright's dark theme,
    /// and its host over this project.
    pub fn bench(&self, id: &str) -> Result<Bench, String> {
        let spec = self.panel(id)?;
        let picks: Vec<(String, String)> = spec
            .selections
            .iter()
            .filter_map(|(name, decl)| Some((name.clone(), decl.kind.clone()?)))
            .collect();
        let host = ProjectHost::new(
            &self.root,
            Arc::clone(&self.store),
            Arc::clone(&self.model),
            Arc::clone(&self.transforms),
            spec.bindings.clone(),
        );
        let mut view = PanelView::new(
            spec,
            Arc::new(Catalog::builtin()),
            PresetLayers::builtin_ref(),
            Arc::new(Registry::builtin()),
            None,
        );
        // The theme the harness installs ([`Project::harness`]), so the
        // view's own colours and fonts are the app's.
        let ctx = egui::Context::default();
        theme::install(&ctx, Appearance::Dark);
        view.set_theme(Theme::for_visuals(&ctx.global_style().visuals));
        Ok(Bench {
            view,
            host,
            frames: Vec::new(),
            picks,
        })
    }

    /// The panel `id` laid out and settled in a window of `size`, through
    /// `builder` (headless as made, or with a renderer the caller gives
    /// it), in PolyWright's dark theme.
    pub fn harness(
        &self,
        id: &str,
        size: egui::Vec2,
        builder: HarnessBuilder<Bench>,
    ) -> Result<Harness<'static, Bench>, String> {
        let bench = self.bench(id)?;
        let mut harness = builder
            .with_size(size)
            .with_max_steps(MAX_STEPS)
            .with_context_setup(|ctx| theme::install(ctx, Appearance::Dark))
            .build_ui_state(
                |ui, bench: &mut Bench| {
                    bench.host.uploading_to(ui.ctx());
                    egui::Frame::central_panel(ui.style()).show(ui, |ui| {
                        let out = bench.view.show(ui, &bench.host);
                        if !out.is_quiet() {
                            bench.frames.push(out);
                        }
                    });
                },
                bench,
            );
        settle(&mut harness);
        Ok(harness)
    }
}

/// One panel under the harness: its view, its host, and every frame's
/// output that said anything.
pub struct Bench {
    /// The panel.
    pub view: PanelView,
    /// The project it draws from.
    pub host: ProjectHost,
    /// What the frames asked of the host, in order.
    pub frames: Vec<FrameOutput>,
    /// The panel's selections that pick an item of a kind, each with the
    /// kind.
    picks: Vec<(String, String)>,
}

impl Bench {
    /// Pick the item `key` (`<kind>/<id>`) wherever the panel picks one of
    /// its kind, in place of the first: what its item areas then show.
    /// Whether the panel picks one of that kind at all.
    pub fn pick(&mut self, key: &str) -> bool {
        let kind = key.split_once('/').map_or(key, |(kind, _)| kind);
        let mut picked = false;
        for (name, _) in self.picks.iter().filter(|(_, of)| of == kind) {
            picked |= self.view.seed_selection(name, vec![key.to_owned()]);
        }
        picked
    }
}

/// Run `harness` until it settles (or [`MAX_STEPS`] frames pass: a
/// playing animation never settles, and is drawn as it is then).
pub fn settle(harness: &mut Harness<'static, Bench>) {
    harness.run_ok();
}

/// The tabs the panel shows now: each one's title and where it is.
pub fn tabs(harness: &Harness<'static, Bench>) -> Vec<(String, egui::Rect)> {
    harness
        .query_all_by_role(Role::Tab)
        .map(|node| {
            (
                node.accesskit_node().label().unwrap_or_default(),
                node.rect(),
            )
        })
        .collect()
}

/// The tabs the panel shows now that aren't open, by title, in order: a
/// panel's other tabs, a sprite's other states, and whichever of a
/// document's Write and Read it isn't showing (the first of a set is not
/// always the open one: a document opens on Read).
pub fn unopened_tabs(harness: &Harness<'static, Bench>) -> Vec<String> {
    harness
        .query_all_by_role(Role::Tab)
        .filter(|node| node.accesskit_node().toggled() != Some(egui::accesskit::Toggled::True))
        .map(|node| node.accesskit_node().label().unwrap_or_default())
        .collect()
}

/// Open the first tab titled `title` that isn't open, where it is now,
/// and settle. Whether there was one.
pub fn open_tab_titled(harness: &mut Harness<'static, Bench>, title: &str) -> bool {
    let at = harness
        .query_all_by_role(Role::Tab)
        .filter(|node| node.accesskit_node().toggled() != Some(egui::accesskit::Toggled::True))
        .find(|node| node.accesskit_node().label().as_deref() == Some(title))
        .map(|node| node.rect().center());
    if let Some(at) = at {
        open_tab(harness, at);
    }
    at.is_some()
}

/// Open the tab at `at` (its rect's centre) and settle.
pub fn open_tab(harness: &mut Harness<'static, Bench>, at: egui::Pos2) {
    harness.hover_at(at);
    harness.step();
    harness.drag_at(at);
    harness.step();
    harness.drop_at(at);
    settle(harness);
}

/// Scroll the panel down as far as [`SCROLL_STEPS`] wheel steps take it,
/// with the pointer near the bottom of a window of `size`, and settle.
pub fn scroll_down(harness: &mut Harness<'static, Bench>, size: egui::Vec2) {
    harness.hover_at(egui::pos2(size.x / 2.0, size.y - 40.0));
    for _ in 0..SCROLL_STEPS {
        harness.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -SCROLL_STEP),
            modifiers: egui::Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
        });
        harness.step();
    }
    settle(harness);
}

/// The roles [`listing`] reads, in its order: what can be pressed, what
/// is shown, what can be typed or set, then the text.
pub const LISTED_ROLES: [Role; 10] = [
    Role::Button,
    Role::Tab,
    Role::Image,
    Role::TextInput,
    Role::MultilineTextInput,
    Role::SpinButton,
    Role::Slider,
    Role::ComboBox,
    Role::CheckBox,
    Role::Label,
];

/// What the panel shows, one line per accesskit node of the
/// [`LISTED_ROLES`]: its role, its label (a label's text is its value),
/// `(disabled)` when it is, `= value` when it has one (a field's text, a
/// table row's cut cells), then where it is as `@x,y wxh`, in points.
pub fn listing(harness: &Harness<'static, Bench>) -> Vec<String> {
    let mut lines = Vec::new();
    for role in LISTED_ROLES {
        for node in harness.query_all_by_role(role) {
            let a11y = node.accesskit_node();
            let value = a11y.value();
            let label = a11y.label().or_else(|| {
                // A label's text is its value.
                (role == Role::Label).then(|| value.clone().unwrap_or_default())
            });
            let mut line = format!("{role:?} {:?}", label.unwrap_or_default());
            if a11y.is_disabled() {
                line.push_str(" (disabled)");
            }
            if let Some(value) = value.filter(|_| role != Role::Label) {
                line.push_str(&format!(" = {value:?}"));
            }
            let rect = node.rect();
            line.push_str(&format!(
                " @{:.0},{:.0} {:.0}x{:.0}",
                rect.min.x,
                rect.min.y,
                rect.width(),
                rect.height()
            ));
            lines.push(line);
        }
    }
    lines
}

#[cfg(test)]
mod tests;
