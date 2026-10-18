//! The color tokens of both themes.
//!
//! Dark separates surfaces by layered fills and hairlines; light adds a
//! whisper of shadow under cards. The accent, PolyWright orange, marks the
//! primary action, selection and "the agent is working", and nothing else.
//! Green means healthy or done, amber "needs you", red failed.

use eframe::egui::{Color32, Theme, Ui, Visuals};

/// Every color the shell paints with. Nothing outside the theme spells a
/// color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    /// Behind everything, and the status bar.
    pub canvas: Color32,
    /// The main content area.
    pub base: Color32,
    /// The nav and the drawer.
    pub sidebar: Color32,
    /// The toolbar.
    pub toolbar: Color32,
    /// Cards.
    pub raised: Color32,
    /// A card or control under the pointer.
    pub raised_hover: Color32,
    /// Popovers, menus and dialogs.
    pub overlay: Color32,
    /// Inputs, code and diffs.
    pub inset: Color32,
    /// The faintest line: between rows, around cards.
    pub hairline: Color32,
    /// Around controls.
    pub border: Color32,
    /// Around a control under the pointer.
    pub border_strong: Color32,
    /// Body text and titles.
    pub text: Color32,
    /// Descriptions.
    pub text_secondary: Color32,
    /// Hints, timestamps and metadata.
    pub text_tertiary: Color32,
    /// Disabled controls.
    pub text_disabled: Color32,
    /// Text on a solid accent fill.
    pub on_accent: Color32,
    /// PolyWright orange.
    pub accent: Color32,
    /// The accent under the pointer.
    pub accent_hover: Color32,
    /// The accent being pressed.
    pub accent_pressed: Color32,
    /// A tint of the accent behind selected and agent things.
    pub accent_subtle: Color32,
    /// The outline of an accent tint.
    pub accent_subtle_border: Color32,
    /// Accent-colored text on its tint.
    pub accent_text: Color32,
    /// Healthy or done.
    pub success: Color32,
    /// The tint behind success.
    pub success_subtle: Color32,
    /// Needs you.
    pub warning: Color32,
    /// The tint behind a warning.
    pub warning_subtle: Color32,
    /// Failed.
    pub danger: Color32,
    /// The tint behind a failure.
    pub danger_subtle: Color32,
    /// Information, and the user's own messages.
    pub info: Color32,
    /// The tint behind information.
    pub info_subtle: Color32,
    /// The outline of an information tint.
    pub info_border: Color32,
    /// Soft shadows under popovers and dialogs.
    pub shadow: Color32,
    /// The whisper of shadow under cards: transparent in dark.
    pub card_shadow: Color32,
    /// The dimming behind a modal dialog.
    pub scrim: Color32,
    /// A switch's or slider's knob.
    pub knob: Color32,
    /// The soft shadow under a knob.
    pub knob_shadow: Color32,
    /// The logo tile's gradient, top left to bottom right.
    pub logo: [Color32; 2],
    /// The logo's mark, drawn on the tile.
    pub logo_mark: Color32,
}

