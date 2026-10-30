use eframe::egui::{Color32, FontDefinitions, FontFamily, FontId, TextStyle};

use super::palette::{MONOGRAM_HUES, monogram_colors};
use super::*;

/// The WCAG relative luminance of an sRGB color.
fn luminance(color: Color32) -> f64 {
    let channel = |c: u8| {
        let c = f64::from(c) / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
}

/// The WCAG contrast ratio between two colors, from 1 to 21.
fn contrast(a: Color32, b: Color32) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

#[test]
fn the_palettes_start_from_the_spec() {
    assert_eq!(DARK.canvas, Color32::from_rgb(0x0F, 0x11, 0x12));
    assert_eq!(DARK.accent, Color32::from_rgb(0xFF, 0x5C, 0x6C));
    assert_eq!(DARK.secondary, Color32::from_rgb(0x3F, 0xE0, 0xA8));
    assert_eq!(DARK.success, DARK.secondary, "mint doubles as success");
    assert_eq!(LIGHT.canvas, Color32::from_rgb(0xED, 0xF1, 0xF0));
    assert_eq!(LIGHT.accent, Color32::from_rgb(0xF0, 0x41, 0x4F));
    assert_eq!(LIGHT.raised, Color32::WHITE);
    assert_eq!(
        DARK.card_shadow,
        Color32::TRANSPARENT,
        "dark has no card shadow"
    );
    assert_ne!(LIGHT.card_shadow, Color32::TRANSPARENT);
}

#[test]
fn text_is_readable_in_both_themes() {
    for p in [&DARK, &LIGHT] {
        for surface in [p.base, p.raised, p.sidebar, p.inset] {
            assert!(contrast(p.text, surface) >= 7.0, "body text");
            assert!(contrast(p.text_secondary, surface) >= 4.5, "secondary text");
        }
        assert!(contrast(p.text_tertiary, p.base) >= 3.0, "hints");
        assert!(contrast(p.on_accent, p.accent) >= 2.5, "primary buttons");
        assert!(
            contrast(p.accent_text, p.accent_subtle) >= 4.5,
            "accent tags"
        );
        assert!(contrast(p.danger, p.base) >= 3.0, "errors");
        assert!(contrast(p.success, p.base) >= 3.0, "done");
        assert!(contrast(p.warning, p.warning_subtle) >= 3.0, "warnings");
    }
}

#[test]
fn surfaces_step_up_in_layers() {
    assert!(luminance(DARK.canvas) < luminance(DARK.base));
    assert!(luminance(DARK.base) < luminance(DARK.sidebar));
    assert!(luminance(DARK.sidebar) < luminance(DARK.raised));
    assert!(luminance(DARK.raised) < luminance(DARK.raised_hover));
    assert!(luminance(LIGHT.canvas) < luminance(LIGHT.base));
    assert!(luminance(LIGHT.base) < luminance(LIGHT.raised));
}

#[test]
fn tones_map_to_their_colors() {
    for p in [&DARK, &LIGHT] {
        assert_eq!(p.tone(Tone::Neutral), p.text_secondary);
        assert_eq!(p.tone(Tone::Accent), p.accent_text);
        assert_eq!(p.tone(Tone::Success), p.success);
        assert_eq!(p.tone(Tone::Warning), p.warning);
        assert_eq!(p.tone(Tone::Danger), p.danger);
        assert_eq!(p.tone(Tone::Info), p.info);
        assert_eq!(p.tone_subtle(Tone::Neutral), p.raised_hover);
        assert_eq!(p.tone_subtle(Tone::Accent), p.accent_subtle);
        assert_eq!(p.tone_subtle(Tone::Success), p.success_subtle);
        assert_eq!(p.tone_subtle(Tone::Warning), p.warning_subtle);
        assert_eq!(p.tone_subtle(Tone::Danger), p.danger_subtle);
        assert_eq!(p.tone_subtle(Tone::Info), p.info_subtle);
        assert_eq!(p.tone_dot(Tone::Accent), p.accent);
        assert_eq!(p.tone_dot(Tone::Neutral), p.text_tertiary);
        assert_eq!(p.tone_dot(Tone::Success), p.success);
    }
}

#[test]
fn a_monogram_keeps_its_hue_per_seed() {
    let (fill, text) = monogram_colors("Northstar", true);
    assert_eq!(monogram_colors("Northstar", true), (fill, text));
    assert_ne!(
        monogram_colors("Northstar", false),
        (fill, text),
        "light differs"
    );
    let hues: std::collections::BTreeSet<[u8; 4]> = ["a", "b", "c", "d", "e", "f", "g", "h"]
        .iter()
        .map(|seed| monogram_colors(seed, true).0.to_array())
        .collect();
    assert!(hues.len() > 2, "seeds spread over the hues");
    assert_eq!(MONOGRAM_HUES.len(), 6);
}

#[test]
fn the_palette_follows_the_visuals() {
    assert_eq!(palette(&style(Theme::Dark).visuals), &DARK);
    assert_eq!(palette(&style(Theme::Light).visuals), &LIGHT);
    assert!(style(Theme::Dark).visuals.dark_mode);
    assert!(!style(Theme::Light).visuals.dark_mode);
}

#[test]
fn both_themes_share_one_shape_language() {
    for theme in [Theme::Dark, Theme::Light] {
        let p = palette_of(theme);
        let style = style(theme);
        assert_eq!(style.animation_time, motion::HOVER);
        assert!(!style.interaction.selectable_labels);
        let v = &style.visuals;
        assert_eq!(v.panel_fill, p.base);
        assert_eq!(v.window_fill, p.overlay);
        assert_eq!(v.extreme_bg_color, p.inset);
        assert_eq!(v.window_corner_radius, CornerRadius::same(radius::DIALOG));
        assert_eq!(v.selection.stroke.color, p.accent);
        assert_eq!(v.widgets.active.bg_stroke.color, p.accent);
        assert_ne!(v.widgets.inactive.bg_fill, v.widgets.hovered.bg_fill);
        assert_eq!(
            style.text_styles.get(&TextStyle::Body),
            Some(&Text::Body.font())
        );
        assert_eq!(
            style.text_styles.get(&TextStyle::Monospace),
            Some(&Text::Mono.font())
        );
    }
    assert_eq!(style(Theme::Dark).visuals.window_shadow.blur, 28);
    assert_eq!(style(Theme::Light).visuals.window_shadow.blur, 24);
}

#[test]
fn appearances_have_labels_and_preferences() {
    assert_eq!(Appearance::default(), Appearance::System);
    let labels = Appearance::ALL.map(Appearance::label);
    assert_eq!(labels, ["System", "Light", "Dark"]);
    let preferences = Appearance::ALL.map(Appearance::preference);
    assert_eq!(
        preferences,
        [
            ThemePreference::System,
            ThemePreference::Light,
            ThemePreference::Dark
        ]
    );
}

#[test]
fn installing_sets_both_styles_the_fonts_and_the_appearance() {
    let ctx = egui::Context::default();
    install(&ctx, Appearance::Light);
    assert_eq!(ctx.options(|o| o.theme_preference), ThemePreference::Light);
    for theme in [Theme::Dark, Theme::Light] {
        let installed = ctx.style_of(theme);
        let expected = style(theme);
        assert_eq!(installed.visuals, expected.visuals);
        assert_eq!(installed.spacing, expected.spacing);
        assert_eq!(installed.text_styles, expected.text_styles);
    }
}

#[test]
fn every_weight_is_a_family_with_egui_fallbacks() {
    let fonts = fonts::definitions();
    let fallback = FontDefinitions::default();
    let egui_text = &fallback.families[&FontFamily::Proportional];
    let egui_mono = &fallback.families[&FontFamily::Monospace];
    for weight in Weight::ALL {
        let chain = &fonts.families[&family(weight)];
        assert_eq!(chain[0], weight.name());
        assert!(fonts.font_data.contains_key(weight.name()));
        let rest = &chain[1..];
        let expected = if weight.is_mono() {
            egui_mono
        } else {
            egui_text
        };
        assert_eq!(rest, &expected[..], "{weight:?} falls back to egui's fonts");
    }
    assert_eq!(family(Weight::Regular), FontFamily::Proportional);
    assert_eq!(family(Weight::Mono), FontFamily::Monospace);
    assert_eq!(
        family(Weight::SemiBold),
        FontFamily::Name("inter-semibold".into())
    );
    assert_eq!(
        font(14.0, Weight::Medium),
        FontId::new(14.0, family(Weight::Medium))
    );
    assert!(!Weight::Bold.is_mono() && Weight::MonoMedium.is_mono());
}

#[test]
fn every_style_lays_out_with_the_bundled_fonts() {
    let ctx = egui::Context::default();
    install(&ctx, Appearance::Dark);
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        for style in Text::ALL {
            ui.label(style.rich("Typographic ’ “ ” – — · → ✓ …"));
        }
    });
    output.textures_delta.clear();
}

