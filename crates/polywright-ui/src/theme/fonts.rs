//! The bundled fonts: Inter for text and JetBrains Mono for tags, metadata,
//! code and diffs, both under the SIL Open Font License (their `OFL.txt`
//! files sit beside them in `assets/fonts/`).
//!
//! JetBrains Mono is its "NL" cut (v2.304), the one without ligatures:
//! egui shapes text with the font's default features and has no way to
//! turn one off, so the ligature cut drew `!=` as `≠` and `->` as an
//! arrow in code. Code shows the characters it holds.
//!
//! Each weight is its own named family, and egui's default fonts follow each
//! one as fallbacks, so any glyph Inter lacks still renders. Code asks for a
//! weight through [`family`] or [`font`], never by family name.

use std::sync::Arc;

use eframe::egui::{self, FontData, FontDefinitions, FontFamily, FontId};

/// Inter's weights, and JetBrains Mono's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Weight {
    /// Inter 400: body text.
    Regular,
    /// Inter 500: emphasis and button labels.
    Medium,
    /// Inter 600: titles, headlines, labels and primary buttons.
    SemiBold,
    /// Inter 700: the display style.
    Bold,
    /// JetBrains Mono 400: tags, metadata and code.
    Mono,
    /// JetBrains Mono 500.
    MonoMedium,
}

/// The fonts, by the name each is installed under, with their bytes.
const FONTS: [(&str, &[u8]); 6] = [
    (
        "inter-regular",
        include_bytes!("../../assets/fonts/Inter/Inter-Regular.ttf"),
    ),
    (
        "inter-medium",
        include_bytes!("../../assets/fonts/Inter/Inter-Medium.ttf"),
    ),
    (
        "inter-semibold",
        include_bytes!("../../assets/fonts/Inter/Inter-SemiBold.ttf"),
    ),
    (
        "inter-bold",
        include_bytes!("../../assets/fonts/Inter/Inter-Bold.ttf"),
    ),
    (
        "jetbrains-mono",
        include_bytes!("../../assets/fonts/JetBrainsMono/JetBrainsMonoNL-Regular.ttf"),
    ),
    (
        "jetbrains-mono-medium",
        include_bytes!("../../assets/fonts/JetBrainsMono/JetBrainsMonoNL-Medium.ttf"),
    ),
];

impl Weight {
    /// Every weight.
    pub const ALL: [Self; 6] = [
        Self::Regular,
        Self::Medium,
        Self::SemiBold,
        Self::Bold,
        Self::Mono,
        Self::MonoMedium,
    ];

    /// The name the weight's font and family are installed under.
    pub fn name(self) -> &'static str {
        match self {
            Self::Regular => "inter-regular",
            Self::Medium => "inter-medium",
            Self::SemiBold => "inter-semibold",
            Self::Bold => "inter-bold",
            Self::Mono => "jetbrains-mono",
            Self::MonoMedium => "jetbrains-mono-medium",
        }
    }

    /// Whether the weight is JetBrains Mono's.
    pub fn is_mono(self) -> bool {
        matches!(self, Self::Mono | Self::MonoMedium)
    }
}

/// The family that draws in `weight`.
///
/// Regular Inter and regular JetBrains Mono are also egui's proportional and
/// monospace families, so text styled without a weight uses them.
pub fn family(weight: Weight) -> FontFamily {
    match weight {
        Weight::Regular => FontFamily::Proportional,
        Weight::Mono => FontFamily::Monospace,
        other => FontFamily::Name(Arc::from(other.name())),
    }
}

/// `size` points in `weight`.
pub fn font(size: f32, weight: Weight) -> FontId {
    FontId::new(size, family(weight))
}

/// egui's default fonts with ours in front: each weight is a family of its
/// own, followed by egui's fonts for the glyphs it lacks.
pub fn definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let fallback_text = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let fallback_mono = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();
    for (name, bytes) in FONTS {
        fonts
            .font_data
            .insert(name.to_string(), Arc::new(FontData::from_static(bytes)));
    }
    for weight in Weight::ALL {
        let fallbacks = if weight.is_mono() {
            &fallback_mono
        } else {
            &fallback_text
        };
        let mut chain = vec![weight.name().to_string()];
        chain.extend(fallbacks.iter().cloned());
        fonts.families.insert(family(weight), chain);
    }
    fonts
}

/// Install the fonts on `ctx`.
pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(definitions());
}
