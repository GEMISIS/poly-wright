//! pipeui panels in the project window: each panel's view ([`PipeViews`]),
//! kept in step with what the worker reports, drawn by pipeui-egui through
//! the window's [`host::PipeHost`], with a Pipeline drawer under it.
//!
//! ```text
//! ┌ approval strip: Run "Tests"?  npm test   [Run once] [Always allow] [Deny] ┐
//! │ the panel's elements (each with its own issue strip)                      │
//! └ ▸ Pipeline: each node's state, the problems found                         ┘
//! ```
//!
//! The engines run on the worker. What the user does goes back as
//! [`PipeCommand`]s: element events, the panel coming on and off screen,
//! approvals, cancels, "Ask the agent to fix", pictures to decode, and the
//! panel's UI state (tabs, drafts) once it has settled for [`SAVE_AFTER`].
//! What goes wrong in a web surface's page shows as that element's issue
//! ([`PipeView::page_issue`]), so "Ask the agent to fix" sends it on.

pub(crate) mod frames;
pub(crate) mod host;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use eframe::egui::{ColorImage, Context, Ui};
use pipeui_core::Catalog;
use pipeui_core::compile::Compiled;
use pipeui_core::diag::{Code, Diagnostic, Report};
use pipeui_core::engine::{NodeState, RunId, Update};
use pipeui_egui::{ImageCache, ImageKey, PanelView, Picture, StandaloneHost, UiState};
use pipeui_web::PageProblems;
use polywright_core::Command;
use polywright_core::panel::PanelStorage;
use polywright_core::worker::{DecodedImage, ImageSource, PipeCommand, PipePanel};

use super::Ctx;
use crate::model::pipe::Pipes;
use crate::theme::{Text, Tone, colors, space};
use crate::web;
use crate::widgets::{Banner, Button, PipeControls, Size, banner, disclosure, status_dot};
use host::{PipeHost, Place};

/// How long a panel's UI state must stay the same before it is saved, in
/// seconds.
pub(crate) const SAVE_AFTER: f64 = 0.4;

/// What the issue strip of a panel that does not compile says.
pub(crate) const BROKEN: &str = "This panel has problems, so it can't run.";

/// The Pipeline drawer's title.
pub(crate) const PIPELINE: &str = "Pipeline";

/// What a panel says above itself when it tries to start work or change
/// things with no one asking: PolyWright stops each try, and its problems
/// say which pipe does it.
pub(crate) const ON_ITS_OWN: &str = "This panel tries to start work or change things on its \
    own. PolyWright stops it: open Pipeline below and ask the agent to fix it.";

/// What the Pipeline drawer says before any node reported.
pub(crate) const NOTHING_RAN: &str = "Nothing has run yet.";

/// One panel's view.
pub(crate) struct PipeView {
    /// The element tree, values and UI state.
    pub(crate) view: PanelView,
    /// The graph it was made from.
    compiled: Arc<Compiled>,
    /// Its decoded pictures.
    pub(crate) images: ImageCache,
    /// The pictures asked of the worker, by the key they were sent with.
    asking: BTreeMap<String, ImageKey>,
    /// The UI state as last saved.
    saved: UiState,
    /// The UI state as last seen.
    seen: UiState,
    /// When the UI state last changed, while that is not saved.
    changed_at: Option<f64>,
    /// The elements whose issue is their page's problems.
    paged: BTreeSet<String>,
    /// The `live_view`s whose input may go on the fast path.
    fast: BTreeSet<String>,
}

/// The `live_view`s of `compiled` whose input may go on the fast path.
fn fast_views(compiled: &Compiled) -> BTreeSet<String> {
    let ids = compiled.nodes.keys();
    ids.filter(|id| compiled.fast_input(id)).cloned().collect()
}

impl PipeView {
    /// A view of `compiled`, as the user left it in `ui_state`.
    fn new(compiled: &Arc<Compiled>, ui_state: Option<&serde_json::Value>) -> Self {
        let mut view = PanelView::new(compiled);
        let saved = ui_state
            .and_then(|state| serde_json::from_value::<UiState>(state.clone()).ok())
            .unwrap_or_default();
        view.restore(saved);
        let saved = view.ui_state();
        Self {
            view,
            compiled: Arc::clone(compiled),
            images: ImageCache::new(),
            asking: BTreeMap::new(),
            seen: saved.clone(),
            saved,
            changed_at: None,
            paged: BTreeSet::new(),
            fast: fast_views(compiled),
        }
    }

