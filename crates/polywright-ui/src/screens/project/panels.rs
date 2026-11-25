//! Panels in the project window: each panel's view ([`PanelViews`]), one
//! [`panel_egui::PanelView`] per listed panel, kept in step with what the
//! worker's panel host reports, drawn through the window's
//! [`host::UiHost`], with a Spec drawer under it.
//!
//! ```text
//! ┌ problems: message, suggestion            [Ask to fix]               ┐
//! │ approval: Run "Tests"?  cargo test  [Run once] [Always allow] [Deny] │
//! │ the panel's components, laid out by its spec                          │
//! └ ▸ Spec: components, bindings, packs, selections, problems             ┘
//! ```
//!
//! What the user does goes back as [`PanelCommand`]s, from the frame's
//! [`panel_egui::FrameOutput`]: each submission (applied by the worker as
//! the user, from this panel), agent and run presses, approvals, cancels,
//! "Ask to fix", and the view state whenever it changes (the worker
//! debounces it into the session file). Nothing here reads the disk.

pub(crate) mod bridge;
pub(crate) mod draft;
pub(crate) mod file_page;
pub(crate) mod frames;
pub(crate) mod host;
pub(crate) mod look;
pub(crate) mod media;
pub(crate) mod surfaces;

use std::collections::BTreeMap;
use std::sync::Arc;

use eframe::egui::{Context, Ui};
use panel_egui::view::SurfaceKind;
use panel_egui::{FrameOutput, InvokeRequest, PanelHost, PanelView, RefreshRequest, Registry};
use panel_spec::presets::PresetLayers;
use panel_spec::spec::PanelSpec;
use panel_spec::{Catalog, PanelError, template};
use polywright_core::Command;
use polywright_core::kind::pieces::PiecesAsk;
use polywright_core::worker::{
    ConflictCard, HostedPanel, InvokeAsk, PanelCommand, RunAsk, RunVerdict, SliceRequest,
    selections_for, slice_key,
};
use serde_json::Value;

use super::Ctx;
use crate::model::panels::{MediaArrival, Panels, SliceNews};
use crate::theme::{Text, Tone, colors, space};
use crate::widgets::{Banner, Button, Size, TemplateEditor, banner, disclosure};
use bridge::{BridgeState, WebBridge};
use frames::VideoFrames;
use host::{Pictures, SliceCache, UiHost};
use media::{LiveFrames, Media};

/// What a panel whose spec does not parse says above its problems.
pub(crate) const BROKEN: &str = "This panel's spec has problems, so it can't be shown.";

/// What a panel with problems says above them.
pub(crate) const PROBLEMS: &str = "This panel has problems; what can be shown is.";

/// The button that sends a panel's problems to the Project Agent.
pub(crate) const ASK_FIX: &str = "Ask to fix";

/// What a panel made by an older build of PolyWright says above itself.
pub(crate) const CAN_UPDATE: &str = "This panel can be updated";

/// What updating a panel does, behind the notice's Details.
pub(crate) const UPDATE_DETAILS: &str = "PolyWright shows panels like this one differently now. \
     Updating makes it again from how it is arranged, with nothing of the project changed but \
     the panel. The panel as it is now is kept as a version, so you can go back to it.";

/// The button that updates a panel that can be.
pub(crate) const UPDATE: &str = "Update panel";

/// The Spec drawer's title.
pub(crate) const SPEC: &str = "Spec";

/// The Spec drawer's heading over an agent button's prompt template.
pub(crate) const PROMPT: &str = "Prompt";

/// The button that opens an agent button's prompt template for editing.
pub(crate) const EDIT_PROMPT: &str = "Edit prompt";

/// The button that saves an edited prompt template into the panel's spec.
pub(crate) const SAVE_PROMPT: &str = "Save prompt";

/// The button that puts an edited prompt template away unsaved.
pub(crate) const CANCEL_PROMPT: &str = "Cancel";

/// The name of the prompt template editor's field.
pub(crate) const PROMPT_FIELD: &str = "Prompt template";

/// What a web view says where its page would be, in a window with no web
/// host.
pub(crate) const NOT_AVAILABLE: &str = "Not available in this build";

/// What the approval strip's buttons say.
pub(crate) const RUN_ONCE: &str = "Run once";
/// See [`RUN_ONCE`].
pub(crate) const ALWAYS_ALLOW: &str = "Always allow";
/// See [`RUN_ONCE`].
pub(crate) const DENY: &str = "Deny";

/// What a web page's waiting changes' buttons say.
pub(crate) const APPLY_PAGE: &str = "Apply changes";
/// See [`APPLY_PAGE`].
pub(crate) const DISCARD_PAGE: &str = "Discard";

/// What a running command's stop button says.
pub(crate) const STOP: &str = "Stop";

/// The badge on an item with an open model conflict.
pub(crate) const STALE_BADGE: &str = "Out of date";

