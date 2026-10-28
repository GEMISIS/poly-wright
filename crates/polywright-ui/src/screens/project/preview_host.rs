//! What pipeui's renderer gets from the project window when it draws a
//! file's preview (a Mermaid graph in a Markdown file, [`PipeHost`]): the
//! shell's widgets and palette, and pictures. A preview runs no commands,
//! hosts no web pages and has no problems to fix, so it asks for none of
//! them.

use eframe::egui::{Context, Id, Ui};
use pipeui_core::diag::Diagnostic;
use pipeui_core::payload::Payload;
use pipeui_egui::{
    Controls, Extension, FrameHost, ImageCache, ImageRequest, Picture, RenderHost, Surface, Theme,
};

use crate::theme::series::{DARK_SERIES, LIGHT_SERIES};
use crate::theme::{Text, Tone, palette, radius, space};
use crate::widgets::{Banner, PipeControls, banner};

/// The preview's place in the project.
pub(crate) struct Place<'a> {
    /// The preview's id.
    pub(crate) panel: &'a str,
}

/// One preview's host for a frame.
pub(crate) struct PipeHost<'a> {
    /// Where the preview is.
    pub(crate) place: Place<'a>,
    /// The preview's decoded pictures.
    pub(crate) images: &'a mut ImageCache,
    /// The shell's widgets.
    pub(crate) controls: PipeControls,
    /// The shell's palette as pipeui's theme.
    pub(crate) theme: Theme,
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

/// What a surface in a preview says where it would be.
pub(crate) fn placeholder_note(kind: &str) -> String {
    format!("{kind} shows here in a panel")
}

impl RenderHost for PipeHost<'_> {
    fn controls(&self) -> &dyn Controls {
        &self.controls
    }

    fn theme(&self) -> &Theme {
        &self.theme
    }

    fn surface(&mut self, ui: &mut Ui, surface: Surface<'_>) -> Vec<(String, Payload)> {
        let id = Id::unique(("polywright-preview-surface", self.place.panel, surface.key));
        let note = placeholder_note(surface.kind);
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
        None
    }
}


#[cfg(test)]
mod tests;
