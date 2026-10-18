//! The color tokens of both themes.
//!
//! Dark separates surfaces by layered fills and hairlines; light adds a
//! whisper of shadow under cards. The accent, Watermelon, marks the primary
//! action, selection and "the agent is working", and nothing else; mint,
//! the second color, means done. Amber means "needs you", red failed.
//! Watermelon and the danger red are close, so a failure always carries
//! its x icon and its words, never color alone.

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
    /// The playful second color, mint: done states, updated cues, a monogram
    /// hue.
    pub secondary: Color32,
    /// The tint behind the second color.
    pub secondary_subtle: Color32,
    /// Second-colored text on its tint.
    pub secondary_text: Color32,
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

/// The dark theme: Watermelon on deep green-tinted grays.
pub const DARK: Palette = Palette {
    canvas: Color32::from_rgb(0x0F, 0x11, 0x12),
    base: Color32::from_rgb(0x14, 0x17, 0x18),
    sidebar: Color32::from_rgb(0x18, 0x1C, 0x1D),
    toolbar: Color32::from_rgb(0x19, 0x1D, 0x1E),
    raised: Color32::from_rgb(0x1F, 0x24, 0x25),
    raised_hover: Color32::from_rgb(0x25, 0x2B, 0x2C),
    overlay: Color32::from_rgb(0x22, 0x28, 0x29),
    inset: Color32::from_rgb(0x0E, 0x10, 0x11),
    hairline: Color32::from_rgb(0x28, 0x30, 0x31),
    border: Color32::from_rgb(0x33, 0x3C, 0x3D),
    border_strong: Color32::from_rgb(0x41, 0x4B, 0x4C),
    text: Color32::from_rgb(0xEE, 0xF3, 0xF2),
    text_secondary: Color32::from_rgb(0xA6, 0xB2, 0xB0),
    text_tertiary: Color32::from_rgb(0x6F, 0x7B, 0x79),
    text_disabled: Color32::from_rgb(0x4C, 0x56, 0x55),
    on_accent: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    accent: Color32::from_rgb(0xFF, 0x5C, 0x6C),
    accent_hover: Color32::from_rgb(0xFF, 0x73, 0x81),
    accent_pressed: Color32::from_rgb(0xE8, 0x48, 0x58),
    accent_subtle: Color32::from_rgb(0x3A, 0x1A, 0x1E),
    accent_subtle_border: Color32::from_rgb(0x6A, 0x2A, 0x32),
    accent_text: Color32::from_rgb(0xFF, 0x96, 0xA0),
    secondary: Color32::from_rgb(0x3F, 0xE0, 0xA8),
    secondary_subtle: Color32::from_rgb(0x11, 0x30, 0x2A),
    secondary_text: Color32::from_rgb(0x6F, 0xEB, 0xC0),
    success: Color32::from_rgb(0x3F, 0xE0, 0xA8),
    success_subtle: Color32::from_rgb(0x11, 0x30, 0x2A),
    warning: Color32::from_rgb(0xFF, 0xCB, 0x57),
    warning_subtle: Color32::from_rgb(0x32, 0x2A, 0x12),
    danger: Color32::from_rgb(0xE8, 0x38, 0x3F),
    danger_subtle: Color32::from_rgb(0x3A, 0x12, 0x14),
    info: Color32::from_rgb(0x7F, 0xB6, 0xE8),
    info_subtle: Color32::from_rgb(0x16, 0x22, 0x2A),
    info_border: Color32::from_rgb(0x24, 0x39, 0x4A),
    shadow: Color32::from_black_alpha(140),
    card_shadow: Color32::TRANSPARENT,
    scrim: Color32::from_black_alpha(140),
    knob: Color32::WHITE,
    knob_shadow: Color32::from_black_alpha(60),
    logo: [
        Color32::from_rgb(0xFF, 0x5C, 0x6C),
        Color32::from_rgb(0xE8, 0x48, 0x58),
    ],
    logo_mark: Color32::WHITE,
};