    /// Show `problems`, its page's, as the issue of the element `element`
    /// (its id, or its pointer); once they are gone, clear the issue only
    /// if they set it.
    pub(crate) fn page_issue(&mut self, element: &str, problems: &PageProblems) {
        let mut pointer = element.to_owned();
        self.compiled.doc.ui.walk("/ui", &mut |at, el| {
            if el.id.as_deref() == Some(element) {
                pointer = at.to_owned();
            }
        });
        let issue = problems.diagnostic(&pointer);
        let change = match &issue {
            Some(_) => {
                self.paged.insert(element.to_owned());
                true
            }
            None => self.paged.remove(element),
        };
        if change {
            self.view.apply(vec![Update::Issue {
                node: element.to_owned(),
                issue,
            }]);
        }
    }

    /// The picture sent as `key` was decoded, or could not be.
    fn image(&mut self, egui: &Context, key: &str, image: Result<DecodedImage, String>) {
        let Some(wanted) = self.asking.remove(key) else {
            return;
        };
        let size = |image: &DecodedImage| image.width as usize * image.height as usize * 4;
        match image.and_then(|image| match image.rgba.len() == size(&image) {
            true => Ok(image),
            false => Err("The decoded picture is not the size it says.".to_owned()),
        }) {
            Ok(image) => {
                let size = [image.width as usize, image.height as usize];
                let pixels = ColorImage::from_rgba_unmultiplied(size, &image.rgba);
                self.images.insert(egui, wanted, pixels);
            }
            Err(why) => self.images.fail(wanted, Picture::Failed(why)),
        }
    }

    /// Ask the worker for every picture the panel wanted this frame.
    fn ask_images(&mut self, panel: &str, outbox: &mut Vec<Command>) {
        for wanted in self.images.take_wanted() {
            let key = image_key(&wanted.key);
            let file = || {
                let path = key.strip_prefix(PATH_KEY).unwrap_or(&key);
                ImageSource::File(path.to_owned())
            };
            let source = wanted.bytes.map_or_else(file, ImageSource::Bytes);
            self.asking.insert(key.clone(), wanted.key);
            outbox.push(Command::Pipe(PipeCommand::DecodeImage {
                panel: panel.to_owned(),
                key,
                source,
            }));
        }
    }

    /// Save the panel's UI state once it has stayed the same for
    /// [`SAVE_AFTER`] seconds by `now`, or at once when `flush`.
    fn save(&mut self, panel: &str, now: f64, flush: bool, egui: &Context) -> Option<Command> {
        let state = self.view.ui_state();
        if state != self.seen {
            self.seen = state;
            self.changed_at = Some(now);
        }
        let at = self.changed_at?;
        let wait = at + SAVE_AFTER - now;
        if wait > 0.0 && !flush {
            egui.request_repaint_after_secs(wait as f32);
            return None;
        }
        self.changed_at = None;
        if self.seen == self.saved {
            return None;
        }
        self.saved = self.seen.clone();
        let state = serde_json::to_value(&self.saved).unwrap_or_default();
        Some(Command::Pipe(PipeCommand::SaveUiState {
            panel: panel.to_owned(),
            state,
        }))
    }
}

/// How the key of a picture known by its path starts.
const PATH_KEY: &str = "path:";

/// The key a picture is sent to the worker with.
pub(crate) fn image_key(key: &ImageKey) -> String {
    match key {
        ImageKey::Path(path) => format!("{PATH_KEY}{path}"),
        ImageKey::Hash(hash) => format!("hash:{hash}"),
    }
}

/// The folder of the panel `id` kept in `storage`, relative to the
/// project root.
pub(crate) fn folder(storage: PanelStorage, id: &str) -> String {
    match storage {
        PanelStorage::Committed => format!(".polywright/panels/{id}"),
        PanelStorage::Local => format!(".polywright/local/panels/{id}"),
    }
}