/// One panel's view and what it draws from.
pub(crate) struct PanelPage {
    /// The view.
    pub(crate) view: PanelView,
    /// The spec it was made from.
    spec: Arc<PanelSpec>,
    /// Its slices.
    pub(crate) cache: SliceCache,
    /// Its pictures.
    pictures: Pictures,
    /// Its layers, sounds and videos.
    pub(crate) media: Media,
    /// Its videos' still frames.
    pub(crate) frames: VideoFrames,
    /// What its web bridges share with its web views.
    pub(crate) bridge: Arc<BridgeState>,
    /// Whether it was last themed dark.
    dark: Option<bool>,
    /// Each agent button's prompt template with what it renders to now,
    /// worked out as the view draws, for the Spec drawer.
    pub(crate) prompts: Vec<PromptPreview>,
}

/// An agent button's prompt template and what it renders to against the
/// panel's context right now.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PromptPreview {
    /// The button's component instance: its slot, or `header[0]`.
    pub(crate) instance: String,
    /// Which of the instance's controllers it is.
    pub(crate) pack: usize,
    /// What the button says.
    pub(crate) label: String,
    /// Its template, as the spec wrote it.
    pub(crate) template: String,
    /// What it renders against now.
    pub(crate) context: Value,
    /// What it renders to, or why it can't.
    pub(crate) rendered: Result<String, String>,
}

/// Every agent button of `spec` with its template rendered against `view`
/// now.
fn prompt_previews(spec: &PanelSpec, view: &PanelView, host: &dyn PanelHost) -> Vec<PromptPreview> {
    let mut previews = Vec::new();
    for (label, instance) in spec.instances() {
        for (pack, attached) in instance.controllers.iter().enumerate() {
            if attached.id != "ctl.invoke" {
                continue;
            }
            // Every `ctl.invoke` the spec has is a button the view has, so
            // the context is always there; against nothing, every name
            // would be undefined.
            let context = view
                .prompt_context(host, &label, pack)
                .unwrap_or(Value::Null);
            let template = attached.param_str("prompt").unwrap_or_default().to_owned();
            let rendered = template::render(&template, &context).map_err(|error| error.to_string());
            previews.push(PromptPreview {
                instance: label.clone(),
                pack,
                label: attached.param_str("label").map_or_else(
                    || format!("Ask {}", attached.param_str("agent").unwrap_or_default()),
                    str::to_owned,
                ),
                template,
                context,
                rendered,
            });
        }
    }
    previews
}

/// Every panel's view.
pub(crate) struct PanelViews {
    /// Each listed panel's view, by id.
    pub(crate) pages: BTreeMap<String, PanelPage>,
    /// The components and packs panels may use.
    catalog: Arc<Catalog>,
    /// The window's live previews.
    pub(crate) live: LiveFrames,
    /// The picture, sound or video the file page shows, when it shows one.
    pub(crate) file: Option<file_page::FilePage>,
    /// The open proposal's draft the pages were last put in step with: the
    /// id its page is under, and which draft that was ([`draft`]).
    draft: Option<(String, u64)>,
}

impl Default for PanelViews {
    fn default() -> Self {
        Self {
            pages: BTreeMap::new(),
            catalog: Arc::new(Catalog::builtin()),
            live: LiveFrames::default(),
            file: None,
            draft: None,
        }
    }
}

impl PanelViews {
    /// Before the window draws: take what the worker reported since the
    /// last frame.
    pub(crate) fn sync(&mut self, egui: &Context, panels: &mut Panels) {
        if panels.take_changed() {
            self.listed(&panels.listed);
        }
        for (panel, news) in panels.take_slices() {
            let Some(page) = self.pages.get_mut(&panel) else {
                continue;
            };
            match news {
                SliceNews::Arrived { generation, slices } => {
                    page.cache.arrived(generation, slices);
                    page.pictures.follow(&page.cache);
                    page.view.refresh();
                }
                // Drawn again, a dropped slice is asked for again.
                SliceNews::Untracked(keys) => {
                    if page.cache.untracked(&keys) {
                        page.view.refresh();
                    }
                }
            }
        }
        for panel in panels.take_refused() {
            if let Some(page) = self.pages.get_mut(&panel) {
                page.view.creates_refused();
            }
        }
        for (panel, kind, key) in panels.take_created() {
            if let Some(page) = self.pages.get_mut(&panel) {
                page.view.item_created(&kind, &key);
            }
        }
        for (panel, asked, picture) in panels.take_pictures() {
            if let Some(page) = self.pages.get_mut(&panel) {
                let at = (asked.item.as_str(), asked.slot.as_str());
                let at = (at.0, at.1, asked.sha256.as_deref());
                page.pictures.told(at.0, at.1, page.cache.item(at.0));
                page.pictures.arrived(egui, at, picture);
            }
        }
        for (panel, asked, at_ms, picture) in panels.take_frames() {
            if let Some(page) = self.pages.get(&panel) {
                let at = (asked.item.as_str(), asked.slot.as_str());
                let at = (at.0, at.1, asked.sha256.as_deref());
                page.frames.arrived(egui, at, at_ms, picture);
            }
        }
        for (panel, arrival) in panels.take_media() {
            let Some(page) = self.pages.get(&panel) else {
                continue;
            };
            match arrival {
                MediaArrival::Layer(item, slot, layer, picture) => {
                    page.media.layer_arrived((&item, &slot, &layer), picture);
                }
                MediaArrival::Track(asked, track) => {
                    let at = (asked.item.as_str(), asked.slot.as_str());
                    let at = (at.0, at.1, asked.sha256.as_deref());
                    page.media.track_arrived(at, track);
                }
            }
        }
        if panels.take_model_changed() {
            for page in self.pages.values_mut() {
                page.view.refresh();
            }
        }
        let files = panels.take_files_changed();
        if !files.is_empty() {
            crate::web::files_changed(egui, files);
        }
        let registry = panels.surfaces.as_ref().map(|shared| Arc::clone(&shared.0));
        let shown = panels
            .previews
            .iter()
            .map(|(at, open)| (at.clone(), open.surface.clone()))
            .collect();
        self.live.sync(egui, registry, &shown);
    }

