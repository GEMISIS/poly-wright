//! The look of the shell: calm, modern, and equally at home in light and dark.
//!
//! The shell follows the system's light/dark setting. Both themes share one
//! shape language (rounded corners, comfortable spacing, quick animations) and
//! one accent, a clear blue, used only for selection, focus and "on" states so
//! it always means something.

use std::collections::BTreeMap;

use eframe::egui::{
    self, Color32, CornerRadius, FontId, Margin, Shadow, Stroke, Style, TextStyle, Theme,
    ThemePreference, Visuals,
    style::{Selection, WidgetVisuals},
};

/// The corner radius of buttons and other controls, in points.
pub(crate) const CORNER_RADIUS: u8 = 6;

/// The corner radius of windows, popovers and menus, in points.
pub(crate) const WINDOW_RADIUS: u8 = 8;

/// How long egui's own transitions (hover fades, switches) take, in seconds.
pub(crate) const ANIMATION_SECS: f32 = 0.1;

/// The colors of one theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Palette {
    /// The accent: selection, focus and "on" states.
    pub(crate) accent: Color32,
    /// A quiet tint of the accent, behind selected items.
    pub(crate) accent_muted: Color32,
    /// Text drawn on `accent_muted`.
    pub(crate) on_accent: Color32,
    /// Behind panels.
    pub(crate) panel: Color32,
    /// Behind windows and popovers.
    pub(crate) window: Color32,
    /// Behind scroll areas and text fields: the deepest background.
    pub(crate) extreme: Color32,
    /// A barely-there background, for striping and notes.
    pub(crate) faint: Color32,
    /// Separators and window outlines.
    pub(crate) border: Color32,
    /// A control at rest.
    pub(crate) widget: Color32,
    /// The outline of a control at rest.
    pub(crate) widget_border: Color32,
    /// A control under the pointer.
    pub(crate) widget_hovered: Color32,
    /// A control being pressed.
    pub(crate) widget_active: Color32,
    /// Body text.
    pub(crate) text: Color32,
    /// Headings and hovered text.
    pub(crate) text_strong: Color32,
    /// Secondary text.
    pub(crate) text_weak: Color32,
    /// A switch's track while it is off.
    pub(crate) track_off: Color32,
    /// A switch's knob.
    pub(crate) knob: Color32,
    /// Something finished well.
    pub(crate) good: Color32,
    /// Something needs attention.
    pub(crate) warn: Color32,
    /// Something failed.
    pub(crate) bad: Color32,
    /// Window and popover shadows.
    pub(crate) shadow: Color32,
}

/// The dark theme's colors.
pub(crate) const DARK: Palette = Palette {
    accent: Color32::from_rgb(88, 150, 255),
    accent_muted: Color32::from_rgb(38, 64, 107),
    on_accent: Color32::from_rgb(232, 240, 255),
    panel: Color32::from_rgb(27, 29, 33),
    window: Color32::from_rgb(34, 37, 42),
    extreme: Color32::from_rgb(20, 22, 25),
    faint: Color32::from_rgb(32, 35, 40),
    border: Color32::from_rgb(52, 56, 63),
    widget: Color32::from_rgb(44, 48, 55),
    widget_border: Color32::from_rgb(56, 61, 69),
    widget_hovered: Color32::from_rgb(54, 59, 68),
    widget_active: Color32::from_rgb(64, 70, 80),
    text: Color32::from_rgb(214, 218, 225),
    text_strong: Color32::from_rgb(242, 244, 247),
    text_weak: Color32::from_rgb(140, 147, 158),
    track_off: Color32::from_rgb(72, 78, 89),
    knob: Color32::from_rgb(245, 246, 248),
    good: Color32::from_rgb(94, 196, 130),
    warn: Color32::from_rgb(230, 180, 80),
    bad: Color32::from_rgb(240, 98, 98),
    shadow: Color32::from_black_alpha(96),
};

/// The light theme's colors.
pub(crate) const LIGHT: Palette = Palette {
    accent: Color32::from_rgb(37, 99, 235),
    accent_muted: Color32::from_rgb(219, 231, 253),
    on_accent: Color32::from_rgb(23, 70, 170),
    panel: Color32::from_rgb(246, 247, 249),
    window: Color32::from_rgb(255, 255, 255),
    extreme: Color32::from_rgb(255, 255, 255),
    faint: Color32::from_rgb(239, 241, 244),
    border: Color32::from_rgb(220, 224, 230),
    widget: Color32::from_rgb(234, 237, 241),
    widget_border: Color32::from_rgb(214, 219, 226),
    widget_hovered: Color32::from_rgb(224, 228, 234),
    widget_active: Color32::from_rgb(211, 217, 225),
    text: Color32::from_rgb(42, 46, 53),
    text_strong: Color32::from_rgb(16, 18, 22),
    text_weak: Color32::from_rgb(98, 105, 116),
    track_off: Color32::from_rgb(196, 202, 211),
    knob: Color32::from_rgb(255, 255, 255),
    good: Color32::from_rgb(22, 138, 72),
    warn: Color32::from_rgb(166, 104, 0),
    bad: Color32::from_rgb(204, 46, 46),
    shadow: Color32::from_black_alpha(36),
};