/// Every pipeui panel's view, and which panel is on screen.
#[derive(Default)]
pub(crate) struct PipeViews {
    /// Each compiled panel's view, by id.
    pub(crate) views: BTreeMap<String, PipeView>,
    /// The elements PolyWright offers, made on first use.
    catalog: Option<Catalog>,
    /// The panel on screen, as last told to the worker.
    visible: Option<String>,
    /// The panel drawn this frame.
    drawn: Option<String>,
    /// The live app views' frames and fast path.
    pub(crate) frames: frames::LiveFrames,
}

impl PipeViews {
    /// Before the window draws: take what the worker reported since the
    /// last frame.
    pub(crate) fn sync(&mut self, egui: &Context, pipes: &mut Pipes) {
        self.drawn = None;
        let registry = pipes
            .surfaces
            .as_ref()
            .map(|surfaces| Arc::clone(&surfaces.0));
        self.frames.set_registry(registry);
        if pipes.take_listed() {
            self.listed(&pipes.panels);
        }
        for (panel, updates) in pipes.take_updates() {
            if let Some(view) = self.views.get_mut(&panel) {
                view.view.apply(updates);
            }
        }
        for (panel, element, problems) in web::take_page_problems(egui) {
            if let Some(view) = self.views.get_mut(&panel) {
                view.page_issue(&element, &problems);
            }
        }
        for (panel, key, image) in pipes.take_images() {
            if let Some(view) = self.views.get_mut(&panel) {
                view.image(egui, &key, image);
            }
        }
        let files = pipes.take_files();
        for view in self.views.values_mut() {
            for path in &files {
                view.images.forget(&ImageKey::Path(path.clone()));
            }
        }
        if !files.is_empty() {
            web::state(egui, |web| web.files_changed.extend(files));
        }
    }

    /// The worker listed `panels`: make a view for each new compiled one,
    /// reload the changed ones, and drop the rest.
    fn listed(&mut self, panels: &[PipePanel]) {
        self.views.retain(|id, _| {
            panels
                .iter()
                .any(|panel| &panel.id == id && panel.compiled.is_some())
        });
        for panel in panels {
            let Some(compiled) = &panel.compiled else {
                continue;
            };
            match self.views.get_mut(&panel.id) {
                Some(view) if view.compiled == *compiled => {}
                Some(view) => {
                    view.view.reload(compiled);
                    view.compiled = Arc::clone(compiled);
                    view.fast = fast_views(compiled);
                }
                None => {
                    let view = PipeView::new(compiled, panel.ui_state.as_ref());
                    self.views.insert(panel.id.clone(), view);
                }
            }
        }
    }

    /// The project went behind the start page: no panel is on screen now,
    /// so the worker hears the one that was went away (its approvals wait
    /// until it is shown again).
    pub(crate) fn hidden(&mut self, outbox: &mut Vec<Command>) {
        if let Some(left) = self.visible.take() {
            self.hide(&left, outbox);
            outbox.push(Command::Pipe(PipeCommand::Visible {
                panel: left,
                visible: false,
            }));
        }
    }

    /// After the window drew: tell the worker which panel is on screen
    /// when that changed, saving the UI state of the one that left at once.
    pub(crate) fn visibility(&mut self, egui: &Context, now: f64, outbox: &mut Vec<Command>) {
        if self.drawn == self.visible {
            return;
        }
        if let Some(left) = self.visible.take() {
            if let Some(save) = self
                .views
                .get_mut(&left)
                .and_then(|view| view.save(&left, now, true, egui))
            {
                outbox.push(save);
            }
            self.hide(&left, outbox);
            outbox.push(Command::Pipe(PipeCommand::Visible {
                panel: left,
                visible: false,
            }));
        }
        if let Some(shown) = &self.drawn {
            outbox.push(Command::Pipe(PipeCommand::Visible {
                panel: shown.clone(),
                visible: true,
            }));
        }
        self.visible = self.drawn.clone();
    }

    /// The panel `panel` stopped drawing: its live app views' apps hear
    /// they are hidden, as the renderer tells a view it stopped drawing.
    fn hide(&mut self, panel: &str, outbox: &mut Vec<Command>) {
        let Some(view) = self.views.get_mut(panel) else {
            return;
        };
        let mut host = StandaloneHost {
            frames: Some(Box::new(self.frames.fast_path(&view.fast))),
            ..StandaloneHost::default()
        };
        let events = view.view.hidden(&mut host);
        outbox.extend(events.into_iter().map(|event| {
            Command::Pipe(PipeCommand::Element {
                panel: panel.to_owned(),
                event,
            })
        }));
    }
}