    /// The worker listed `panels`: make a view for each new one with a
    /// spec, a new view for each whose spec changed (same place, same view
    /// state), and drop the rest.
    fn listed(&mut self, panels: &[HostedPanel]) {
        self.pages.retain(|id, _| {
            // A proposal's draft is no listed panel, and stays.
            polywright_core::panel_proposal::proposal_of_draft(id).is_some()
                || panels
                    .iter()
                    .any(|panel| &panel.id == id && panel.spec.is_some())
        });
        for panel in panels {
            let Some(spec) = &panel.spec else {
                continue;
            };
            let state = match self.pages.get(&panel.id) {
                Some(page) if page.spec == *spec => continue,
                Some(page) => Some(page.view.view_state().clone()),
                None => panel.saved.clone(),
            };
            let page = self.page(&panel.id, spec, state);
            self.pages.insert(panel.id.clone(), page);
        }
    }

    /// A page for the panel `id` from `spec`, its view starting from
    /// `state`.
    fn page(
        &self,
        id: &str,
        spec: &Arc<PanelSpec>,
        state: Option<panel_spec::ViewState>,
    ) -> PanelPage {
        // Each panel's registry has its own web bridge, which knows the
        // panel's web views.
        let bridge = Arc::new(BridgeState::new(id));
        let mut registry = Registry::builtin();
        registry.add_pack(Box::new(WebBridge {
            state: Arc::clone(&bridge),
        }));
        let view = PanelView::new(
            (**spec).clone(),
            Arc::clone(&self.catalog),
            PresetLayers::builtin_ref(),
            Arc::new(registry),
            state,
        );
        PanelPage {
            view,
            spec: Arc::clone(spec),
            cache: SliceCache::default(),
            pictures: Pictures::default(),
            media: Media::default(),
            frames: VideoFrames::default(),
            bridge,
            dark: None,
            prompts: Vec::new(),
        }
    }
}

/// Draw the panel `panel`, which the worker listed: its problems, its
/// approvals and runs, its view, and its Spec drawer.
pub(crate) fn show(ui: &mut Ui, ctx: &mut Ctx<'_>, panel: &HostedPanel) {
    header(ui, ctx, panel);
    // The view fills what the Spec drawer (as tall as it was last frame)
    // leaves, so the drawer is always in sight, open or closed.
    let room = ui.available_height();
    let drawer_id = eframe::egui::Id::unique(("spec-drawer", &panel.id));
    let drawer = ui
        .data(|data| data.get_temp::<f32>(drawer_id))
        .unwrap_or(DRAWER_CLOSED);
    let view = view_height(room, drawer);
    let width = ui.available_width();
    ui.allocate_ui(eframe::egui::vec2(width, view), |ui| {
        ui.set_min_height(view);
        view_body(ui, ctx, panel);
    });
    ui.add_space(DRAWER_GAP);
    let top = ui.cursor().min;
    let toggled = spec_drawer(ui, ctx, panel, (room * DRAWER_SHARE).max(DRAWER_LEAST));
    let bottom = ui.min_rect().bottom();
    let height = bottom - top.y;
    if (height - drawer).abs() > 0.5 {
        ui.data_mut(|data| data.insert_temp(drawer_id, height));
        ui.ctx().request_repaint();
    }
    // Opened, the drawer is brought into view (in a short room the panel
    // over it keeps its least, and the drawer would open under the fold):
    // for a few frames, while its height settles.
    let reveal_id = drawer_id.with("reveal");
    if toggled {
        ui.data_mut(|data| data.insert_temp(reveal_id, REVEAL_FRAMES));
    }
    let reveal = ui.data(|data| data.get_temp::<u8>(reveal_id)).unwrap_or(0);
    if reveal > 0 {
        // Down to past the fade over the room's bottom edge, so its last
        // line reads.
        let end = eframe::egui::pos2(top.x, bottom + super::panel::FADE);
        let rect = eframe::egui::Rect::from_min_max(top, end);
        ui.scroll_to_rect(rect, Some(eframe::egui::Align::BOTTOM));
        ui.data_mut(|data| data.insert_temp(reveal_id, reveal - 1));
        ui.ctx().request_repaint();
    }
}

/// How many frames an opened Spec drawer is scrolled into view for.
pub(crate) const REVEAL_FRAMES: u8 = 3;