#[test]
fn the_type_scale_matches_the_spec() {
    let scale: Vec<(f32, Weight, f32)> = Text::ALL
        .iter()
        .map(|t| (t.size(), t.weight(), t.letter_spacing()))
        .collect();
    assert_eq!(
        scale,
        [
            (30.0, Weight::Bold, -0.4),
            (22.0, Weight::SemiBold, -0.2),
            (16.0, Weight::SemiBold, 0.0),
            (14.0, Weight::Regular, 0.0),
            (14.0, Weight::Medium, 0.0),
            (13.0, Weight::Regular, 0.0),
            (12.0, Weight::Regular, 0.0),
            (11.0, Weight::SemiBold, 0.7),
            (12.0, Weight::Mono, 0.0),
            (11.0, Weight::Mono, 0.0),
        ]
    );
    for style in Text::ALL {
        assert!(style.line_height() > style.size(), "{style:?}");
        assert_eq!(style.font(), font(style.size(), style.weight()));
    }
    assert_eq!(
        Text::Label.rich("Northstar panels").text(),
        "NORTHSTAR PANELS"
    );
    assert_eq!(Text::Body.rich("As is").text(), "As is");
    assert_eq!(
        Text::Caption.color("x", DARK.accent).color_override(),
        Some(DARK.accent)
    );
}

