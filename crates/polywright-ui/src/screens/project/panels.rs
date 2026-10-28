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
pub(crate) mod frames;
pub(crate) mod host;
pub(crate) mod media;
pub(crate) mod surfaces;

use std::collections::BTreeMap;
use std::sync::Arc;

use eframe::egui::{Context, Ui};
use panel_egui::view::SurfaceKind;
use panel_egui::{FrameOutput, InvokeRequest, PanelView, RefreshRequest, Registry, Theme};
use panel_spec::presets::PresetLayers;
use panel_spec::spec::PanelSpec;
use panel_spec::{Catalog, PanelError};
use polywright_core::Command;
use polywright_core::worker::{
    ConflictCard, HostedPanel, InvokeAsk, PanelCommand, RunAsk, RunVerdict, SliceRequest,
    selections_for, slice_key,
};

use super::Ctx;
use crate::model::panels::{MediaArrival, Panels};
use crate::theme::{Text, Tone, colors, space};
use crate::widgets::{Banner, Button, Size, banner, disclosure};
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

/// The Spec drawer's title.
pub(crate) const SPEC: &str = "Spec";

/// What a web view says where its page would be, in a window with no web
/// host.
pub(crate) const NOT_AVAILABLE: &str = "Not available in this build";

/// What the approval strip's buttons say.
pub(crate) const RUN_ONCE: &str = "Run once";
/// See [`RUN_ONCE`].
pub(crate) const ALWAYS_ALLOW: &str = "Always allow";
/// See [`RUN_ONCE`].
pub(crate) const DENY: &str = "Deny";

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
}

/// Every panel's view.
pub(crate) struct PanelViews {
    /// Each listed panel's view, by id.
    pub(crate) pages: BTreeMap<String, PanelPage>,
    /// The components and packs panels may use.
    catalog: Arc<Catalog>,
    /// The window's live previews.
    pub(crate) live: LiveFrames,
}

