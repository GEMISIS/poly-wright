//! What a pipeui panel's renderer gets from the project window
//! ([`PipeHost`]): the shell's widgets and palette, web surfaces placed
//! through the window's web host, pictures decoded by the worker, the
//! inline approval strip, "Ask the agent to fix", and PolyWright's own
//! `diagram` element.

use std::collections::BTreeMap;
use std::path::Path;

use eframe::egui::{self, Context, Id, Stroke, StrokeKind, Ui};
use pipeui_core::Catalog;
use pipeui_core::diag::Diagnostic;
use pipeui_core::engine::RunId;
use pipeui_core::host::ApprovalRequest;
use pipeui_core::payload::{Payload, Signal};
use pipeui_egui::{
    Controls, Extension, ImageCache, ImageRequest, Picture, RenderHost, Surface, Theme,
};
use pipeui_web::{ElementContext, WebPage};
use polywright_core::worker::{PipeCommand, PipeVerdict};

use crate::theme::series::{DARK_SERIES, LIGHT_SERIES};
use crate::theme::{Text, Tone, colors, palette, radius, space};
use crate::views::diagram::{self, DiagramAction, DiagramState};
use crate::web;
use crate::widgets::{Banner, Button, PipeControls, Size, banner};

/// What the approval strip's buttons say.
pub(crate) const RUN_ONCE: &str = "Run once";
/// See [`RUN_ONCE`].
pub(crate) const ALWAYS_ALLOW: &str = "Always allow";
/// See [`RUN_ONCE`].
pub(crate) const DENY: &str = "Deny";

/// The panel's place in the project.
pub(crate) struct Place<'a> {
    /// The panel's id.
    pub(crate) panel: &'a str,
    /// Its folder, relative to the project root.
    pub(crate) folder: &'a str,
    /// The project's root.
    pub(crate) root: &'a Path,
    /// The network origins the user allowed this panel.
    pub(crate) allowed: &'a [String],
    /// The elements PolyWright offers.
    pub(crate) catalog: &'a Catalog,
}

/// One pipeui panel's host for a frame.
pub(crate) struct PipeHost<'a> {
    /// Where the panel is.
    pub(crate) place: Place<'a>,
    /// The panel's decoded pictures.
    pub(crate) images: &'a mut ImageCache,
    /// The commands waiting for the user's approval, oldest first.
    pub(crate) approvals: &'a [ApprovalRequest],
    /// The runs the user answered that the worker has not closed yet.
    pub(crate) answering: &'a [RunId],
    /// The shell's widgets.
    pub(crate) controls: PipeControls,
    /// The shell's palette as pipeui's theme.
    pub(crate) theme: Theme,
    /// What the panel asks of the worker this frame.
    pub(crate) commands: Vec<PipeCommand>,
    /// What the panel's diagrams asked the window to do this frame.
    pub(crate) diagram_actions: Vec<DiagramAction>,
    /// Whether the user asked the agent to fix something this frame.
    pub(crate) asked_fix: bool,
}

/// The shell's palette and type scale as pipeui's theme.
pub(crate) fn theme(ctx: &Context) -> Theme {
    let style = ctx.global_style();
    let p = palette(&style.visuals);
    let series = match style.visuals.dark_mode {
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
        radius: radius::CARD,
        gap: space::S8,
        body_size: Text::Body.size(),
        mono_size: Text::Mono.size(),
        caption_size: Text::Caption.size(),
        heading_size: Text::Headline.size(),
        title_size: Text::Title.size(),
    }
}

/// The instance key of the surface `key` of panel `panel`, unique in the
/// window.
pub(crate) fn surface_key(panel: &str, key: &str) -> String {
    format!("{panel}:{key}")
}

/// What a web surface's placeholder says when there is no web host.
pub(crate) fn placeholder_note(kind: &str) -> String {
    format!("{kind} shows here in the desktop app")
}

impl RenderHost for PipeHost<'_> {
    fn controls(&self) -> &dyn Controls {
        &self.controls
    }

    fn theme(&self) -> &Theme {
        &self.theme
    }

    fn surface(&mut self, ui: &mut Ui, surface: Surface<'_>) -> Vec<(String, Payload)> {
        let key = surface_key(self.place.panel, surface.key);
        let id = Id::unique(("polywright-pipe-surface", &key));
        let (live, failed) = web::state(ui.ctx(), |web| (web.live, web.failed.get(&key).cloned()));
        let cx = ElementContext {
            key: &key,
            panel: self.place.panel,
            folder: self.place.folder,
            root: self.place.root,
            allowed: self.place.allowed,
            catalog: self.place.catalog,
        };
        let page = WebPage::for_element(&cx, surface.element);
        let note = match (live, page, failed) {
            (true, Ok(page), None) => {
                let p = colors(ui);
                ui.painter().rect_stroke(
                    surface.rect,
                    radius::CARD,
                    Stroke::new(1.0, p.hairline),
                    StrokeKind::Outside,
                );
                web::show_pipe(ui, self.place.panel, page, surface.rect);
                return web::offer(ui.ctx(), &key, surface.values, surface.inbox);
            }
            (_, _, Some(why)) | (_, Err(why), None) => why,
            (false, Ok(_), None) => placeholder_note(surface.kind),
        };
        pipeui_egui::host::placeholder(ui, &self.theme, id, surface.rect, &note);
        Vec::new()
    }

    fn image(&mut self, _ctx: &Context, request: &ImageRequest<'_>) -> Picture {
        self.images.get(request)
    }

    fn approvals(&mut self, ui: &mut Ui) {
        for request in self.approvals {
            let answering = self.answering.contains(&request.run);
            if let Some(verdict) = approval(ui, self.place.panel, request, answering) {
                self.commands.push(PipeCommand::Approve {
                    panel: self.place.panel.to_owned(),
                    run: request.run,
                    verdict,
                });
            }
        }
    }

    fn ask_fix(&mut self, node: &str, issue: &Diagnostic) {
        self.asked_fix = true;
        self.commands.push(PipeCommand::AskFix {
            panel: self.place.panel.to_owned(),
            node: node.to_owned(),
            diagnostic: issue.clone(),
        });
    }

    fn extension(&mut self, ui: &mut Ui, extension: Extension<'_>) -> Vec<(String, Payload)> {
        match extension.element.kind.as_str() {
            "diagram" => self.diagram(ui, &extension),
            other => {
                let note = pipeui_egui::host::unknown_note(other);
                banner(ui, Banner::new(Tone::Warning, &note));
                Vec::new()
            }
        }
    }
}