/// How tall the closed Spec drawer is, before it was first measured.
pub(crate) const DRAWER_CLOSED: f32 = 24.0;
/// The most of the room the open Spec drawer takes; past that, it scrolls.
pub(crate) const DRAWER_SHARE: f32 = 0.45;
/// The least the open Spec drawer's contents get in a short room.
pub(crate) const DRAWER_LEAST: f32 = 160.0;
/// The space between the panel's view and the Spec drawer.
pub(crate) const DRAWER_GAP: f32 = space::S8;
/// The least the panel's view gets, however tall the drawer.
pub(crate) const VIEW_LEAST: f32 = 120.0;

/// How tall the panel's view is in a `room` with a Spec drawer `drawer`
/// tall under it, the gap between, and the fade over the room's bottom
/// edge under that (where nothing reads).
pub(crate) fn view_height(room: f32, drawer: f32) -> f32 {
    (room - drawer - DRAWER_GAP - super::panel::FADE).max(VIEW_LEAST)
}

/// The panel's view itself, with what its frame asks of the host.
fn view_body(ui: &mut Ui, ctx: &mut Ctx<'_>, panel: &HostedPanel) {
    let id = panel.id.as_str();
    let model = Arc::clone(&ctx.model.panels.model);
    let (actions, expires) = ctx
        .model
        .panels
        .shown_actions(id, std::time::Instant::now());
    if let Some(left) = expires {
        // An ended button is ready again then.
        ui.ctx().request_repaint_after(left);
    }
    if let Some(page) = ctx.panels.pages.get_mut(id) {
        let dark = ui.visuals().dark_mode;
        if page.dark != Some(dark) {
            page.view
                .set_theme(crate::theme::panel::panel_theme_for(ui.visuals()));
            page.dark = Some(dark);
        }
        let web_live = crate::web::state(ui.ctx(), |web| web.live);
        let place = crate::sound::Place::Panel(id.to_owned());
        let host = UiHost {
            panel: id,
            cache: &page.cache,
            pictures: &page.pictures,
            media: &page.media,
            frames: &page.frames,
            web_live,
            live: &ctx.panels.live,
            model: &model,
            actions: &actions,
            tasks: &ctx.model.tasks.records,
            sound: crate::sound::here(ui.ctx(), &place),
        };
        let mut out = page.view.show(ui, &host);
        let state = page.view.view_state();
        media::listen(ui.ctx(), &place, &out, state, (&page.media, web_live));
        page.prompts = prompt_previews(&page.spec, &page.view, &host);
        ctx.panels.live.presented();
        out.errors.extend(page.bridge.take_problems());
        ctx.outbox
            .extend(page.cache.take_wanted(id).map(Command::Panel));
        ctx.outbox.extend(
            page.pictures
                .take_wanted(id)
                .into_iter()
                .chain(page.media.take_wanted())
                .chain(page.frames.take_wanted())
                .map(Command::Panel),
        );
        let fill = surfaces::Fill {
            panel: id,
            root: &ctx.project.root,
            cache: &page.cache,
            bridge: &page.bridge,
            playback: &page.view.view_state().playback,
        };
        surfaces::fill(ui, &fill, &out.surfaces);
        ctx.outbox.extend(refresh_command(
            id,
            page.view.view_state(),
            std::mem::take(&mut out.refreshes),
        ));
        let state = out.state_changed.then(|| page.view.view_state().clone());
        let opens = std::mem::take(&mut out.opens);
        let files = std::mem::take(&mut out.open_files);
        handle(ctx, id, out, state);
        open_clicked(ui.ctx(), ctx, &opens);
        open_files(ctx, &files);
    }
}

/// Ask the shell to open the project's files at `paths` (each relative
/// to the project) in the apps their types open with: what a press of a
/// file's Open button in a panel asked for. A path that is no plain place
/// inside the project (an absolute one, one that climbs out with `..`) is
/// left unopened.
pub(crate) fn open_files(ctx: &mut Ctx<'_>, paths: &[String]) {
    use std::path::{Component, Path};
    let inside = |path: &&String| {
        let mut parts = Path::new(path.as_str()).components().peekable();
        parts.peek().is_some() && parts.all(|part| matches!(part, Component::Normal(_)))
    };
    for path in paths.iter().filter(inside) {
        let full = ctx.project.root.join(path);
        ctx.requests
            .push(crate::screens::ShellRequest::OpenFile(full));
    }
}

/// Open the items clicked in a panel's views with nothing else to do on a
/// click, where PolyWright keeps them (a task in the drawer, a file in
/// the editor); an item it has no place for is left.
pub(crate) fn open_clicked(egui: &Context, ctx: &mut Ctx<'_>, keys: &[String]) {
    for request in keys.iter().filter_map(|key| super::open::item_request(key)) {
        super::open::request(egui, ctx, &request);
    }
}