impl Default for PanelViews {
    fn default() -> Self {
        Self {
            pages: BTreeMap::new(),
            catalog: Arc::new(Catalog::builtin()),
            live: LiveFrames::default(),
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
        for (panel, slices) in panels.take_slices() {
            if let Some(page) = self.pages.get_mut(&panel) {
                page.cache.arrived(slices);
                page.pictures.follow(&page.cache);
                page.view.refresh();
            }
        }
        for (panel, kind, key) in panels.take_created() {
            if let Some(page) = self.pages.get_mut(&panel) {
                page.view.item_created(&kind, &key);
            }
        }
        for (panel, item, slot, picture) in panels.take_pictures() {
            if let Some(page) = self.pages.get_mut(&panel) {
                page.pictures.arrived(egui, &item, &slot, picture);
            }
        }
        for (panel, item, slot, at_ms, picture) in panels.take_frames() {
            if let Some(page) = self.pages.get(&panel) {
                page.frames.arrived(egui, (&item, &slot), at_ms, picture);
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
                MediaArrival::Track(item, slot, track) => {
                    page.media.track_arrived(&item, &slot, track);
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
        self.live.sync(egui, registry, &panels.previews);
    }

    /// The worker listed `panels`: make a view for each new one with a
    /// spec, a new view for each whose spec changed (same place, same view
    /// state), and drop the rest.
    fn listed(&mut self, panels: &[HostedPanel]) {
        self.pages.retain(|id, _| {
            panels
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
            // Each panel's registry has its own web bridge, which knows the
            // panel's web views.
            let bridge = Arc::new(BridgeState::new(&panel.id));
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
            let page = PanelPage {
                view,
                spec: Arc::clone(spec),
                cache: SliceCache::default(),
                pictures: Pictures::default(),
                media: Media::default(),
                frames: VideoFrames::default(),
                bridge,
                dark: None,
            };
            self.pages.insert(panel.id.clone(), page);
        }
    }
}

/// The shell's palette and type scale as the panels' theme, so a panel
/// looks like the window around it (its accent, its surfaces, its series
/// hues) in either appearance.
pub(crate) fn panel_theme(visuals: &eframe::egui::Visuals) -> Theme {
    use crate::theme::series::{DARK_SERIES, LIGHT_SERIES};
    let p = crate::theme::palette::palette(visuals);
    let series = match visuals.dark_mode {
        true => DARK_SERIES.to_vec(),
        false => LIGHT_SERIES.to_vec(),
    };
    Theme {
        text: p.text,
        text_secondary: p.text_secondary,
        text_tertiary: p.text_tertiary,
        raised: p.raised,
        raised_hover: p.raised_hover,
        inset: p.inset,
        hairline: p.hairline,
        border: p.border,
        accent: p.accent,
        ok: p.success,
        info: p.info,
        warn: p.warning,
        error: p.danger,
        pending: p.secondary,
        series,
        radius: crate::theme::radius::CARD,
        gap: space::S8,
        label_gap: space::S4,
        field_gap: space::S12,
        group_gap: space::S16,
        section_gap: space::S20,
        card_padding: space::S16,
        grid_min_cell: 160.0,
        body_size: Text::Body.size(),
        mono_size: Text::Mono.size(),
        caption_size: Text::Caption.size(),
        heading_size: Text::Headline.size(),
        title_size: Text::Title.size(),
    }
}

/// Draw the panel `panel`, which the worker listed: its problems, its
/// approvals and runs, its view, and its Spec drawer.
pub(crate) fn show(ui: &mut Ui, ctx: &mut Ctx<'_>, panel: &HostedPanel) {
    let id = panel.id.as_str();
    header(ui, ctx, panel);
    let model = Arc::clone(&ctx.model.panels.model);
    if let Some(page) = ctx.panels.pages.get_mut(id) {
        let dark = ui.visuals().dark_mode;
        if page.dark != Some(dark) {
            page.view.set_theme(panel_theme(ui.visuals()));
            page.dark = Some(dark);
        }
        let host = UiHost {
            panel: id,
            cache: &page.cache,
            pictures: &page.pictures,
            media: &page.media,
            frames: &page.frames,
            web_live: crate::web::state(ui.ctx(), |web| web.live),
            live: &ctx.panels.live,
            model: &model,
        };
        let mut out = page.view.show(ui, &host);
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
        handle(ctx, id, out, state);
    }
    ui.add_space(space::S16);
    spec_drawer(ui, ctx, panel);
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

/// An agent button's request, as the worker takes it.
pub(crate) fn ask(request: InvokeRequest) -> InvokeAsk {
    InvokeAsk {
        agent: request.agent,
        prompt: request.prompt,
        items: request.items,
        region: request.region,
        halo: request.halo,
    }
}

/// Above the view: the panel's problems with "Ask to fix", what the store
/// refused, the runs waiting for approval, and the runs going.
fn header(ui: &mut Ui, ctx: &mut Ctx<'_>, panel: &HostedPanel) {
    let id = panel.id.as_str();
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

/// A run waiting for approval: what it runs, and Run once, Always allow
/// (two-way commands only) and Deny. The answer, when one was pressed.
fn approval(ui: &mut Ui, ask: &RunAsk, answering: bool) -> Option<RunVerdict> {
    let p = colors(ui);
    let text = format!("Run “{}”?", ask.title);
    let mut verdict = None;
    ui.horizontal_wrapped(|ui| {
        ui.label(Text::BodyStrong.color(text, p.text));
        ui.label(Text::Mono.color(ask.argv.join(" "), p.text_secondary));
        ui.label(Text::Caption.color(&ask.category, p.text_tertiary));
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
    });
    verdict
}

/// The Spec drawer: each component with its binding and packs, the
/// selections, and the problems.
fn spec_drawer(ui: &mut Ui, ctx: &mut Ctx<'_>, panel: &HostedPanel) {
    let mut asked = false;
    disclosure(ui, SPEC, |ui| {
        let p = colors(ui);
        let Some(spec) = &panel.spec else {
            ui.label(Text::Caption.color(BROKEN, p.text_tertiary));
            return;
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
            ui.add_space(space::S4);
        }
        for (name, selection) in &spec.selections {
            let declared = serde_json::to_string(selection).unwrap_or_default();
            ui.label(Text::Mono.color(format!("${name} {declared}"), p.text_secondary));
        }
        if !panel.errors.is_empty() {
            ui.add_space(space::S8);
            problems(ui, &panel.errors);
            asked = Button::secondary(ASK_FIX)
                .size(Size::Small)
                .name(format!("{ASK_FIX} (Spec)"))
                .show(ui)
                .clicked();
        }
    });
    if asked {
        ctx.outbox.push(Command::Panel(PanelCommand::AskFix {
            panel: panel.id.clone(),
            errors: panel.errors.clone(),
        }));
        ctx.ui_state.ask_agent(None);
    }
}

#[cfg(test)]
mod tests;
