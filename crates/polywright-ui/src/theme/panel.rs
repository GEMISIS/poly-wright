//! The shell's palette and type scale as panel-egui's [`Theme`], for what
//! panel-egui draws outside a panel (a Markdown preview's diagram, an
//! agent's flow) and for the file tree's rows, so they look like the rest
//! of the shell.

use eframe::egui::Context;
use panel_egui::Theme;

use super::series::{DARK_SERIES, LIGHT_SERIES};
use super::{Text, palette, radius, space};

/// The shell's palette and type scale as panel-egui's theme.
pub fn panel_theme(ctx: &Context) -> Theme {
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
