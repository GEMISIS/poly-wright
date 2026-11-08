//! Live run 13's starved views at 1200 x 800: Godot Build & Code's code
//! editor showed four lines (its strip of command cards claimed a
//! canvas's height, and the editor only an equal share of what was
//! left), and Playtest & Tuning's animation under its sheet was cropped,
//! its transport out of its pane.

use egui_kittest::kittest::{NodeT, Queryable};

use super::*;

/// The sizes the owner looks at.
const SIZES: [egui::Vec2; 2] = [egui::vec2(1200.0, 800.0), egui::vec2(1400.0, 900.0)];

/// Live run 13's Godot Build & Code: a code editor over a list of tasks
/// and a task's card, with two commands and their logs under them and a
/// status at the side.
const BUILD: &str = r#"
panel_id: build
title: "Build"
layout:
  template: editor
  main: [code, tasks, taskcard]
  side: [status]
  bottom: [check, checklog, check2, check2log]
header:
  - controllers: [{ pack: ctl.invoke, agent: brand-asset-maker, item: $asset, label: Ask developer, prompt: Go }]
selections:
  asset: { kind: brand_asset, cardinality: one, default: first }
components:
  - slot: code
    component: view.text_doc
    bind: { item: note/code }
    props: { field: text }
    controllers: [ctl.text_edit]
  - slot: tasks
    component: view.table
    bind: { items: [brand_asset] }
    controllers: [{ pack: ctl.select, into: asset }]
  - slot: taskcard
    component: view.field_grid
    bind: { item: $asset }
  - slot: status
    component: view.agent_status
    bind: { item: agent/brand-asset-maker }
  - slot: check
    component: view.command
    bind: { item: command/check }
    controllers: [ctl.run]
  - slot: checklog
    component: view.log
    bind: { log: { item: command/check, limit: 50 } }
  - slot: check2
    component: view.command
    bind: { item: command/check-2 }
    controllers: [ctl.run]
  - slot: check2log
    component: view.log
    bind: { log: { item: command/check-2, limit: 50 } }
"#;

/// The brand host with a long script and two commands.
fn build_host() -> FakeHost {
    let mut host = FakeHost::brand();
    let code: String = (1..=80).map(|n| format!("var line_{n} = {n}\n")).collect();
    host.items.insert(
        "note/code".into(),
        item("note", "code", json!({"title": "player.gd", "text": code})),
    );
    for (id, argv) in [
        (
            "check",
            json!(["godot", "--headless", "--editor", "--quit"]),
        ),
        (
            "check-2",
            json!(["godot", "--headless", "--quit-after", "180"]),
        ),
    ] {
        host.items.insert(
            format!("command/{id}"),
            item("command", id, json!({"title": "Check", "argv": argv})),
        );
    }
    host
}

/// How much of the code editor shows: from the top of its text to the
/// bottom of its card.
fn code_shown(harness: &Harness<'static, Bench>) -> f32 {
    let text = harness.get_by_role(egui::Role::TextInput).rect();
    let card = card_around(harness, harness.get_by_label("Edit").rect());
    card.bottom() - text.top()
}

#[test]
fn a_code_editor_over_a_list_gets_room_for_its_code_at_1200_by_800() {
    for size in SIZES {
        let harness = panel_harness(view_of(BUILD, None), build_host(), size);
        let shown = code_shown(&harness);
        // A line of code is 15 points: at least a dozen show.
        assert!(
            shown >= 12.0 * 15.0,
            "at {size:?} the code editor shows {shown} points of code"
        );
    }
}

#[test]
fn a_strip_of_command_cards_takes_only_the_height_it_needs() {
    // Where the room is short, the strip's least decides its height (in
    // a taller window it has the template's share).
    {
        let size = SIZES[0];
        let harness = panel_harness(view_of(BUILD, None), build_host(), size);
        let run = harness
            .get_all_by_role_and_label(egui::Role::Button, "Run")
            .next()
            .expect("a Run button")
            .rect();
        // The strip's cards end a card's padding under their Run button
        // and a little room more, not a canvas's height under it.
        let card = card_around(&harness, run);
        let under = card.bottom() - run.bottom();
        assert!(
            under < 60.0,
            "at {size:?} the command's card runs {under} past its Run button: {card:?}"
        );
    }
}

/// Live run 13's Playtest & Tuning: a list beside fields over code beside
/// a sheet over its animation, with four buttons over the panel.
const PLAYTEST: &str = r#"
panel_id: playtest
title: "Playtest"
header:
  - component: view.agent_status
    bind: { item: agent/brand-asset-maker }
  - controllers: [{ pack: ctl.invoke, agent: brand-asset-maker, item: $asset, label: Tune hero code, prompt: Go }]
  - controllers: [{ pack: ctl.invoke, agent: brand-asset-maker, item: $asset, label: Tune enemy code, prompt: Go }]
layout:
  split:
    direction: horizontal
    ratio: 0.26
    a: assets
    b:
      split:
        direction: vertical
        ratio: 0.42
        a: { split: { direction: horizontal, ratio: 0.5, a: details, b: details2 } }
        b:
          split:
            direction: horizontal
            ratio: 0.62
            a: code
            b: { split: { direction: vertical, ratio: 0.55, a: sheet, b: play } }