/// What one frame of the panel `panel` asked: commands for the worker and
/// errors to show. A run button on a live preview runs into it.
fn handle(ctx: &mut Ctx<'_>, panel: &str, out: FrameOutput, state: Option<panel_spec::ViewState>) {
    let send = |command| Command::Panel(command);
    for submission in out.submissions {
        ctx.outbox.push(send(PanelCommand::Submit {
            panel: panel.to_owned(),
            component: submission.component,
            pack: submission.pack,
            mutations: submission.mutations,
        }));
    }
    for request in out.invokes {
        ctx.outbox.push(send(PanelCommand::Invoke {
            panel: panel.to_owned(),
            ask: ask(request),
        }));
    }
    for run in out.runs {
        let preview = out.surfaces.iter().find(|surface| {
            surface.kind == SurfaceKind::Preview && surface.component == run.component
        });
        ctx.outbox.push(send(match preview {
            Some(preview) => PanelCommand::Preview {
                panel: panel.to_owned(),
                command: run.command,
                source: preview.source.clone(),
            },
            None => PanelCommand::Run {
                panel: panel.to_owned(),
                command: run.command,
            },
        }));
    }
    ctx.outbox.extend(stop_commands(panel, out.stops));
    ctx.outbox.extend(recheck_command(panel, out.rechecks));
    if !out.errors.is_empty() {
        let event = polywright_core::worker::PanelEvent::Refused {
            panel: panel.to_owned(),
            errors: out.errors,
        };
        ctx.model.panels.apply(event);
    }
    if let Some(state) = state {
        ctx.outbox.push(send(PanelCommand::SaveViewState {
            panel: panel.to_owned(),
            state,
        }));
    }
}

/// The command for the Refresh buttons pressed this frame: the same
/// request each binding's Resolve carries, so the worker starts its heavy
/// transform steps. `None` when none were pressed.
fn refresh_command(
    panel: &str,
    state: &panel_spec::ViewState,
    pressed: Vec<RefreshRequest>,
) -> Option<Command> {
    let requests: Vec<SliceRequest> = pressed
        .into_iter()
        .map(|press| SliceRequest {
            key: slice_key(&press.binding, state),
            state: selections_for(&press.binding, state),
            binding: press.binding,
        })
        .collect();
    (!requests.is_empty()).then(|| {
        Command::Panel(PanelCommand::Refresh {
            panel: panel.to_owned(),
            requests,
        })
    })
}

/// The Stops pressed beside the panel `panel`'s running buttons, as
/// commands for the worker.
pub(crate) fn stop_commands(panel: &str, stops: Vec<panel_spec::ActionKey>) -> Vec<Command> {
    stops
        .into_iter()
        .map(|action| {
            Command::Panel(PanelCommand::Stop {
                panel: panel.to_owned(),
                action,
            })
        })
        .collect()
}

/// The Check again presses beside the panel `panel`'s agent buttons that
/// can't run, as one command for the worker; `None` when there were none.
pub(crate) fn recheck_command(panel: &str, agents: Vec<String>) -> Option<Command> {
    (!agents.is_empty()).then(|| {
        Command::Panel(PanelCommand::CheckAgents {
            panel: panel.to_owned(),
            agents,
        })
    })
}

/// An agent button's request, as the worker takes it.
pub(crate) fn ask(request: InvokeRequest) -> InvokeAsk {
    InvokeAsk {
        agent: request.agent,
        prompt: request.prompt,
        template: request.template,
        items: request.items,
        slot: request.slot,
        only: request.only,
        region: request.region,
        halo: request.halo,
        pieces: request
            .pieces
            .as_deref()
            .and_then(PiecesAsk::parse)
            .unwrap_or_default(),
        copy: request.copy,
        typed: request.typed,
    }
}