impl PipeHost<'_> {
    /// A `diagram`: the Mermaid source on its `value` port, else its
    /// `source` prop, drawn natively; `select` with the node the user
    /// selected, when it changes.
    fn diagram(&mut self, ui: &mut Ui, extension: &Extension<'_>) -> Vec<(String, Payload)> {
        let piped = extension
            .values
            .get("value")
            .and_then(Signal::payload)
            .map(|payload| String::from_utf8_lossy(&payload.data).into_owned());
        let source = piped
            .or_else(|| {
                let source = extension.element.prop("source")?;
                source.as_str().map(str::to_owned)
            })
            .unwrap_or_default();
        let key = Id::unique(("polywright-pipe-diagram", self.place.panel, extension.key));
        let mut state: DiagramState = ui.data_mut(|data| data.get_temp(key)).unwrap_or_default();
        let before = state.selected_node();
        let action = diagram::show(ui, extension.key, &source, &BTreeMap::new(), &mut state);
        let after = state.selected_node();
        ui.data_mut(|data| data.insert_temp(key, state));
        self.diagram_actions.extend(action);
        match after.filter(|node| before.as_ref() != Some(node)) {
            Some(node) => {
                let mut event = pipeui_core::wellknown::Event::new("select");
                event.hit = Some(serde_json::Value::String(node));
                let mime = pipeui_core::mime::Mime::parse(pipeui_core::wellknown::EVENT)
                    .unwrap_or(pipeui_core::Mime::json());
                let value = serde_json::to_value(event).unwrap_or_default();
                vec![("select".to_owned(), Payload::json_as(mime, &value))]
            }
            None => Vec::new(),
        }
    }
}

/// The approval strip for `request` in `panel`: what would run and why it
/// asks, with Run once, Always allow (only for a two-way command) and
/// Deny, shown busy while the answer is on its way. Returns the user's
/// answer the frame they give it.
fn approval(
    ui: &mut Ui,
    panel: &str,
    request: &ApprovalRequest,
    answering: bool,
) -> Option<PipeVerdict> {
    let p = colors(ui);
    let command = &request.command;
    let mut verdict = None;
    egui::Frame::NONE
        .fill(p.warning_subtle)
        .corner_radius(radius::CONTROL)
        .inner_margin(egui::Margin::symmetric(space::S12 as i8, space::S8 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let title = format!("Run \u{201c}{}\u{201d}?", command.title);
            ui.label(Text::BodyStrong.color(title, p.text));
            ui.label(Text::Mono.color(command.argv.join(" "), p.text_secondary));
            let why = match request.can_remember() {
                true => format!(
                    "A {} command. It asks before it runs.",
                    command.category.as_str()
                ),
                false => format!(
                    "A one-way {} command: it asks every time.",
                    command.category.as_str()
                ),
            };
            ui.label(Text::Caption.color(why, p.text_tertiary));
            ui.add_space(space::S4);
            ui.horizontal(|ui| {
                let name = |label: &str| format!("{label}: {} in {panel}", command.title);
                let run = Button::primary(RUN_ONCE)
                    .size(Size::Small)
                    .loading(answering)
                    .enabled(!answering)
                    .name(name(RUN_ONCE))
                    .show(ui);
                if run.clicked() {
                    verdict = Some(PipeVerdict::Once);
                }
                if request.can_remember()
                    && Button::secondary(ALWAYS_ALLOW)
                        .size(Size::Small)
                        .enabled(!answering)
                        .name(name(ALWAYS_ALLOW))
                        .show(ui)
                        .clicked()
                {
                    verdict = Some(PipeVerdict::Always);
                }
                let deny = Button::ghost(DENY)
                    .size(Size::Small)
                    .enabled(!answering)
                    .name(name(DENY))
                    .show(ui);
                if deny.clicked() {
                    verdict = Some(PipeVerdict::Deny);
                }
            });
        });
    ui.add_space(space::S8);
    verdict
}