/// The light theme: Watermelon on cool, airy surfaces.
pub const LIGHT: Palette = Palette {
    canvas: Color32::from_rgb(0xED, 0xF1, 0xF0),
    base: Color32::from_rgb(0xF9, 0xFB, 0xFA),
    sidebar: Color32::from_rgb(0xF1, 0xF5, 0xF4),
    toolbar: Color32::from_rgb(0xF9, 0xFB, 0xFA),
    raised: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    raised_hover: Color32::from_rgb(0xF4, 0xF7, 0xF6),
    overlay: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    inset: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    hairline: Color32::from_rgb(0xE1, 0xE8, 0xE6),
    border: Color32::from_rgb(0xD0, 0xDA, 0xD7),
    border_strong: Color32::from_rgb(0xBA, 0xC6, 0xC3),
    text: Color32::from_rgb(0x18, 0x20, 0x1F),
    text_secondary: Color32::from_rgb(0x56, 0x62, 0x5F),
    text_tertiary: Color32::from_rgb(0x87, 0x92, 0x8F),
    text_disabled: Color32::from_rgb(0xB3, 0xBC, 0xBA),
    on_accent: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    accent: Color32::from_rgb(0xF0, 0x41, 0x4F),
    accent_hover: Color32::from_rgb(0xF6, 0x56, 0x63),
    accent_pressed: Color32::from_rgb(0xD5, 0x2F, 0x3D),
    accent_subtle: Color32::from_rgb(0xFF, 0xE6, 0xE8),
    accent_subtle_border: Color32::from_rgb(0xF8, 0xC2, 0xC7),
    accent_text: Color32::from_rgb(0xC9, 0x20, 0x2F),
    secondary: Color32::from_rgb(0x0E, 0x9F, 0x72),
    secondary_subtle: Color32::from_rgb(0xDD, 0xF6, 0xEC),
    secondary_text: Color32::from_rgb(0x0B, 0x84, 0x5F),
    success: Color32::from_rgb(0x0E, 0x9F, 0x72),
    success_subtle: Color32::from_rgb(0xDD, 0xF6, 0xEC),
    warning: Color32::from_rgb(0x9A, 0x67, 0x00),
    warning_subtle: Color32::from_rgb(0xFC, 0xF0, 0xD6),
    danger: Color32::from_rgb(0xB4, 0x12, 0x1E),
    danger_subtle: Color32::from_rgb(0xFA, 0xDD, 0xDF),
    info: Color32::from_rgb(0x2C, 0x6F, 0xB5),
    info_subtle: Color32::from_rgb(0xEA, 0xF2, 0xF7),
    info_border: Color32::from_rgb(0xCF, 0xE0, 0xEC),
    shadow: Color32::from_black_alpha(36),
    card_shadow: Color32::from_black_alpha(15),
    scrim: Color32::from_black_alpha(64),
    knob: Color32::WHITE,
    knob_shadow: Color32::from_black_alpha(40),
    logo: [
        Color32::from_rgb(0xF0, 0x41, 0x4F),
        Color32::from_rgb(0xD5, 0x2F, 0x3D),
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
    /// The playful second color: a project's kind, something fresh.
    Secondary,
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
            Tone::Secondary => self.secondary_text,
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
            Tone::Secondary => self.secondary_subtle,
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

/// The hues a monogram tile can take: watermelon, mint, sunflower, sky,
/// grape and peach, each as `(fill, text)` for dark and for light.
pub const MONOGRAM_HUES: [[(Color32, Color32); 2]; 6] = [
    [
        (
            Color32::from_rgb(0x3A, 0x26, 0x18),
            Color32::from_rgb(0xF2, 0xA5, 0x6E),
        ),
        (
            Color32::from_rgb(0xFB, 0xE4, 0xD2),
            Color32::from_rgb(0xA8, 0x4C, 0x14),
        ),
    ],
    [
        (
            Color32::from_rgb(0x1B, 0x33, 0x26),
            Color32::from_rgb(0x7F, 0xD6, 0xA4),
        ),
        (
            Color32::from_rgb(0xDC, 0xF2, 0xE5),
            Color32::from_rgb(0x1A, 0x7A, 0x48),
        ),
    ],
    [
        (
            Color32::from_rgb(0x1A, 0x29, 0x3D),
            Color32::from_rgb(0x8F, 0xBC, 0xF5),
        ),
        (
            Color32::from_rgb(0xDF, 0xEA, 0xFA),
            Color32::from_rgb(0x2A, 0x5C, 0xA8),
        ),
    ],
    [
        (
            Color32::from_rgb(0x2B, 0x22, 0x3F),
            Color32::from_rgb(0xBC, 0xA4, 0xF5),
        ),
        (
            Color32::from_rgb(0xEA, 0xE3, 0xFA),
            Color32::from_rgb(0x5E, 0x42, 0xB0),
        ),
    ],
    [
        (
            Color32::from_rgb(0x16, 0x31, 0x33),
            Color32::from_rgb(0x74, 0xD3, 0xD0),
        ),
        (
            Color32::from_rgb(0xD9, 0xF1, 0xF0),
            Color32::from_rgb(0x16, 0x76, 0x74),
        ),
    ],
    [
        (
            Color32::from_rgb(0x3A, 0x1F, 0x2A),
            Color32::from_rgb(0xF2, 0x9C, 0xB8),
        ),
        (
            Color32::from_rgb(0xFA, 0xE1, 0xE9),
            Color32::from_rgb(0xA8, 0x36, 0x5C),
        ),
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