selections:
  asset: { kind: brand_asset, cardinality: one, default: first }
components:
  - slot: assets
    component: view.table
    bind: { items: [brand_asset] }
    controllers: [{ pack: ctl.select, into: asset }]
  - slot: details
    component: view.field_grid
    bind: { item: $asset }
    controllers: [ctl.field_edit]
  - slot: details2
    component: view.field_grid
    bind: { item: $asset }
  - slot: code
    component: view.text_doc
    bind: { item: note/code }
    props: { field: text }
    controllers: [ctl.text_edit]
  - slot: sheet
    component: view.sprite_sheet
    bind: { item: "sprite/hero", asset: sprite }
  - slot: play
    component: view.animation
    bind: { item: "sprite/hero", asset: sprite }
    controllers: [ctl.transport]
"#;

/// The brand host with the hero's frames and a script.
fn playtest_host() -> FakeHost {
    let mut host = build_host();
    let media = media_panels::media_host();
    host.items.extend(media.items);
    host.images.extend(media.images);
    host.sizes.extend(media.sizes);
    let sprites = media_panels::sprite_host();
    host.items.extend(sprites.items);
    host.images.extend(sprites.images);
    host.sizes.extend(sprites.sizes);
    host
}

/// The smallest card around `rect`.
fn card_around(harness: &Harness<'static, Bench>, rect: egui::Rect) -> egui::Rect {
    let raised = crate::theme::Theme::default().raised;
    harness
        .output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Rect(card) if card.fill == raised => Some(card.rect),
            _ => None,
        })
        .filter(|card| card.contains(rect.center()))
        .min_by(|a, b| a.height().total_cmp(&b.height()))
        .expect("a card around it")
}

#[test]
fn an_animation_under_its_sheet_shows_whole_with_its_transport() {
    // Its sheet as a strip of frames, and as the live panel had it: the
    // sheet's picture on a canvas.
    let canvas = PLAYTEST.replace(
        "    component: view.sprite_sheet\n    bind: { item: \"sprite/hero\", asset: sprite }",
        "    component: view.image_canvas\n    bind: { item: \"brand_asset/honolulu\", asset: content }\n    controllers: [ctl.navigate]",
    );
    assert_ne!(canvas, PLAYTEST);
    let specs = [PLAYTEST.to_owned(), canvas];
    for (spec, size) in specs.iter().flat_map(|spec| SIZES.map(|size| (spec, size))) {
        let harness = panel_harness(view_of(spec, None), playtest_host(), size);
        let play = harness.get_by_label(crate::packs::transport::PLAY).rect();
        let card = card_around(&harness, play);
        assert!(
            play.bottom() <= card.bottom() - 8.0,
            "at {size:?} Play ends at {}, past its card at {}",
            play.bottom(),
            card.bottom()
        );
        let stage = harness
            .get_all_by_role(egui::Role::Image)
            .filter(|node| {
                node.accesskit_node()
                    .label()
                    .is_some_and(|label| label.starts_with("Frame "))
            })
            .map(|node| node.rect())
            .find(|stage| card.contains(stage.center()))
            .expect("the animation's stage");
        assert!(
            stage.top() >= card.top() && stage.bottom() <= play.top(),
            "at {size:?} the stage {stage:?} is not whole over Play {play:?} in {card:?}"
        );
    }
}

#[test]
fn a_second_half_that_needs_more_squeezes_the_first_to_its_least() {
    use crate::panel::{MIN_HALF_HEIGHT, MIN_SQUEEZED_HEIGHT, pane_heights};
    // Live run 13's sheet over its animation at 1200 x 800.
    let (first, second) = pane_heights(385.0, 8.0, 0.55, [220.0, 330.0]).unwrap();
    assert_eq!(first, MIN_SQUEEZED_HEIGHT);
    assert_eq!(second, 377.0 - MIN_SQUEEZED_HEIGHT);
    // Asking for no more than the floor leaves the first its share.
    let (first, _) = pane_heights(600.0, 0.0, 0.2, [0.0, 0.0]).unwrap();
    assert_eq!(first, MIN_HALF_HEIGHT);
}

#[test]
fn a_pane_needs_what_its_view_says_else_what_it_drew_under_controls() {
    use crate::panel::LEAST_VIEW;
    use crate::panel::pane_least;
    // A canvas, or a code editor, says what it needs.
    assert_eq!(pane_least(Some(300.0), 10.0, Some(40.0)), Some(340.0));
    assert_eq!(pane_least(Some(20.0), 10.0, None), Some(LEAST_VIEW));
    // A command's card says nothing: it needs what it drew.
    assert_eq!(pane_least(None, 60.0, Some(40.0)), Some(100.0));
    assert_eq!(pane_least(None, 900.0, Some(40.0)), Some(40.0 + LEAST_VIEW));
    // With nothing said and no controls, the split shares the room.
    assert_eq!(pane_least(None, 60.0, None), None);
}