/// Above the view: the panel's problems with "Ask to fix", what the store
/// refused, the runs waiting for approval, and the runs going.
fn header(ui: &mut Ui, ctx: &mut Ctx<'_>, panel: &HostedPanel) {
    let id = panel.id.as_str();
    // Made by an older build: said, and done only on this click.
    if panel.can_update {
        banner(
            ui,
            Banner::new(Tone::Info, CAN_UPDATE).details(Some(UPDATE_DETAILS)),
        );
        ui.add_space(space::S8);
        let updating = ctx.model.panels.updating.contains(id);
        let update = Button::secondary(UPDATE)
            .size(Size::Small)
            .loading(updating)
            .enabled(!updating);
        if update.show(ui).clicked() {
            ctx.outbox.push(Command::Panel(PanelCommand::Recompile {
                panel: id.to_owned(),
            }));
        }
        ui.add_space(space::S12);
    }
    if !panel.errors.is_empty() {
        let lead = match panel.spec {
            Some(_) => (Tone::Warning, PROBLEMS),
            None => (Tone::Danger, BROKEN),
        };
        banner(ui, Banner::new(lead.0, lead.1));
        ui.add_space(space::S8);
        problems(ui, &panel.errors);
        if Button::secondary(ASK_FIX)
            .size(Size::Small)
            .show(ui)
            .clicked()
        {
            ctx.outbox.push(Command::Panel(PanelCommand::AskFix {
                panel: id.to_owned(),
                errors: panel.errors.clone(),
            }));
            ctx.ui_state.ask_agent(None);
        }
        ui.add_space(space::S12);
    }
    let refused = ctx
        .model
        .panels
        .refusals
        .get(id)
        .cloned()
        .unwrap_or_default();
    if let Some(last) = refused.last() {
        let details = details(last);
        let shown = Banner::new(Tone::Danger, &last.message)
            .details(details.as_deref())
            .dismiss("Dismiss");
        if banner(ui, shown) {
            ctx.model.panels.dismiss(id);
        }
        ui.add_space(space::S8);
    }
    let model = Arc::clone(&ctx.model.panels.model);
    for card in &model.conflicts {
        if let Some(choice) = conflict_card(ui, card) {
            ctx.outbox.push(Command::Panel(PanelCommand::Settle {
                conflict: card.id.clone(),
                choice,
            }));
        }
        ui.add_space(space::S8);
    }
    for badge in &model.problems {
        let item = badge.item.as_deref().unwrap_or(&badge.path);
        let text = format!("{item}: {}", badge.message);
        let at = format!("Kept as it is in {}", badge.path);
        banner(ui, Banner::new(Tone::Warning, &text).details(Some(&at)));
        ui.add_space(space::S8);
    }
    let waiting = ctx
        .model
        .panels
        .approvals
        .get(id)
        .cloned()
        .unwrap_or_default();
    for ask in &waiting {
        let answering = ctx
            .model
            .panels
            .answering
            .contains(&(id.to_owned(), ask.run));
        if let Some(verdict) = approval(ui, ask, answering) {
            ctx.outbox.push(Command::Panel(PanelCommand::Approve {
                panel: id.to_owned(),
                run: ask.run,
                verdict,
            }));
        }
        ui.add_space(space::S8);
    }
    if let Some(page) = ctx.panels.pages.get(id) {
        for (instance, changes) in page.bridge.parked() {
            match proposals(ui, &instance, &changes) {
                Some(true) => {
                    page.bridge.approve(&instance);
                    ui.ctx().request_repaint();
                }
                Some(false) => page.bridge.discard(&instance),
                None => {}
            }
            ui.add_space(space::S8);
        }
    }
    let running = ctx
        .model
        .panels
        .running
        .get(id)
        .cloned()
        .unwrap_or_default();
    for (run, title) in &running {
        let p = colors(ui);
        let stop = ui
            .horizontal(|ui| {
                ui.label(Text::Caption.color(format!("Running “{title}”"), p.text_secondary));
                Button::ghost(STOP)
                    .size(Size::Small)
                    .name(format!("{STOP} {title}"))
                    .show(ui)
                    .clicked()
            })
            .inner;
        if stop {
            ctx.outbox.push(Command::Panel(PanelCommand::Cancel {
                panel: id.to_owned(),
                run: *run,
            }));
        }
    }
}

/// A problem's suggestions and where it is, for its Details.
fn details(error: &PanelError) -> Option<String> {
    let mut lines = Vec::new();
    if !error.suggestions.is_empty() {
        lines.push(format!("Try: {}", error.suggestions.join(", ")));
    }
    let at = error.at.to_string();
    if !at.is_empty() {
        lines.push(format!("At {at}"));
    }
    // What was found, in the kind's own terms: the message is for the
    // person, this for whoever fixes the kind or the panel.
    if let Some(found) = &error.actual {
        lines.push(format!("Found: {found}"));
    }
    lines.push(format!("Code: {}", error.code));
    Some(lines.join("\n"))
}

/// Each of `errors`, its message with its suggestion and place behind
/// Details.
fn problems(ui: &mut Ui, errors: &[PanelError]) {
    for error in errors {
        let details = details(error);
        banner(
            ui,
            Banner::new(Tone::Neutral, &error.message).details(details.as_deref()),
        );
        ui.add_space(space::S4);
    }
}

/// An open model conflict's decision card: the item badged stale (or
/// held), why, and each way to settle it with what it loses on hover. The
/// choice, when one was pressed.
fn conflict_card(ui: &mut Ui, card: &ConflictCard) -> Option<String> {
    let p = colors(ui);
    let mut chosen = None;
    // A card of its own: what is out of date and why over the ways to
    // settle it, never one wrapped line that strands a button.
    let opts = crate::widgets::CardOpts {
        padding: space::S12,
        ..Default::default()
    };
    crate::widgets::card(ui, opts, |ui| {
        ui.horizontal_wrapped(|ui| {
            crate::widgets::tag(ui, STALE_BADGE, Tone::Warning);
            ui.label(Text::BodyStrong.color(&card.title, p.text));
        });
        ui.label(Text::Caption.color(&card.why, p.text_secondary));
        ui.add_space(space::S8);
        ui.horizontal_wrapped(|ui| conflict_options(ui, card, &mut chosen));
    });
    chosen
}

/// A conflict card's buttons, one per way to settle it; `chosen` gets the
/// one pressed.
fn conflict_options(ui: &mut Ui, card: &ConflictCard, chosen: &mut Option<String>) {
    for option in &card.options {
        let pressed = Button::secondary(&option.label)
            .size(Size::Small)
            .name(format!("{} {}", option.label, card.item))
            .show(ui)
            .on_hover_text(&option.loses)
            .clicked();
        if pressed {
            *chosen = Some(option.choice.clone());
        }
    }
}