#[test]
fn the_metrics_sit_on_the_grid() {
    for gap in [
        space::S2,
        space::S4,
        space::S8,
        space::S12,
        space::S16,
        space::S20,
        space::S24,
        space::S32,
        space::S40,
        space::S48,
    ] {
        assert_eq!(gap % 2.0, 0.0);
    }
    assert_eq!(
        [control::SMALL, control::REGULAR, control::LARGE],
        [28.0, 34.0, 40.0]
    );
    let nav = [shell::NAV_MIN, shell::NAV_WIDTH, shell::NAV_MAX];
    assert!(nav.is_sorted());
    let drawer = [shell::DRAWER_MIN, shell::DRAWER_WIDTH, shell::DRAWER_MAX];
    assert!(drawer.is_sorted());
    assert_eq!(radius::PILL, u8::MAX);
    assert_eq!([motion::HOVER, motion::DRAWER], [0.12, 0.18]);
}

#[test]
fn code_shows_the_characters_it_holds_not_ligatures() {
    // The mono cut has no ligatures: each character of `!=`, `->` and `<=`
    // draws as it does alone, not as part of an arrow or a sign.
    let ctx = egui::Context::default();
    fonts::install(&ctx);
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        let font = fonts::font(14.0, fonts::Weight::Mono);
        let drawn = |text: &str| {
            let galley = ui
                .painter()
                .layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE);
            let glyphs = &galley.rows[0].glyphs;
            let shape =
                |glyph: &egui::epaint::text::Glyph| (glyph.uv_rect.offset, glyph.uv_rect.size);
            glyphs.iter().map(shape).collect::<Vec<_>>()
        };
        for pair in ["!=", "->", "<=", "=="] {
            let alone: Vec<_> = pair.chars().flat_map(|c| drawn(&c.to_string())).collect();
            assert_eq!(drawn(pair), alone, "{pair}");
        }
    });
    out.textures_delta.clear();
}
