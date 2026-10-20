//! What a pipeui panel's renderer gets from the project window
//! ([`PipeHost`]): the shell's widgets and palette, web surfaces placed
//! through the window's web host, pictures decoded by the worker, the
//! inline approval strip, "Ask the agent to fix", the prompt for a web
//! surface's network origin, and PolyWright's own `diagram` element.

use std::collections::BTreeMap;
use std::path::Path;

use eframe::egui::{self, Context, Id, Margin, Stroke, StrokeKind, Ui, UiBuilder};
use pipeui_core::Catalog;
use pipeui_core::diag::Diagnostic;
use pipeui_core::engine::RunId;
use pipeui_core::host::{ApprovalRequest, ResolvedCommand};
use pipeui_core::payload::{Payload, Signal};
use pipeui_egui::{
    Controls, Extension, ImageCache, ImageRequest, Picture, RenderHost, Surface, Theme,
};
use pipeui_web::{ElementContext, WebPage};
use polywright_core::worker::{PipeCommand, PipeVerdict};

use crate::icons::{self, Icon};
use crate::theme::series::{DARK_SERIES, LIGHT_SERIES};
use crate::theme::{Text, Tone, colors, palette, radius, space};
use crate::views::diagram::{self, DiagramAction, DiagramState, NodeDetail};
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

/// What the network prompt's buttons say.
pub(crate) const ALLOW: &str = "Allow";
/// See [`ALLOW`].
pub(crate) const DONT_ALLOW: &str = "Don’t allow";

/// What the network prompt asks about `origin`.
pub(crate) fn wants(origin: &str) -> String {
    let host = origin.strip_prefix("https://").unwrap_or(origin);
    format!("This panel wants to load from {host}")
}

/// The network origins a web surface's element declares, in its
/// `capabilities.network`.
pub(crate) fn origins(element: &pipeui_core::doc::Element) -> Vec<String> {
    let declared = element
        .prop("capabilities")
        .and_then(|capabilities| capabilities.get("network"))
        .and_then(serde_json::Value::as_array);
    let strings = declared
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_str);
    strings.map(str::to_owned).collect()
}

/// The prompt for `origin`, a network origin the panel `panel` declared:
/// Allow or Don't allow, kept for this project.
fn ask_network(ui: &mut Ui, panel: &str, origin: &str) {
    let p = colors(ui);
    egui::Frame::NONE
        .fill(p.raised)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(radius::CARD)
        .inner_margin(Margin::same(space::S16 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = space::S12;
                icons::show(ui, Icon::External, 18.0, p.accent_text);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = space::S4;
                    ui.add(egui::Label::new(Text::BodyStrong.color(wants(origin), p.text)).wrap());
                    let why = "It loads from the internet only if you allow it. You can change \
                               this later by asking the Project Agent.";
                    ui.add(egui::Label::new(Text::Callout.color(why, p.text_secondary)).wrap());
                    ui.add_space(space::S4);
                    ui.horizontal(|ui| {
                        let allow = Button::primary(ALLOW).size(Size::Small).show(ui).clicked();
                        let deny = Button::secondary(DONT_ALLOW)
                            .size(Size::Small)
                            .show(ui)
                            .clicked();
                        if allow || deny {
                            let decision = (panel.to_owned(), origin.to_owned(), allow);
                            web::state(ui.ctx(), |web| {
                                web.origins
                                    .entry(panel.to_owned())
                                    .or_default()
                                    .insert(origin.to_owned(), allow);
                                web.decided.push(decision);
                            });
                        }
                    });
                });
            });
        });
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
        let panel = self.place.panel;
        let (live, failed, decided) = web::state(ui.ctx(), |web| {
            let decided = web.origins.get(panel).cloned().unwrap_or_default();
            (web.live, web.failed.get(&key).cloned(), decided)
        });
        let undecided = origins(surface.element)
            .into_iter()
            .find(|origin| !decided.contains_key(origin));
        if let Some(origin) = undecided {
            let mut prompt = ui.new_child(UiBuilder::new().id_salt(id).max_rect(surface.rect));
            ask_network(&mut prompt, panel, &origin);
            return Vec::new();
        }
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

/// A `diagram`'s `details` prop, by node id: each node's text, file and
/// panel, where they are strings. Anything else is left out.
pub(crate) fn details(prop: Option<&serde_json::Value>) -> BTreeMap<String, NodeDetail> {
    let nodes = prop
        .and_then(serde_json::Value::as_object)
        .into_iter()
        .flatten();
    nodes
        .map(|(node, detail)| {
            let text = |key: &str| detail.get(key).and_then(|v| v.as_str()).map(str::to_owned);
            let shown = NodeDetail {
                text: text("text"),
                file: text("file"),
                panel: text("panel"),
            };
            (node.clone(), shown)
        })
        .collect()
}

impl PipeHost<'_> {
    /// A `diagram`: the Mermaid source on its `value` port, else its
    /// `source` prop, drawn natively with what its `details` prop says of
    /// each node; `select` with the node the user selected, when it
    /// changes.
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
        let details = details(extension.element.prop("details"));
        let action = diagram::show(ui, extension.key, &source, &details, &mut state);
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

/// Everything about `command` that decides what it does, as the approval
/// strip shows it: its own variables (one such as `NODE_OPTIONS` or `PATH`
/// changes what runs), its arguments quoted where a space or symbol would
/// blur where one ends, and its folder when it isn't the project root.
pub(crate) fn command_line(command: &ResolvedCommand) -> String {
    let quote = |text: &str| {
        let plain = !text.is_empty()
            && text
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c));
        match plain {
            true => text.to_owned(),
            false => format!("'{}'", text.replace('\'', r"'\''")),
        }
    };
    let env = command
        .env
        .iter()
        .map(|(name, value)| format!("{name}={}", quote(value)));
    let argv = command.argv.iter().map(|arg| quote(arg));
    let mut line = env.chain(argv).collect::<Vec<_>>().join(" ");
    if let Some(cwd) = &command.cwd {
        line.push_str(&format!("  (in {cwd})"));
    }
    line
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
            ui.label(Text::Mono.color(command_line(command), p.text_secondary));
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
