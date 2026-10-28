//! What pipeui's renderer gets from the project window when it draws a
//! file's preview ([`PipeHost`]): the shell's widgets and palette, web
//! surfaces placed through the window's web host, pictures, and the prompt
//! for a web surface's network origin. A preview runs no commands and has
//! no problems to fix, so it asks for neither.

use std::path::Path;

use eframe::egui::{self, Context, Id, Margin, Stroke, StrokeKind, Ui, UiBuilder};
use pipeui_core::Catalog;
use pipeui_core::diag::Diagnostic;
use pipeui_core::payload::Payload;
use pipeui_egui::{
    Controls, Extension, FrameHost, ImageCache, ImageRequest, Picture, RenderHost, Surface, Theme,
};
use pipeui_web::{ElementContext, WebPage};

use crate::icons::{self, Icon};
use crate::theme::series::{DARK_SERIES, LIGHT_SERIES};
use crate::theme::{Text, Tone, colors, palette, radius, space};
use crate::web;
use crate::widgets::{Banner, Button, PipeControls, Size, banner};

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
    /// The shell's widgets.
    pub(crate) controls: PipeControls,
    /// The shell's palette as pipeui's theme.
    pub(crate) theme: Theme,
    /// Live app views' frames; none until the window hosts live views.
    pub(crate) frames: Option<&'a mut dyn FrameHost>,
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
                    ui.horizontal_wrapped(|ui| {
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

    fn approvals(&mut self, _ui: &mut Ui) {}

    fn ask_fix(&mut self, _node: &str, _issue: &Diagnostic) {}

    fn extension(&mut self, ui: &mut Ui, extension: Extension<'_>) -> Vec<(String, Payload)> {
        let note = pipeui_egui::host::unknown_note(&extension.element.kind);
        banner(ui, Banner::new(Tone::Warning, &note));
        Vec::new()
    }

    fn frames(&mut self) -> Option<&mut dyn FrameHost> {
        self.frames
            .as_mut()
            .map(|frames| &mut **frames as &mut dyn FrameHost)
    }
}

