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
    let page = Page {
        panel: "p".to_owned(),
        page: pipe_page("p:m"),
    };
    project(&ctx, Path::new("/a"), BTreeMap::new());
    state(&ctx, |web| {
        web.known.push(page.clone());
        web.failed.insert(page.key().to_owned(), "no".to_owned());
    });
    project(&ctx, Path::new("/a"), BTreeMap::new());
    assert_eq!(
        state(&ctx, |web| web.known.len()),
        1,
        "the same project keeps them"
    );
    project(&ctx, Path::new("/b"), BTreeMap::new());
    assert!(state(&ctx, |web| web.known.is_empty() && web.failed.is_empty()));
    state(&ctx, |web| web.known.push(page.clone()));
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

/// Draw a frame of `ctx` with the view `p:m`, the view `q:v` when
/// `with_q`, a menu over `p:m` when `covered`, and a tooltip over `q:v`;
/// what the host is told.
fn draw(ctx: &Context, covered: bool, with_q: bool) -> Frame {
    let mut out = Frame::default();
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        begin(ui.ctx(), true);
        let a = Rect::from_min_size(pos2(10.0, 10.0), egui::vec2(200.0, 100.0));
        let b = Rect::from_min_size(pos2(300.0, 10.0), egui::vec2(200.0, 100.0));
        show_pipe(ui, "p", pipe_page("p:m"), a);
        if with_q {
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

/// Where the view `key` goes in `frame`.
fn placement(frame: &Frame, key: &str) -> Placement {
    let surface = frame
        .surfaces
        .iter()
        .find(|surface| surface.page.key == key);
    surface.expect("the view").placement
}

#[test]
fn the_frame_shows_parks_and_hides_each_view() {
    let ctx = Context::default();
    // Twice, so the areas know their sizes.
    draw(&ctx, true, true);
    let frame = draw(&ctx, true, true);
    assert_eq!(placement(&frame, "p:m"), Placement::Park, "under a menu");
    let shown = |placement: Placement| matches!(placement, Placement::Show(_));
    assert!(shown(placement(&frame, "q:v")), "a tooltip moves off it");
    assert_eq!(state(&ctx, |web| web.placed.len()), 1);
    let frame = draw(&ctx, false, false);
    assert_eq!(
        placement(&frame, "p:m"),
        Placement::Park,
        "egui counts the menu for one more frame"
    );
    let frame = draw(&ctx, false, false);
    assert!(shown(placement(&frame, "p:m")));
    assert_eq!(
        placement(&frame, "q:v"),
        Placement::Hide,
        "kept alive, hidden"
    );
    retain_panels(&ctx, &|panel| panel == "p");
    assert_eq!(state(&ctx, |web| web.known.len()), 1);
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

#[test]
fn a_press_on_a_view_is_not_a_press_outside_it() {
    let ctx = Context::default();
    let press = |at: egui::Pos2| egui::RawInput {
        events: vec![
            egui::Event::PointerMoved(at),
            egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::default(),
            },
        ],
        ..egui::RawInput::default()
    };
    let frame_at = |at: egui::Pos2| {
        let mut out = Frame::default();
        let mut output = ctx.run_ui(press(at), |ui| {
            begin(ui.ctx(), true);
            let rect = Rect::from_min_size(pos2(10.0, 10.0), egui::vec2(100.0, 100.0));
            show_pipe(ui, "p", pipe_page("p:v"), rect);
            out = frame(ui.ctx(), 1.0);
        });
        output.textures_delta.clear();
        out
    };
    assert!(!frame_at(pos2(50.0, 50.0)).pressed_outside);
    assert!(frame_at(pos2(300.0, 300.0)).pressed_outside);
}