/// Draw the pipeui panel `panel`, which the worker listed, on a page that
/// scrolls down (and sideways too, only while something in it is still
/// wider than the page), unless a web surface in it fills the rest of the
/// page (a web surface is never scrolled: one partly scrolled away would
/// be parked).
pub(crate) fn scrolled(ui: &mut Ui, ctx: &mut Ctx<'_>, panel: &PipePanel) {
    let fills = ctx
        .pipes
        .views
        .get(&panel.id)
        .is_some_and(|view| view.view.fills());
    match fills {
        true => show(ui, ctx, panel),
        false => {
            pipeui_egui::page::scroll(ui, ("polywright-pipe-panel", &panel.id), |ui| {
                show(ui, ctx, panel);
            });
        }
    }
}

/// Draw the pipeui panel `panel`, which the worker listed: its view, or
/// its problems when it does not compile.
pub(crate) fn show(ui: &mut Ui, ctx: &mut Ctx<'_>, panel: &PipePanel) {
    ctx.pipes.drawn = Some(panel.id.clone());
    let catalog = ctx
        .pipes
        .catalog
        .get_or_insert_with(polywright_core::pipe_catalog::catalog)
        .clone();
    let id = panel.id.as_str();
    let runtime = ctx.model.pipes.reports.get(id).cloned().unwrap_or_default();
    let reports = [&panel.report, &runtime];
    let Some(view) = ctx.pipes.views.get_mut(id) else {
        banner(ui, Banner::new(Tone::Danger, BROKEN));
        ui.add_space(space::S8);
        let asked = issues(ui, id, &reports, ctx.outbox);
        if asked {
            ctx.ui_state.ask_agent(None);
        }
        return;
    };
    let allowed: Vec<String> = web::state(ui.ctx(), |web| {
        web.origins
            .get(id)
            .map(|origins| {
                let allowed = origins.iter().filter(|(_, allowed)| **allowed);
                allowed.map(|(origin, _)| origin.clone()).collect()
            })
            .unwrap_or_default()
    });
    if reports.iter().any(|report| acts_alone(report)) {
        banner(ui, Banner::new(Tone::Warning, ON_ITS_OWN));
        ui.add_space(space::S8);
    }
    let folder = folder(panel.storage, id);
    let approvals = ctx
        .model
        .pipes
        .approvals
        .get(id)
        .cloned()
        .unwrap_or_default();
    let answering: Vec<RunId> = ctx
        .model
        .pipes
        .answering
        .iter()
        .filter(|(of, _)| of == id)
        .map(|(_, run)| *run)
        .collect();
    let surfaces = &mut ctx.pipes.frames;
    surfaces.begin(ui.ctx(), &view.fast);
    let mut host = PipeHost {
        place: Place {
            panel: id,
            folder: &folder,
            root: &ctx.project.root,
            allowed: &allowed,
            catalog: &catalog,
        },
        images: &mut view.images,
        approvals: &approvals,
        answering: &answering,
        controls: PipeControls,
        theme: host::theme(ui.ctx()),
        commands: Vec::new(),
        asked_fix: false,
        frames: Some(surfaces),
    };
    let events = view.view.show(ui, &mut host);
    let PipeHost {
        commands,
        mut asked_fix,
        ..
    } = host;
    ctx.pipes.frames.finish();
    ctx.outbox.extend(events.into_iter().map(|event| {
        Command::Pipe(PipeCommand::Element {
            panel: id.to_owned(),
            event,
        })
    }));
    ctx.outbox.extend(commands.into_iter().map(Command::Pipe));
    view.ask_images(id, ctx.outbox);
    ctx.outbox.extend(view.save(id, ctx.now, false, ui.ctx()));
    let states = view.view.node_states().clone();
    let outbox = &mut *ctx.outbox;
    ui.add_space(space::S16);
    disclosure(ui, PIPELINE, |ui| {
        if states.is_empty() {
            ui.label(Text::Caption.color(NOTHING_RAN, colors(ui).text_tertiary));
        }
        for (node, state) in &states {
            node_row(ui, id, node, state, outbox);
        }
        asked_fix |= issues(ui, id, &reports, outbox);
    });
    if asked_fix {
        ctx.ui_state.ask_agent(None);
    }
}