/// The dark theme.
pub const DARK: Palette = Palette {
    canvas: Color32::from_rgb(0x12, 0x14, 0x17),
    base: Color32::from_rgb(0x16, 0x18, 0x1B),
    sidebar: Color32::from_rgb(0x1A, 0x1D, 0x21),
    toolbar: Color32::from_rgb(0x1B, 0x1E, 0x22),
    raised: Color32::from_rgb(0x1F, 0x22, 0x26),
    raised_hover: Color32::from_rgb(0x25, 0x29, 0x30),
    overlay: Color32::from_rgb(0x23, 0x27, 0x2C),
    inset: Color32::from_rgb(0x10, 0x12, 0x15),
    hairline: Color32::from_rgb(0x26, 0x2A, 0x2F),
    border: Color32::from_rgb(0x30, 0x35, 0x3B),
    border_strong: Color32::from_rgb(0x3D, 0x43, 0x4A),
    text: Color32::from_rgb(0xEC, 0xEE, 0xF1),
    text_secondary: Color32::from_rgb(0xA4, 0xAA, 0xB3),
    text_tertiary: Color32::from_rgb(0x6E, 0x75, 0x7F),
    text_disabled: Color32::from_rgb(0x4E, 0x54, 0x5C),
    on_accent: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    accent: Color32::from_rgb(0xE0, 0x7A, 0x35),
    accent_hover: Color32::from_rgb(0xEA, 0x88, 0x43),
    accent_pressed: Color32::from_rgb(0xC9, 0x6A, 0x2A),
    accent_subtle: Color32::from_rgb(0x2E, 0x22, 0x19),
    accent_subtle_border: Color32::from_rgb(0x5A, 0x3A, 0x22),
    accent_text: Color32::from_rgb(0xF2, 0xA5, 0x6E),
    success: Color32::from_rgb(0x5B, 0xC4, 0x8A),
    success_subtle: Color32::from_rgb(0x18, 0x29, 0x1F),
    warning: Color32::from_rgb(0xE5, 0xB4, 0x54),
    warning_subtle: Color32::from_rgb(0x2E, 0x26, 0x14),
    danger: Color32::from_rgb(0xEF, 0x6B, 0x6B),
    danger_subtle: Color32::from_rgb(0x2F, 0x1A, 0x1C),
    info: Color32::from_rgb(0x7F, 0xB0, 0xF0),
    info_subtle: Color32::from_rgb(0x18, 0x22, 0x2F),
    info_border: Color32::from_rgb(0x26, 0x38, 0x4F),
    shadow: Color32::from_black_alpha(140),
    card_shadow: Color32::TRANSPARENT,
    scrim: Color32::from_black_alpha(140),
    knob: Color32::WHITE,
    knob_shadow: Color32::from_black_alpha(60),
    logo: [
        Color32::from_rgb(0xE0, 0x7A, 0x35),
        Color32::from_rgb(0xC2, 0x55, 0x2A),
    ],
    logo_mark: Color32::WHITE,
};

/// The light theme.
pub const LIGHT: Palette = Palette {
    canvas: Color32::from_rgb(0xEC, 0xEE, 0xF1),
    base: Color32::from_rgb(0xF7, 0xF7, 0xF8),
    sidebar: Color32::from_rgb(0xF1, 0xF2, 0xF4),
    toolbar: Color32::from_rgb(0xF7, 0xF7, 0xF8),
    raised: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    raised_hover: Color32::from_rgb(0xF5, 0xF6, 0xF8),
    overlay: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    inset: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    hairline: Color32::from_rgb(0xE4, 0xE6, 0xEA),
    border: Color32::from_rgb(0xD8, 0xDB, 0xE0),
    border_strong: Color32::from_rgb(0xC3, 0xC7, 0xCE),
    text: Color32::from_rgb(0x1C, 0x1E, 0x21),
    text_secondary: Color32::from_rgb(0x5A, 0x60, 0x69),
    text_tertiary: Color32::from_rgb(0x8A, 0x90, 0x99),
    text_disabled: Color32::from_rgb(0xB4, 0xB8, 0xBE),
    on_accent: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    accent: Color32::from_rgb(0xD2, 0x65, 0x1E),
    accent_hover: Color32::from_rgb(0xDE, 0x71, 0x28),
    accent_pressed: Color32::from_rgb(0xB9, 0x58, 0x1A),
    accent_subtle: Color32::from_rgb(0xFB, 0xEB, 0xDF),
    accent_subtle_border: Color32::from_rgb(0xF1, 0xCB, 0xAE),
    accent_text: Color32::from_rgb(0xB0, 0x52, 0x1A),
    success: Color32::from_rgb(0x1E, 0x8A, 0x52),
    success_subtle: Color32::from_rgb(0xE2, 0xF3, 0xE9),
    warning: Color32::from_rgb(0x9A, 0x6A, 0x00),
    warning_subtle: Color32::from_rgb(0xFB, 0xF0, 0xD6),
    danger: Color32::from_rgb(0xC9, 0x35, 0x35),
    danger_subtle: Color32::from_rgb(0xFB, 0xE4, 0xE4),
    info: Color32::from_rgb(0x2C, 0x63, 0xB5),
    info_subtle: Color32::from_rgb(0xE6, 0xEE, 0xFA),
    info_border: Color32::from_rgb(0xC9, 0xDA, 0xF2),
    shadow: Color32::from_black_alpha(36),
    card_shadow: Color32::from_black_alpha(15),
    scrim: Color32::from_black_alpha(64),
    knob: Color32::WHITE,
    knob_shadow: Color32::from_black_alpha(40),
    logo: [
        Color32::from_rgb(0xE0, 0x7A, 0x35),
        Color32::from_rgb(0xC2, 0x55, 0x2A),
    ],
    logo_mark: Color32::WHITE,
};

