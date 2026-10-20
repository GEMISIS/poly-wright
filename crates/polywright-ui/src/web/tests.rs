use eframe::egui::{Color32, LayerId, Rect, pos2};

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
        web.known.push(Page::A2ui(page.clone()));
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
    state(&ctx, |web| web.known.push(Page::A2ui(page.clone())));
    no_project(&ctx);
    assert!(state(&ctx, |web| web.known.is_empty() && web.root.is_none()));
}

/// A pipeui page keyed `key`.
fn pipe_page(key: &str) -> pipeui_web::WebPage {
    pipeui_web::WebPage {
        key: key.to_owned(),
        root: PathBuf::from("/a"),
        source: pipeui_web::Source::Builtin {
            name: "video".to_owned(),
            query: String::new(),
        },
        files: Vec::new(),
        network: Vec::new(),
        ports: pipeui_web::Ports::default(),
        seeds: Vec::new(),
    }
}

#[test]
fn layers_are_told_apart_by_order() {
    let layer = |order, id| LayerId::new(order, id);
    let other = Id::unique("other");
    assert_eq!(
        kind(layer(Order::Tooltip, crate::widgets::toast::id())),
        LayerKind::Toast
    );
    assert_eq!(kind(layer(Order::Tooltip, other)), LayerKind::Tooltip);
    assert_eq!(kind(layer(Order::Foreground, other)), LayerKind::Popup);
    assert_eq!(kind(layer(Order::Middle, other)), LayerKind::Window);
    assert_eq!(kind(layer(Order::Background, other)), LayerKind::Other);
    assert_eq!(kind(layer(Order::Debug, other)), LayerKind::Other);
}

#[test]
fn a_tooltip_or_toast_moves_to_the_nearest_clear_place() {
    let bounds = Rect::from_min_max(pos2(0.0, 0.0), pos2(1000.0, 800.0));
    let view = Rect::from_min_max(pos2(100.0, 300.0), pos2(900.0, 600.0));
    let clear = Rect::from_min_size(pos2(10.0, 10.0), egui::vec2(100.0, 20.0));
    assert_eq!(
        clear_of(clear, &[view], bounds),
        clear,
        "nothing in the way"
    );
    let near_top = Rect::from_min_size(pos2(400.0, 310.0), egui::vec2(100.0, 20.0));
    assert_eq!(
        clear_of(near_top, &[view], bounds).bottom(),
        300.0 - CLEARANCE,
        "just above it"
    );
    let near_bottom = Rect::from_min_size(pos2(400.0, 570.0), egui::vec2(100.0, 20.0));
    assert_eq!(
        clear_of(near_bottom, &[view], bounds).top(),
        600.0 + CLEARANCE,
        "just below it"
    );
    let everywhere = Rect::from_min_max(pos2(-10.0, -10.0), pos2(1010.0, 810.0));
    assert_eq!(
        clear_of(near_top, &[everywhere], bounds),
        near_top,
        "nowhere clear: it stays"
    );
}

#[test]
fn several_hosts_counts_add_up() {
    let one = WebStats {
        hides_per_s: 1.0,
        parks_per_s: 2.0,
        resizes_per_s: 3.0,
        moves_per_s: 4.0,
        totals: [1, 2, 3, 4, 5, 6],
        views: 2,
        showing: 1,
    };
    let total = total_stats(&[one, one]);
    assert_eq!(total.hides_per_s, 2.0);
    assert_eq!(total.parks_per_s, 4.0);
    assert_eq!(total.resizes_per_s, 6.0);
    assert_eq!(total.moves_per_s, 8.0);
    assert_eq!(total.totals, [2, 4, 6, 8, 10, 12]);
    assert_eq!((total.views, total.showing), (4, 2));
}

#[test]
fn values_go_to_the_host_once_and_emits_come_back() {
    let ctx = Context::default();
    let mut values = BTreeMap::new();
    values.insert("src".to_owned(), Signal::Value(Payload::text("a.mp4")));
    let inbox = vec![("play".to_owned(), Signal::Event(Payload::text("go")))];
    assert!(offer(&ctx, "p:v", &values, inbox).is_empty());
    assert_eq!(state(&ctx, |web| web.deliveries.len()), 2);
    assert!(offer(&ctx, "p:v", &values, Vec::new()).is_empty());
    assert_eq!(
        state(&ctx, |web| web.deliveries.len()),
        2,
        "the same value is not sent again"
    );
    emitted(
        &ctx,
        vec![
            Emitted {
                key: "p:v".to_owned(),
                port: "time".to_owned(),
                signal: Signal::Value(Payload::json(&serde_json::json!(4))),
            },
            Emitted {
                key: "p:v".to_owned(),
                port: "done".to_owned(),
                signal: Signal::End(pipeui_core::payload::StreamEnd::default()),
            },
        ],
    );
    let back = offer(&ctx, "p:v", &values, Vec::new());
    assert_eq!(back.len(), 1, "an end carries nothing");
    assert_eq!(back[0].0, "time");
    begin(&ctx, true);
    assert!(state(&ctx, |web| web.deliveries.is_empty()));
}