/// What a web page's waiting changes say, for its strip: how many.
pub(crate) fn proposals_title(count: usize) -> String {
    match count {
        1 => "This page wants to make a change".to_owned(),
        n => format!("This page wants to make {n} changes"),
    }
}

/// The changes a web page of `instance` proposed, waiting on the user:
/// what each changes, with Apply and Discard. `Some(true)` when Apply was
/// pressed, `Some(false)` for Discard.
fn proposals(ui: &mut Ui, instance: &str, changes: &[panel_spec::slice::Mutation]) -> Option<bool> {
    let p = colors(ui);
    let mut answer = None;
    let what: Vec<String> = changes
        .iter()
        .map(|change| format!("{:?} on {}", change.kind(), change.subject()))
        .collect();
    ui.label(Text::BodyStrong.color(proposals_title(changes.len()), p.text));
    ui.label(Text::Caption.color(what.join(" · "), p.text_secondary));
    ui.horizontal_wrapped(|ui| {
        let pressed = |ui: &mut Ui, label: &str, primary: bool| {
            let button = match primary {
                true => Button::primary(label),
                false => Button::secondary(label),
            };
            button
                .size(Size::Small)
                .name(format!("{label} {instance}"))
                .show(ui)
                .clicked()
        };
        if pressed(ui, APPLY_PAGE, true) {
            answer = Some(true);
        }
        if pressed(ui, DISCARD_PAGE, false) {
            answer = Some(false);
        }
    });
    answer
}

/// A run waiting for approval: what it runs and where
/// ([`RunAsk::context`]), and Run once, Always allow (two-way commands
/// only) and Deny, in one row on a panel's strip. The answer, when one was
/// pressed.
pub(crate) fn approval(ui: &mut Ui, ask: &RunAsk, answering: bool) -> Option<RunVerdict> {
    approval_laid(ui, ask, answering, None)
}

/// [`approval`] for the conversation's narrow column
/// ([`crate::views::job_approval`]): the same words and answers, the
/// answers in a row of their own against the right edge, Run once
/// rightmost, after `note` when there is one.
pub(crate) fn approval_stacked(
    ui: &mut Ui,
    ask: &RunAsk,
    answering: bool,
    note: Option<&str>,
) -> Option<RunVerdict> {
    approval_laid(ui, ask, answering, Some(note))
}

/// [`approval`], its answers after what it runs, or under it when
/// `stacked`, after the note it holds.
fn approval_laid(
    ui: &mut Ui,
    ask: &RunAsk,
    answering: bool,
    stacked: Option<Option<&str>>,
) -> Option<RunVerdict> {
    let p = colors(ui);
    let mut verdict = None;
    let mut answers = |ui: &mut Ui| {
        let button = |ui: &mut Ui, label: &str, primary: bool| {
            let button = match primary {
                true => Button::primary(label),
                false => Button::secondary(label),
            };
            button
                .size(Size::Small)
                .loading(answering)
                .enabled(!answering)
                .name(format!("{label} {}", ask.title))
                .show(ui)
                .clicked()
        };
        if button(ui, RUN_ONCE, true) {
            verdict = Some(RunVerdict::Once);
        }
        if ask.can_remember && button(ui, ALWAYS_ALLOW, false) {
            verdict = Some(RunVerdict::Always);
        }
        if button(ui, DENY, false) {
            verdict = Some(RunVerdict::Deny);
        }
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(Text::BodyStrong.color(ask.question(), p.text));
        ui.label(Text::Mono.color(ask.argv.join(" "), p.text_secondary));
        ui.label(Text::Caption.color(&ask.category, p.text_tertiary));
        if stacked.is_none() {
            answers(ui);
        }
    });
    if let Some(context) = ask.context() {
        ui.label(Text::Caption.color(context, p.text_tertiary));
    }
    if let Some(note) = stacked {
        if let Some(note) = note {
            ui.label(Text::Caption.color(note, p.text_tertiary));
        }
        ui.add_space(space::S8);
        crate::views::messages::trailing(ui, &mut answers);
    }
    verdict
}

/// The Spec drawer: each component with its binding and packs, the
/// selections, and the problems; open, at most `most` tall, scrolling past
/// that.
fn spec_drawer(ui: &mut Ui, ctx: &mut Ctx<'_>, panel: &HostedPanel, most: f32) -> bool {
    let mut asked = false;
    let mut edits = Vec::new();
    let prompts = ctx
        .panels
        .pages
        .get(&panel.id)
        .map(|page| page.prompts.clone())
        .unwrap_or_default();
    let toggle = disclosure(ui, SPEC, |ui| {
        eframe::egui::ScrollArea::vertical()
            .id_salt(("spec-drawer", &panel.id))
            .max_height(most)
            // Never squeezed by what is left of the window: the page
            // scrolls to it instead.
            .min_scrolled_height(most)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                asked = spec_contents(ui, panel, &prompts, &mut edits)
            });
    });
    ctx.outbox.extend(edits.into_iter().map(Command::Panel));
    if asked {
        ctx.outbox.push(Command::Panel(PanelCommand::AskFix {
            panel: panel.id.clone(),
            errors: panel.errors.clone(),
        }));
        ctx.ui_state.ask_agent(None);
    }
    toggle.clicked()
}