/// The palette of `theme`.
pub fn palette_of(theme: Theme) -> &'static Palette {
    match theme {
        Theme::Dark => &DARK,
        Theme::Light => &LIGHT,
    }
}

/// The palette `visuals` were built from.
pub fn palette(visuals: &Visuals) -> &'static Palette {
    palette_of(if visuals.dark_mode {
        Theme::Dark
    } else {
        Theme::Light
    })
}

/// The palette `ui` paints with.
pub fn colors(ui: &Ui) -> &'static Palette {
    palette(ui.visuals())
}

/// What a tag, dot or value means, which decides its colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tone {
    /// Nothing to celebrate or worry about.
    Neutral,
    /// The agent, a selection, or the primary action.
    Accent,
    /// Healthy or done.
    Success,
    /// Needs the user.
    Warning,
    /// Failed.
    Danger,
    /// For information.
    Info,
}

impl Palette {
    /// The strong color of `tone`: text, dots and icons.
    pub fn tone(&self, tone: Tone) -> Color32 {
        match tone {
            Tone::Neutral => self.text_secondary,
            Tone::Accent => self.accent_text,
            Tone::Success => self.success,
            Tone::Warning => self.warning,
            Tone::Danger => self.danger,
            Tone::Info => self.info,
        }
    }

    /// The tint behind something in `tone`.
    pub fn tone_subtle(&self, tone: Tone) -> Color32 {
        match tone {
            Tone::Neutral => self.raised_hover,
            Tone::Accent => self.accent_subtle,
            Tone::Success => self.success_subtle,
            Tone::Warning => self.warning_subtle,
            Tone::Danger => self.danger_subtle,
            Tone::Info => self.info_subtle,
        }
    }

    /// A dot's color in `tone`: the accent itself rather than its text tint.
    pub fn tone_dot(&self, tone: Tone) -> Color32 {
        match tone {
            Tone::Accent => self.accent,
            Tone::Neutral => self.text_tertiary,
            other => self.tone(other),
        }
    }
}

/// The hues a monogram tile can take: orange, green, blue, violet, teal and
/// rose, each as `(fill, text)` for dark and for light.
pub const MONOGRAM_HUES: [[(Color32, Color32); 2]; 6] = [
    [
        (Color32::from_rgb(0x3A, 0x26, 0x18), Color32::from_rgb(0xF2, 0xA5, 0x6E)),
        (Color32::from_rgb(0xFB, 0xE4, 0xD2), Color32::from_rgb(0xA8, 0x4C, 0x14)),
    ],
    [
        (Color32::from_rgb(0x1B, 0x33, 0x26), Color32::from_rgb(0x7F, 0xD6, 0xA4)),
        (Color32::from_rgb(0xDC, 0xF2, 0xE5), Color32::from_rgb(0x1A, 0x7A, 0x48)),
    ],
    [
        (Color32::from_rgb(0x1A, 0x29, 0x3D), Color32::from_rgb(0x8F, 0xBC, 0xF5)),
        (Color32::from_rgb(0xDF, 0xEA, 0xFA), Color32::from_rgb(0x2A, 0x5C, 0xA8)),
    ],
    [
        (Color32::from_rgb(0x2B, 0x22, 0x3F), Color32::from_rgb(0xBC, 0xA4, 0xF5)),
        (Color32::from_rgb(0xEA, 0xE3, 0xFA), Color32::from_rgb(0x5E, 0x42, 0xB0)),
    ],
    [
        (Color32::from_rgb(0x16, 0x31, 0x33), Color32::from_rgb(0x74, 0xD3, 0xD0)),
        (Color32::from_rgb(0xD9, 0xF1, 0xF0), Color32::from_rgb(0x16, 0x76, 0x74)),
    ],
    [
        (Color32::from_rgb(0x3A, 0x1F, 0x2A), Color32::from_rgb(0xF2, 0x9C, 0xB8)),
        (Color32::from_rgb(0xFA, 0xE1, 0xE9), Color32::from_rgb(0xA8, 0x36, 0x5C)),
    ],
];

/// The `(fill, text)` of a monogram seeded by `seed`, such as a project's
/// name: the same seed always takes the same hue.
pub fn monogram_colors(seed: &str, dark: bool) -> (Color32, Color32) {
    // FNV-1a: stable across runs and platforms, unlike the std hasher.
    let hash = seed.bytes().fold(0x811C_9DC5_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    let hue = MONOGRAM_HUES[hash as usize % MONOGRAM_HUES.len()];
    hue[usize::from(!dark)]
}
