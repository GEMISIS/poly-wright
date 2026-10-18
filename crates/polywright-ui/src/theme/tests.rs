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
fn both_themes_share_one_shape_language() {
    for theme in [Theme::Dark, Theme::Light] {
        let style = style(theme);
        assert_eq!(style.spacing.item_spacing, egui::vec2(8.0, 6.0));
        assert_eq!(style.spacing.button_padding, egui::vec2(10.0, 6.0));
        assert_eq!(style.animation_time, ANIMATION_SECS);
        assert!(!style.interaction.selectable_labels);
        let widgets = &style.visuals.widgets;
        for visuals in [
            &widgets.noninteractive,
            &widgets.inactive,
            &widgets.hovered,
            &widgets.active,
            &widgets.open,
        ] {
            assert_eq!(visuals.corner_radius, CornerRadius::same(CORNER_RADIUS));
        }
        assert_eq!(
            style.visuals.window_corner_radius,
            CornerRadius::same(WINDOW_RADIUS)
        );
        assert_eq!(
            style.text_styles.get(&TextStyle::Body),
            Some(&FontId::proportional(14.0))
        );
    }
}

#[test]
fn each_theme_knows_whether_it_is_dark() {
    assert!(style(Theme::Dark).visuals.dark_mode);
    assert!(!style(Theme::Light).visuals.dark_mode);
    assert_eq!(palette(&style(Theme::Dark).visuals), &DARK);
    assert_eq!(palette(&style(Theme::Light).visuals), &LIGHT);
}

#[test]
fn the_accent_marks_selection_links_and_presses() {
    for theme in [Theme::Dark, Theme::Light] {
        let p = palette_of(theme);
        let visuals = style(theme).visuals;
        assert_eq!(visuals.hyperlink_color, p.accent);
        assert_eq!(visuals.selection.bg_fill, p.accent_muted);
        assert_eq!(visuals.widgets.active.bg_stroke.color, p.accent);
    }
}

#[test]
fn hover_and_press_are_visibly_different_from_rest() {
    for theme in [Theme::Dark, Theme::Light] {
        let widgets = style(theme).visuals.widgets;
        assert_ne!(widgets.inactive.bg_fill, widgets.hovered.bg_fill);
        assert_ne!(widgets.hovered.bg_fill, widgets.active.bg_fill);
    }
}

#[test]
fn text_is_readable_in_both_themes() {
    for p in [&DARK, &LIGHT] {
        assert!(contrast(p.text, p.panel) >= 7.0, "body text on panels");
        assert!(contrast(p.text, p.widget) >= 7.0, "button text");
        assert!(contrast(p.text_weak, p.panel) >= 4.5, "secondary text");
        assert!(
            contrast(p.on_accent, p.accent_muted) >= 4.5,
            "selected text"
        );
        assert!(contrast(p.bad, p.panel) >= 4.5, "error text");
        assert!(contrast(p.good, p.panel) >= 3.0, "success text");
    }
}

#[test]
fn installing_follows_the_system_theme_with_both_styles() {
    let ctx = egui::Context::default();
    install(&ctx);
    assert_eq!(ctx.options(|o| o.theme_preference), ThemePreference::System);
    for theme in [Theme::Dark, Theme::Light] {
        // `Style` compares its number formatter by identity, so compare the
        // parts the theme sets.
        let installed = ctx.style_of(theme);
        let expected = style(theme);
        assert_eq!(installed.visuals, expected.visuals);
        assert_eq!(installed.spacing, expected.spacing);
        assert_eq!(installed.text_styles, expected.text_styles);
        assert_eq!(installed.animation_time, ANIMATION_SECS);
    }
}
