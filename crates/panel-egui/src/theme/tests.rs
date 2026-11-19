use egui::Visuals;

use super::*;

#[test]
fn status_words_have_their_colors() {
    let theme = Theme::dark();
    for word in ["ready", "OK", "done", "passed", "succeeded", "made", "idle"] {
        assert_eq!(theme.status(word), theme.ok, "{word}");
    }
    for word in ["working", "running", "pending", "queued", "busy"] {
        assert_eq!(theme.status(word), theme.pending, "{word}");
    }
    for word in [
        "waiting",
        "waiting_on_you",
        "stale",
        "warn",
        "needs_review",
        "invalid",
        "breaks its contract",
    ] {
        assert_eq!(theme.status(word), theme.warn, "{word}");
    }
    for word in ["failed", "timed_out", "error", "broken", "blocked"] {
        assert_eq!(theme.status(word), theme.error, "{word}");
    }
    assert_eq!(theme.status("info"), theme.info);
    assert_eq!(theme.status("???"), theme.text_tertiary);
}

#[test]
fn series_hues_repeat_and_an_empty_palette_falls_back_to_the_accent() {
    let theme = Theme::dark();
    assert_eq!(theme.series(0), theme.series[0]);
    assert_eq!(theme.series(theme.series.len()), theme.series[0]);
    let bare = Theme {
        series: Vec::new(),
        ..Theme::dark()
    };
    assert_eq!(bare.series(3), bare.accent);
}

#[test]
fn the_theme_follows_egui_s_appearance() {
    assert_eq!(Theme::for_visuals(&Visuals::dark()), Theme::dark());
    assert_eq!(Theme::for_visuals(&Visuals::light()), Theme::light());
    assert_eq!(Theme::default(), Theme::dark());
    assert_ne!(Theme::light().text, Theme::dark().text);
}

#[test]
fn type_is_proportional_and_code_is_mono() {
    let theme = Theme::dark();
    assert_eq!(theme.font(14.0).size, 14.0);
    assert_eq!(theme.font(14.0).family, egui::FontFamily::Proportional);
    assert_eq!(theme.mono().size, theme.mono_size);
    assert_eq!(theme.mono().family, egui::FontFamily::Monospace);
}

#[test]
fn bold_has_a_face_only_where_the_host_names_one() {
    let ctx = egui::Context::default();
    assert_eq!(Theme::dark().strong, None);
    assert_eq!(Theme::dark().strong_font(&ctx, 13.0), None);
}
