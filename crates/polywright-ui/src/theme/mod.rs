//! The look of the shell: every color, font, size and motion comes from
//! here, and both themes are designed.
//!
//! - [`mod@palette`]: the color tokens ([`Palette`], [`Tone`], [`colors`]).
//! - [`text`]: the type scale ([`Text`]).
//! - [`fonts`]: the bundled fonts and their weights ([`Weight`]).
//! - [`art`]: the colors of painted illustrations ([`Art`]).
//! - [`metrics`]: spacing, radii, control heights, the shell's measurements
//!   and motion ([`space`], [`radius`], [`control`], [`shell`], [`motion`]).
//! - [`mod@series`]: the colors of a chart's series.
//! - [`panel`]: all of it as panel-egui's theme ([`panel::panel_theme`]).
//! - [`mod@syntax`]: the colors of highlighted code ([`syntax()`]).
//!
//! The shell follows the system's appearance by default; [`Appearance`]
//! lets the user pin light or dark.

pub mod art;
pub mod fonts;
pub mod metrics;
pub mod palette;
pub mod panel;
pub mod series;
pub mod syntax;
pub mod text;

use std::collections::BTreeMap;

use eframe::egui::{
    self, CornerRadius, Margin, Shadow, Stroke, Style, TextStyle, Theme, ThemePreference, Visuals,
    style::{ScrollStyle, Selection, WidgetVisuals},
};
use serde::{Deserialize, Serialize};

pub use art::{Art, DARK_ART, LIGHT_ART, art_of};
pub use fonts::{Weight, family, font};
pub use metrics::{control, motion, radius, shell, space};
pub use palette::{DARK, LIGHT, Palette, Tone, colors, palette, palette_of};
pub use syntax::{Syntax, syntax};
pub use text::Text;

/// Which theme the shell shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Appearance {
    /// Follow the system's light or dark setting.
    #[default]
    System,
    /// Always light.
    Light,
    /// Always dark.
    Dark,
}

impl Appearance {
    /// Every choice, in the order Settings offers them.
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    /// What Settings calls it.
    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }

    /// egui's preference for it.
    pub fn preference(self) -> ThemePreference {
        match self {
            Self::System => ThemePreference::System,
            Self::Light => ThemePreference::Light,
            Self::Dark => ThemePreference::Dark,
        }
    }
}

/// Install the fonts and both themes on `ctx`, showing `appearance`.
pub fn install(ctx: &egui::Context, appearance: Appearance) {
    fonts::install(ctx);
    for theme in [Theme::Dark, Theme::Light] {
        ctx.set_style_of(theme, style(theme));
    }
    ctx.set_theme(appearance.preference());
}

/// The complete style of `theme`.
pub fn style(theme: Theme) -> Style {
    let mut style = Style {
        visuals: visuals(theme),
        text_styles: text_styles(),
        animation_time: motion::HOVER,
        ..Style::default()
    };
    let spacing = &mut style.spacing;
    spacing.item_spacing = egui::vec2(space::S8, space::S8);
    spacing.button_padding = egui::vec2(space::S12, space::S4);
    spacing.interact_size.y = control::SMALL;
    spacing.window_margin = Margin::same(space::S16 as i8);
    spacing.menu_margin = Margin::same(space::S8 as i8);
    spacing.indent = space::S16;
    spacing.icon_width = 16.0;
    spacing.icon_spacing = space::S8;
    spacing.scroll = ScrollStyle {
        bar_width: 8.0,
        floating_width: 4.0,
        bar_inner_margin: 2.0,
        bar_outer_margin: 2.0,
        ..ScrollStyle::floating()
    };
    // An app shell, not a document: text is not selectable by default, so
    // dragging across a label never starts a stray selection. The few values
    // worth copying (paths, messages) opt back in.
    style.interaction.selectable_labels = false;
    style.interaction.tooltip_delay = 0.4;
    style
}

/// egui's built-in text styles, mapped onto the type scale.
fn text_styles() -> BTreeMap<TextStyle, egui::FontId> {
    BTreeMap::from([
        (TextStyle::Small, Text::Caption.font()),
        (TextStyle::Body, Text::Body.font()),
        (TextStyle::Button, Text::BodyStrong.font()),
        (TextStyle::Heading, Text::Title.font()),
        (TextStyle::Monospace, Text::Mono.font()),
    ])
}

/// A widget state's look: `fill` behind it, `border` around it, `text` on it.
fn state(fill: egui::Color32, border: egui::Color32, text: egui::Color32) -> WidgetVisuals {
    WidgetVisuals {
        bg_fill: fill,
        weak_bg_fill: fill,
        bg_stroke: Stroke::new(1.0, border),
        corner_radius: CornerRadius::same(radius::CONTROL),
        fg_stroke: Stroke::new(1.0, text),
        expansion: 0.0,
    }
}

/// egui's visuals for `theme`, from the palette.
fn visuals(theme: Theme) -> Visuals {
    let p = palette_of(theme);
    let mut v = match theme {
        Theme::Dark => Visuals::dark(),
        Theme::Light => Visuals::light(),
    };
    v.selection = Selection {
        bg_fill: p.accent.gamma_multiply(0.35),
        stroke: Stroke::new(1.0, p.accent),
    };
    v.hyperlink_color = p.accent_text;
    v.weak_text_color = Some(p.text_tertiary);
    v.panel_fill = p.base;
    v.window_fill = p.overlay;
    v.extreme_bg_color = p.inset;
    v.faint_bg_color = p.raised;
    v.code_bg_color = p.raised_hover;
    v.warn_fg_color = p.warning;
    v.error_fg_color = p.danger;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(radius::DIALOG);
    v.menu_corner_radius = CornerRadius::same(radius::CARD);
    v.window_shadow = Shadow {
        offset: [0, 8],
        blur: if theme == Theme::Dark { 28 } else { 24 },
        spread: 0,
        color: p.shadow,
    };
    v.popup_shadow = v.window_shadow;
    v.text_cursor.stroke = Stroke::new(2.0, p.accent);
    v.striped = false;
    v.indent_has_left_vline = false;
    v.widgets.noninteractive = state(p.raised, p.hairline, p.text);
    v.widgets.inactive = state(p.raised, p.border, p.text);
    v.widgets.hovered = state(p.raised_hover, p.border_strong, p.text);
    v.widgets.active = state(p.raised_hover, p.accent, p.text);
    v.widgets.open = state(p.raised_hover, p.border_strong, p.text);
    v
}

#[cfg(test)]
mod tests;