/// What the open Spec drawer lists, with each agent button's prompt
/// ([`prompt_block`]); `true` when Ask to fix was pressed. Prompt edits
/// saved go onto `edits`.
fn spec_contents(
    ui: &mut Ui,
    panel: &HostedPanel,
    prompts: &[PromptPreview],
    edits: &mut Vec<PanelCommand>,
) -> bool {
    let p = colors(ui);
    let Some(spec) = &panel.spec else {
        ui.label(Text::Caption.color(BROKEN, p.text_tertiary));
        return false;
    };
    for (label, instance) in spec.instances() {
        let component = instance.component.as_deref().unwrap_or("(controls only)");
        ui.label(Text::BodyStrong.color(format!("{label} · {component}"), p.text));
        if let Some(binding) = &instance.bind {
            let bound = binding.to_value().to_string();
            ui.label(Text::Mono.color(format!("bind {bound}"), p.text_secondary));
        }
        let packs: Vec<String> = instance
            .controllers
            .iter()
            .map(|pack| pack.id.clone())
            .collect();
        let packs = match packs.is_empty() {
            true => "view only".to_owned(),
            false => packs.join(", "),
        };
        ui.label(Text::Caption.color(packs, p.text_tertiary));
        for preview in prompts.iter().filter(|preview| preview.instance == label) {
            if let Some(template) = prompt_block(ui, &panel.id, preview) {
                edits.push(PanelCommand::EditPrompt {
                    panel: panel.id.clone(),
                    instance: preview.instance.clone(),
                    pack: preview.pack,
                    template,
                });
            }
        }
        ui.add_space(space::S4);
    }
    for (name, selection) in &spec.selections {
        let declared = serde_json::to_string(selection).unwrap_or_default();
        ui.label(Text::Mono.color(format!("${name} {declared}"), p.text_secondary));
    }
    if panel.errors.is_empty() {
        return false;
    }
    ui.add_space(space::S8);
    problems(ui, &panel.errors);
    Button::secondary(ASK_FIX)
        .size(Size::Small)
        .name(format!("{ASK_FIX} (Spec)"))
        .show(ui)
        .clicked()
}

/// An agent button's prompt in the Spec drawer: its template with its tags
/// lit and what it renders to now, with Edit prompt; editing, the template
/// editor with its live preview, Save prompt and Cancel. The template to
/// save when Save prompt was pressed.
fn prompt_block(ui: &mut Ui, panel: &str, preview: &PromptPreview) -> Option<String> {
    let p = colors(ui);
    let id = eframe::egui::Id::unique(("prompt", panel, &preview.instance, preview.pack));
    let draft_id = id.with("draft");
    let mut draft: Option<String> = ui.data(|data| data.get_temp(draft_id));
    let mut saved = None;
    ui.add_space(space::S4);
    ui.horizontal(|ui| {
        ui.label(Text::Caption.color(format!("{PROMPT} · {}", preview.label), p.text_secondary));
        if draft.is_none()
            && Button::ghost(EDIT_PROMPT)
                .size(Size::Small)
                .name(format!("{EDIT_PROMPT} ({})", preview.label))
                .show(ui)
                .clicked()
        {
            draft = Some(preview.template.clone());
        }
    });
    match &mut draft {
        None => {
            let job = crate::widgets::template::highlight(&preview.template, p.text, p.accent_text);
            ui.add(eframe::egui::Label::new(job).wrap());
            preview_line(ui, &preview.rendered);
        }
        Some(text) => {
            let out = TemplateEditor::new(text, id.with("editor"), PROMPT_FIELD, &preview.context)
                .show(ui);
            preview_line(ui, &out.preview);
            let mut cancelled = false;
            ui.horizontal(|ui| {
                let ready = out.preview.is_ok() && !text.trim().is_empty();
                if Button::primary(SAVE_PROMPT)
                    .size(Size::Small)
                    .enabled(ready)
                    .show(ui)
                    .clicked()
                {
                    saved = Some(text.trim().to_owned());
                }
                cancelled = Button::secondary(CANCEL_PROMPT)
                    .size(Size::Small)
                    .name(format!("{CANCEL_PROMPT} ({})", preview.label))
                    .show(ui)
                    .clicked();
            });
            if cancelled || saved.is_some() {
                draft = None;
            }
        }
    }
    ui.data_mut(|data| match draft {
        Some(text) => {
            data.insert_temp(draft_id, text);
        }
        None => {
            data.remove_temp::<String>(draft_id);
        }
    });
    saved
}

/// What a template renders to now, or why it can't, in a line.
fn preview_line(ui: &mut Ui, rendered: &Result<String, String>) {
    let p = colors(ui);
    let (text, color) = match rendered {
        Ok(text) => (
            format!("{}: {text}", crate::widgets::PREVIEW),
            p.text_tertiary,
        ),
        Err(why) => (why.clone(), p.warning),
    };
    ui.add(eframe::egui::Label::new(Text::Caption.color(text, color)).wrap());
}

#[cfg(test)]
mod tests;