/// How the Pipeline drawer says a node is doing, and in what tone.
pub(crate) fn state_text(state: &NodeState) -> (String, Tone) {
    let (text, tone) = match state {
        NodeState::Idle => ("idle", Tone::Neutral),
        NodeState::Waiting => ("waiting", Tone::Neutral),
        NodeState::AwaitingApproval(_) => ("waiting for you", Tone::Warning),
        NodeState::Running(_) => ("running", Tone::Accent),
        NodeState::Ok => ("ok", Tone::Success),
        NodeState::Failed(why) => return (format!("failed: {why}"), Tone::Danger),
        NodeState::Disabled => ("off while proposed", Tone::Neutral),
        NodeState::Orphaned => ("its file is gone", Tone::Warning),
    };
    (text.to_owned(), tone)
}

/// What a running node's cancel button says.
pub(crate) const CANCEL: &str = "Cancel";

/// One node's row in the Pipeline drawer: its state, and a cancel button
/// while it runs.
fn node_row(ui: &mut Ui, panel: &str, node: &str, state: &NodeState, outbox: &mut Vec<Command>) {
    let p = colors(ui);
    let (text, tone) = state_text(state);
    ui.horizontal(|ui| {
        status_dot(ui, tone, matches!(state, NodeState::Running(_)));
        ui.label(Text::Mono.color(node, p.text));
        ui.label(Text::Caption.color(text, p.text_secondary));
        if let NodeState::Running(run) = state
            && Button::ghost(CANCEL)
                .size(Size::Small)
                .name(format!("{CANCEL} {node}"))
                .show(ui)
                .clicked()
        {
            outbox.push(Command::Pipe(PipeCommand::Cancel {
                panel: panel.to_owned(),
                run: *run,
            }));
        }
    });
}

/// Whether `report` says the panel starts work or changes things on its
/// own: a pipe the check refuses for it, or a try the engine stopped.
fn acts_alone(report: &Report) -> bool {
    let found = report.errors.iter().chain(&report.warnings);
    found.into_iter().any(|issue| issue.code == Code::NotByUser)
}

/// The node a diagnostic's pointer names: `jest` in
/// `/commands/jest/argv`, or nothing for an element or the document.
pub(crate) fn node_of(pointer: &str) -> String {
    let mut parts = pointer.split('/').skip(1);
    match (parts.next(), parts.next()) {
        (Some("sources" | "transforms" | "commands" | "sinks"), Some(node)) => node.to_owned(),
        _ => String::new(),
    }
}

/// Every problem in `reports`, errors first, each with "Ask the agent to
/// fix", which sends it to the Project Agent. Returns whether the user
/// asked.
fn issues(ui: &mut Ui, panel: &str, reports: &[&Report], outbox: &mut Vec<Command>) -> bool {
    let found = reports.iter().flat_map(|report| {
        let errors = report.errors.iter().map(|issue| (issue, Tone::Danger));
        errors.chain(report.warnings.iter().map(|issue| (issue, Tone::Warning)))
    });
    let mut asked = false;
    for (index, (issue, tone)) in found.enumerate() {
        if issue_row(ui, issue, tone, index) {
            asked = true;
            outbox.push(Command::Pipe(PipeCommand::AskFix {
                panel: panel.to_owned(),
                node: node_of(&issue.pointer),
                diagnostic: issue.clone(),
            }));
        }
    }
    asked
}

/// One problem, as a banner with its hint and where it is behind Details,
/// and "Ask the agent to fix". Returns whether that was pressed.
fn issue_row(ui: &mut Ui, issue: &Diagnostic, tone: Tone, index: usize) -> bool {
    let details = match &issue.hint {
        Some(hint) => format!("{hint}\nAt {}", issue.pointer),
        None => format!("At {}", issue.pointer),
    };
    banner(
        ui,
        Banner::new(tone, &issue.message).details(Some(&details)),
    );
    let asked = Button::secondary(pipeui_egui::ASK_FIX)
        .size(Size::Small)
        .name(format!("{} {}", pipeui_egui::ASK_FIX, index + 1))
        .show(ui)
        .clicked();
    ui.add_space(space::S8);
    asked
}

#[cfg(test)]
mod tests;