/// The palette of `theme`.
pub(crate) fn palette_of(theme: Theme) -> &'static Palette {
    match theme {
        Theme::Dark => &DARK,
        Theme::Light => &LIGHT,
    }
}

/// The palette that `visuals` were built from.
pub(crate) fn palette(visuals: &Visuals) -> &'static Palette {
    palette_of(if visuals.dark_mode {
        Theme::Dark
    } else {
        Theme::Light
    })
}

/// Install both themes on `ctx` and follow the system's light/dark setting.
pub(crate) fn install(ctx: &egui::Context) {
    for theme in [Theme::Dark, Theme::Light] {
        ctx.set_style_of(theme, style(theme));
    }
    ctx.set_theme(ThemePreference::System);
}

/// The complete style of `theme`.
pub(crate) fn style(theme: Theme) -> Style {
    let mut style = Style {
        visuals: visuals(theme),
        text_styles: text_styles(),
        animation_time: ANIMATION_SECS,
        ..Style::default()
    };
    let spacing = &mut style.spacing;
    spacing.item_spacing = egui::vec2(8.0, 6.0);
    spacing.button_padding = egui::vec2(10.0, 6.0);
    spacing.interact_size.y = 24.0;
    spacing.window_margin = Margin::same(12);
    spacing.menu_margin = Margin::same(8);
    spacing.indent = 16.0;
    // An app shell, not a document: text is not selectable by default, so
    // dragging across a label never starts a stray selection. The few values
    // worth copying (paths) opt back in.
    style.interaction.selectable_labels = false;
    style
}

fn text_styles() -> BTreeMap<TextStyle, FontId> {
    BTreeMap::from([
        (TextStyle::Small, FontId::proportional(11.0)),
        (TextStyle::Body, FontId::proportional(14.0)),
        (TextStyle::Button, FontId::proportional(14.0)),
        (TextStyle::Heading, FontId::proportional(20.0)),
        (TextStyle::Monospace, FontId::monospace(13.0)),
    ])
}

fn visuals(theme: Theme) -> Visuals {
    let p = palette_of(theme);
    let mut v = match theme {
        Theme::Dark => Visuals::dark(),
        Theme::Light => Visuals::light(),
    };
    v.selection = Selection {
        bg_fill: p.accent_muted,
        stroke: Stroke::new(1.0, p.on_accent),
    };
    v.hyperlink_color = p.accent;
    v.weak_text_color = Some(p.text_weak);
    v.panel_fill = p.panel;
    v.window_fill = p.window;
    v.extreme_bg_color = p.extreme;
    v.faint_bg_color = p.faint;
    v.code_bg_color = p.faint;
    v.warn_fg_color = p.warn;
    v.error_fg_color = p.bad;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(WINDOW_RADIUS);
    v.menu_corner_radius = CornerRadius::same(WINDOW_RADIUS);
    v.window_shadow = Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: p.shadow,
    };
    v.popup_shadow = Shadow {
        offset: [0, 4],
        blur: 14,
        spread: 0,
        color: p.shadow,
    };
    let radius = CornerRadius::same(CORNER_RADIUS);
    v.widgets.noninteractive = WidgetVisuals {
        bg_fill: p.window,
        weak_bg_fill: p.window,
        bg_stroke: Stroke::new(1.0, p.border),
        corner_radius: radius,
        fg_stroke: Stroke::new(1.0, p.text),
        expansion: 0.0,
    };
    v.widgets.inactive = WidgetVisuals {
        bg_fill: p.widget,
        weak_bg_fill: p.widget,
        bg_stroke: Stroke::new(1.0, p.widget_border),
        corner_radius: radius,
        fg_stroke: Stroke::new(1.0, p.text),
        expansion: 0.0,
    };
    v.widgets.hovered = WidgetVisuals {
        bg_fill: p.widget_hovered,
        weak_bg_fill: p.widget_hovered,
        bg_stroke: Stroke::new(1.0, p.widget_border),
        corner_radius: radius,
        fg_stroke: Stroke::new(1.5, p.text_strong),
        expansion: 1.0,
    };
    v.widgets.active = WidgetVisuals {
        bg_fill: p.widget_active,
        weak_bg_fill: p.widget_active,
        bg_stroke: Stroke::new(1.0, p.accent),
        corner_radius: radius,
        fg_stroke: Stroke::new(1.5, p.text_strong),
        expansion: 1.0,
    };
    v.widgets.open = WidgetVisuals {
        bg_fill: p.widget_hovered,
        weak_bg_fill: p.widget_hovered,
        bg_stroke: Stroke::new(1.0, p.widget_border),
        corner_radius: radius,
        fg_stroke: Stroke::new(1.0, p.text_strong),
        expansion: 0.0,
    };
    v
}

#[cfg(test)]
mod tests;