/// Draw a frame of `ctx` with the A2UI view `a2ui`, the pipeui view
/// `q:v` when `with_pipe`, a menu over the A2UI view when `covered`, and
/// a tooltip over the pipeui view; what the hosts are told.
fn draw(
    ctx: &Context,
    a2ui: &polywright_webview::WebPage,
    covered: bool,
    with_pipe: bool,
) -> Frames {
    let mut out = Frames::default();
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        begin(ui.ctx(), true);
        let a = Rect::from_min_size(pos2(10.0, 10.0), egui::vec2(200.0, 100.0));
        let b = Rect::from_min_size(pos2(300.0, 10.0), egui::vec2(200.0, 100.0));
        show(ui, a2ui.clone(), a);
        if with_pipe {
            show_pipe(ui, "q", pipe_page("q:v"), b);
        }
        if covered {
            egui::Area::new(Id::unique("menu"))
                .order(Order::Foreground)
                .fixed_pos(pos2(20.0, 20.0))
                .show(ui.ctx(), |ui| ui.label("menu"));
        }
        egui::Area::new(Id::unique("tip"))
            .order(Order::Tooltip)
            .fixed_pos(pos2(320.0, 20.0))
            .show(ui.ctx(), |ui| ui.label("tip"));
        out = frame(ui.ctx(), 1.0);
    });
    output.textures_delta.clear();
    out
}

#[test]
fn the_frame_shows_parks_and_hides_each_view_and_splits_them_by_host() {
    let ctx = Context::default();
    let a2ui = polywright_webview::WebPage::model_3d("p", "m", PathBuf::from("/a"), "m.glb", true);
    // Twice, so the areas know their sizes.
    draw(&ctx, &a2ui, true, true);
    let frames = draw(&ctx, &a2ui, true, true);
    assert_eq!(
        frames.a2ui.surfaces[0].placement,
        Placement::Park,
        "under a menu"
    );
    let shown = |placement: Placement| matches!(placement, Placement::Show(_));
    assert!(
        shown(frames.pipe.surfaces[0].placement),
        "a tooltip moves off it"
    );
    assert_eq!(state(&ctx, |web| web.placed.len()), 1);
    let frames = draw(&ctx, &a2ui, false, false);
    assert_eq!(
        frames.a2ui.surfaces[0].placement,
        Placement::Park,
        "egui counts the menu for one more frame"
    );
    let frames = draw(&ctx, &a2ui, false, false);
    assert!(shown(frames.a2ui.surfaces[0].placement));
    assert_eq!(
        frames.pipe.surfaces[0].placement,
        Placement::Hide,
        "kept alive, hidden"
    );
    retain_panels(&ctx, &|panel| panel == "p");
    assert_eq!(state(&ctx, |web| web.known.len()), 1);
    let pipe = Page::Pipe {
        panel: "q".to_owned(),
        page: pipe_page("q:v"),
    };
    assert_eq!((pipe.panel(), pipe.key()), ("q", "q:v"));
}

#[test]
fn a_view_evicted_from_keep_alive_is_forgotten_by_the_mailbox() {
    let ctx = Context::default();
    state(&ctx, |web| {
        web.delivered.insert("gone".to_owned(), BTreeMap::new());
        web.emitted.insert("gone".to_owned(), Vec::new());
    });
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        begin(ui.ctx(), true);
        let rect = Rect::from_min_size(pos2(10.0, 10.0), egui::vec2(20.0, 20.0));
        show_pipe(ui, "q", pipe_page("q:kept"), rect);
        offer(ui.ctx(), "q:kept", &BTreeMap::new(), Vec::new());
        frame(ui.ctx(), 1.0);
    });
    output.textures_delta.clear();
    state(&ctx, |web| {
        assert_eq!(web.delivered.keys().collect::<Vec<_>>(), ["q:kept"]);
        assert!(web.emitted.is_empty());
    });
}
