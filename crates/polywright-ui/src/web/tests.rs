use eframe::egui::{Color32, Rect, pos2};

use super::*;

#[test]
fn colors_become_css() {
    assert_eq!(css(Color32::from_rgb(0xe8, 0x50, 0x5b)), "#e8505b");
    assert_eq!(
        css(Color32::from_rgba_unmultiplied(0, 0, 0, 51)),
        "rgba(0, 0, 0, 0.200)"
    );
}

#[test]
fn points_become_physical_pixels() {
    let rect = Rect::from_min_max(pos2(10.25, 20.0), pos2(110.25, 70.5));
    assert_eq!(
        pixels(rect, 2.0),
        PixelRect {
            x: 21,
            y: 40,
            width: 200,
            height: 101,
        }
    );
    let inverted = Rect::from_min_max(pos2(10.0, 10.0), pos2(5.0, 5.0));
    assert_eq!(pixels(inverted, 1.0).width, 0);
}

#[test]
fn the_theme_names_every_token_light_and_dark() {
    let ctx = Context::default();
    crate::theme::install(&ctx, crate::theme::Appearance::Light);
    ctx.set_theme(egui::Theme::Light);
    let light = theme(&ctx);
    assert!(!light.dark);
    let base = light.vars.iter().find(|(name, _)| name == "--pw-base");
    assert_eq!(
        base.map(|(_, value)| value.as_str()),
        Some(css(crate::theme::palette_of(egui::Theme::Light).base).as_str())
    );
    assert!(
        light
            .vars
            .iter()
            .any(|(name, value)| name == "--pw-radius" && value == "12px")
    );
    ctx.set_theme(egui::Theme::Dark);
    assert!(theme(&ctx).dark);
}

#[test]
fn a_new_project_forgets_the_last_ones_views() {
    let ctx = Context::default();
    let page = polywright_webview::WebPage::model_3d("p", "m", PathBuf::from("/a"), "m.glb", true);
    project(&ctx, Path::new("/a"), BTreeMap::new());
    state(&ctx, |web| {
        web.known.push(page.clone());
        web.selected.insert(page.key.clone(), "arm".to_owned());
        web.failed.insert(page.key.clone(), "no".to_owned());
    });
    project(&ctx, Path::new("/a"), BTreeMap::new());
    assert_eq!(
        state(&ctx, |web| web.known.len()),
        1,
        "the same project keeps them"
    );
    project(&ctx, Path::new("/b"), BTreeMap::new());
    assert!(state(&ctx, |web| web.known.is_empty() && web.selected.is_empty()));
    state(&ctx, |web| web.known.push(page.clone()));
    no_project(&ctx);
    assert!(state(&ctx, |web| web.known.is_empty() && web.root.is_none()));
}
