//! Panels never overflow sideways: at narrow widths the layout stacks and
//! every widget stays inside the room.

use egui_kittest::kittest::{NodeT, Queryable};

use super::*;

/// The widest right edge of any accessible node, from the harness root.
fn right_edge(harness: &Harness<'static, Bench>) -> f64 {
    fn walk(node: egui_kittest::kittest::AccessKitNode<'_>, widest: &mut f64) {
        if let Some(bounds) = node.bounding_box() {
            *widest = widest.max(bounds.x1);
        }
        for child in node.children() {
            walk(child, widest);
        }
    }
    let mut widest = 0.0;
    walk(harness.root().accesskit_node(), &mut widest);
    widest
}

#[test]
fn a_narrow_panel_stacks_and_stays_inside_the_room() {
    for width in [260.0_f32, 340.0, 480.0, 700.0, 1000.0] {
        let harness = panel_harness(
            brand_view(None),
            FakeHost::brand(),
            egui::vec2(width, 700.0),
        );
        assert!(
            right_edge(&harness) <= f64::from(width) + 1.0,
            "at {width} wide, something reaches {}",
            right_edge(&harness)
        );
    }
}

#[test]
fn a_wide_panel_puts_the_list_beside_the_details() {
    let harness = panel_harness(
        brand_view(None),
        FakeHost::brand(),
        egui::vec2(1000.0, 700.0),
    );
    let row = harness
        .get_by_role_and_label(egui::Role::Button, "Primary logo")
        .rect();
    let title = harness
        .get_text_input("Honolulu shoreline reference")
        .rect();
    assert!(title.left() > row.right() - 1.0, "{title:?} beside {row:?}");
}

#[test]
fn a_narrow_panel_puts_the_details_under_the_list() {
    let harness = panel_harness(
        brand_view(None),
        FakeHost::brand(),
        egui::vec2(380.0, 900.0),
    );
    let row = harness
        .get_by_role_and_label(egui::Role::Button, "Primary logo")
        .rect();
    let title = harness
        .get_text_input("Honolulu shoreline reference")
        .rect();
    assert!(title.top() > row.bottom() - 1.0, "{title:?} under {row:?}");
}

/// A sprite's strip and its animation side by side, each with a transport.
const SIDE_BY_SIDE: &str = r#"
panel_id: hero
title: "Hero"
layout: { split: { direction: horizontal, a: strip, b: play } }
components:
  - slot: strip
    component: view.sprite_sheet
    bind: { item: "sprite/hero", asset: sprite }
    controllers: [ctl.transport]
  - slot: play
    component: view.animation
    bind: { item: "sprite/hero", asset: sprite }
    controllers: [ctl.transport]
"#;

#[test]
fn transports_side_by_side_stay_inside_the_room() {
    for width in [480.0_f32, 700.0, 1000.0] {
        let harness = panel_harness(
            view_of(SIDE_BY_SIDE, None),
            media_panels::sprite_host(),
            egui::vec2(width, 900.0),
        );
        assert!(
            right_edge(&harness) <= f64::from(width) + 1.0,
            "at {width} wide, something reaches {}",
            right_edge(&harness)
        );
    }
}

/// Live run 9's Pixel Art shape: a list beside a card on top, the fields
/// under them.
const TOP_AND_BOTTOM: &str = r#"
panel_id: brand-assets
title: "Brand Assets"
layout:
  split:
    direction: vertical
    ratio: 0.5
    a: { split: { direction: horizontal, ratio: 0.3, a: assets, b: preview } }
    b: details
selections:
  asset: { kind: brand_asset, cardinality: one, default: first }
components:
  - slot: assets
    component: view.table
    bind: { items: [brand_asset] }
    controllers: [{ pack: ctl.select, into: asset }]
  - slot: preview
    component: view.item_card
    bind: { item: $asset }
  - slot: details
    component: view.field_grid
    bind: { item: $asset }
    controllers: [ctl.field_edit]
"#;

#[test]
fn a_vertical_split_shares_the_room_so_its_bottom_half_is_on_screen() {
    for size in [egui::vec2(1200.0, 800.0), egui::vec2(1400.0, 900.0)] {
        let harness = panel_harness(view_of(TOP_AND_BOTTOM, None), FakeHost::brand(), size);
        let row = harness
            .get_by_role_and_label(egui::Role::Button, "Primary logo")
            .rect();
        let title = harness
            .get_text_input("Honolulu shoreline reference")
            .rect();
        assert!(title.top() > row.bottom(), "{title:?} under {row:?}");
        assert!(
            title.bottom() <= size.y,
            "at {size:?} the fields start below the fold: {title:?}"
        );
        // The top half takes about its share, not the whole window.
        assert!(
            title.top() > size.y * 0.35 && title.top() < size.y * 0.7,
            "at {size:?} the bottom half starts at {}",
            title.top()
        );
    }
}

#[test]
fn a_vertical_split_in_a_short_room_stacks() {
    let harness = panel_harness(
        view_of(TOP_AND_BOTTOM, None),
        FakeHost::brand(),
        egui::vec2(1200.0, 300.0),
    );
    let row = harness
        .get_by_role_and_label(egui::Role::Button, "Primary logo")
        .rect();
    let title = harness
        .get_text_input("Honolulu shoreline reference")
        .rect();
    assert!(title.top() > row.bottom(), "{title:?} under {row:?}");
}

/// The cards drawn (the raised, outlined frames), top to bottom.
fn cards(harness: &Harness<'static, Bench>) -> Vec<egui::Rect> {
    let raised = crate::theme::Theme::default().raised;
    let mut found: Vec<egui::Rect> = harness
        .output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Rect(rect) if rect.fill == raised => Some(rect.rect),
            _ => None,
        })
        .collect();
    found.sort_by(|a, b| a.top().total_cmp(&b.top()));
    found
}

#[test]
fn a_lone_card_in_a_pane_runs_to_the_bottom_of_the_room() {
    for (yaml, size) in [
        (BRAND, egui::vec2(1000.0, 800.0)),
        (TOP_AND_BOTTOM, egui::vec2(1200.0, 800.0)),
    ] {
        let harness = panel_harness(view_of(yaml, None), FakeHost::brand(), size);
        // The list (left) in the brand panel; the fields under the list
        // and the card in the other.
        let lowest = cards(&harness)
            .iter()
            .filter(|card| card.left() < 10.0)
            .map(|card| card.bottom())
            .fold(0.0_f32, f32::max);
        assert!(
            lowest > size.y - 14.0,
            "at {size:?} the lowest card on the left ends at {lowest}: {:?}",
            cards(&harness)
        );
    }
}

/// Live run 10's Pixel Art shape: a list beside a picture with its tools
/// and an animation with its transport on top, a strip and fields under.
const STUDIO: &str = r#"
panel_id: studio
title: "Studio"
layout:
  tabs:
    - title: Characters
      content:
        split:
          direction: horizontal
          ratio: 0.25
          a: assets
          b:
            split:
              direction: vertical
              ratio: 0.7
              a: { split: { direction: horizontal, ratio: 0.5, a: preview, b: play } }
              b: { split: { direction: horizontal, ratio: 0.6, a: strip, b: details } }
    - title: Other
      content: { single: strip }
header:
  - component: view.agent_status
    bind: { item: agent/brand-asset-maker }
  - controllers: [{ pack: ctl.invoke, agent: brand-asset-maker, item: $asset, label: Remake, prompt: Go }]
  - controllers: [{ pack: ctl.invoke, agent: brand-asset-maker, item: $asset, label: Add one, prompt: Go }]
selections:
  asset: { kind: brand_asset, cardinality: one, default: first }
components:
  - slot: assets
    component: view.table
    bind: { items: [brand_asset] }
    controllers: [{ pack: ctl.select, into: asset }]
  - slot: preview
    component: view.image_canvas
    bind: { item: $asset, asset: content }
    controllers: [ctl.pixel_edit, ctl.navigate]
  - slot: play
    component: view.animation
    bind: { linked: ["sprite/hero", frames] }
    controllers:
      - ctl.transport
      - { pack: ctl.invoke, agent: brand-asset-maker, item: $asset, label: "Change it", prompt: Go }
  - slot: strip
    component: view.sprite_sheet
    bind: { linked: ["sprite/hero", frames] }
  - slot: details
    component: view.field_grid
    bind: { item: $asset }
    controllers: [ctl.field_edit]
"#;

/// The brand host with Honolulu's picture, as wide as a sprite sheet and
/// with a stroke not yet saved, and the hero's frames.
fn studio_host() -> FakeHost {
    let mut host = media_panels::media_host();
    host.sizes.insert("brand_asset/honolulu".into(), [128, 64]);
    let honolulu = host.items.get_mut("brand_asset/honolulu").unwrap();
    honolulu.parts[0].working = Some(panel_spec::slice::WorkingInfo {
        base_sha256: None,
        layers: vec![panel_spec::slice::LayerInfo {
            id: "user-1".into(),
            kind: panel_spec::slice::LayerKind::Strokes,
            actor: panel_spec::Actor::User,
            visible: true,
            payload: serde_json::json!({"ops": []}),
        }],
        stale: false,
    });
    let sprites = media_panels::sprite_host();
    host.items.extend(sprites.items);
    host.images.extend(sprites.images);
    host
}

#[test]
fn an_editors_controls_stay_in_its_pane_whatever_the_window() {
    // The fake's views are a little shorter than a live project's (no
    // file picker, no states): the shortest window stands for 1200 x 800.
    let sizes = [(1200.0, 640.0), (1200.0, 800.0), (1400.0, 900.0)];
    for size in sizes.map(|(w, h)| egui::vec2(w, h)) {
        let harness = panel_harness(view_of(STUDIO, None), studio_host(), size);
        // The bottom half starts at the fields.
        let fields = harness
            .get_text_input("Honolulu shoreline reference")
            .rect();
        for label in [
            crate::packs::pixel::SAVE,
            "Pencil",
            crate::packs::transport::PLAY,
            "Change it",
        ] {
            let control = harness.get_by_label(label).rect();
            assert!(
                control.bottom() < fields.top() - 20.0,
                "at {size:?} {label} ends at {} but its pane ends by {}",
                control.bottom(),
                fields.top()
            );
        }
    }
}

/// Live run 11's Pixel Art: four buttons over the panel, and a picture
/// whose slot holds two pictures (a key pose and a sheet), so a row of
/// them stands over the picture with the unsaved-edits badge.
fn run11_host() -> FakeHost {
    let mut host = studio_host();
    let honolulu = host.items.get_mut("brand_asset/honolulu").unwrap();
    let mut key = honolulu.parts[0].clone();
    key.path = Some("assets/honolulu-key.png".into());
    key.working = None;
    honolulu.parts.push(key);
    host
}

/// Live run 11's Pixel Art layout: pickers on the left; tabs on the
/// right, the picture beside the animation over the strip and fields.
const RUN11: &str = r#"
panel_id: pixel
title: "Pixel Art"
layout:
  split:
    direction: horizontal
    ratio: 0.28
    a: assets
    b:
      tabs:
        - title: Hero
          content:
            split:
              direction: vertical
              ratio: 0.65
              a: { split: { direction: horizontal, ratio: 0.55, a: preview, b: play } }
              b: { split: { direction: horizontal, ratio: 0.5, a: strip, b: details } }
        - title: Tiles
          content: { single: strip }
header:
  - component: view.agent_status
    bind: { item: agent/brand-asset-maker }
  - controllers: [{ pack: ctl.invoke, agent: brand-asset-maker, item: $asset, label: Remake, prompt: Go }]
  - controllers: [{ pack: ctl.invoke, agent: brand-asset-maker, item: $asset, label: Add one, prompt: Go }]
selections:
  asset: { kind: brand_asset, cardinality: one, default: first }
components:
  - slot: assets
    component: view.table
    bind: { items: [brand_asset] }
    controllers: [{ pack: ctl.select, into: asset }]
  - slot: preview
    component: view.image_canvas
    bind: { item: $asset, asset: content }
    controllers: [ctl.navigate, ctl.pixel_edit]
  - slot: play
    component: view.animation
    bind: { linked: ["sprite/hero", frames] }
    controllers: [ctl.transport]
  - slot: strip
    component: view.sprite_sheet
    bind: { linked: ["sprite/hero", frames] }
  - slot: details
    component: view.field_grid
    bind: { item: $asset }
    controllers: [ctl.field_edit]
"#;

#[test]
fn an_editor_with_a_row_of_pictures_keeps_save_in_its_pane_at_1200_by_800() {
    for size in [egui::vec2(1200.0, 800.0), egui::vec2(1400.0, 900.0)] {
        let mut harness = panel_harness(view_of(RUN11, None), run11_host(), size);
        // The app's spacing: its controls are taller than egui's own.
        harness.ctx.all_styles_mut(|style| {
            style.spacing.item_spacing = egui::vec2(8.0, 8.0);
            style.spacing.button_padding = egui::vec2(12.0, 4.0);
            style.spacing.interact_size.y = 28.0;
        });
        harness.run_ok();
        let picture = canvas(&harness);
        // The pane's end: the animation's card beside it ends there, and
        // the strip's card starts a gap under it.
        let all = cards(&harness);
        let beside = all
            .iter()
            .filter(|card| card.left() > picture.right() && card.top() < picture.center().y)
            .map(|card| card.bottom())
            .fold(f32::INFINITY, f32::min);
        let under = all
            .iter()
            .filter(|card| card.top() > picture.bottom() && card.left() < picture.center().x)
            .map(|card| card.top())
            .fold(f32::INFINITY, f32::min);
        for label in [crate::packs::pixel::SAVE, "Pencil"] {
            let control = harness.get_by_label(label).rect();
            assert!(
                control.bottom() <= beside - 8.0 && control.bottom() < under,
                "at {size:?} {label} ends at {} but its pane at {beside} (the next at {under})",
                control.bottom(),
            );
        }
        // Every card of the pane ends with the pane: none runs into the
        // one under it.
        for card in all.iter().filter(|card| card.contains(picture.center())) {
            assert!(card.bottom() < under, "{card:?} runs past {under}");
        }
    }
}

/// Live run 10's Tileset tab: a list filling the top half of a vertical
/// split, a picture with its tools under it.
const OVER_AND_UNDER: &str = r#"
panel_id: tiles
title: "Tiles"
layout:
  split:
    direction: vertical
    ratio: 0.6
    a: assets
    b: preview
selections:
  asset: { kind: brand_asset, cardinality: one, default: first }
components:
  - slot: assets
    component: view.table
    bind: { items: [brand_asset] }
    controllers: [{ pack: ctl.select, into: asset }]
  - slot: preview
    component: view.image_canvas
    bind: { item: $asset, asset: content }
    controllers: [ctl.pixel_edit, ctl.navigate]
"#;

#[test]
fn an_editor_under_a_list_takes_the_height_its_controls_need() {
    for size in [egui::vec2(1200.0, 800.0), egui::vec2(1400.0, 900.0)] {
        let harness = panel_harness(view_of(OVER_AND_UNDER, None), studio_host(), size);
        let picture = canvas(&harness);
        for label in [crate::packs::pixel::SAVE, "Pencil"] {
            let control = harness.get_by_label(label).rect();
            assert!(
                control.bottom() < size.y - 8.0,
                "at {size:?} {label} ends at {}, past the room",
                control.bottom()
            );
        }
        // The picture keeps a useful size.
        assert!(picture.height() >= 96.0, "{picture:?}");
    }
}

/// The canvas's picture.
fn canvas(harness: &Harness<'static, Bench>) -> egui::Rect {
    harness
        .get_by_role_and_label(
            egui::Role::Image,
            "Honolulu shoreline reference (honolulu.png)",
        )
        .rect()
}

/// Live run 10's Code & Data tab: two rows of four files, the first two
/// long scripts.
const FILES: &str = r#"
panel_id: files
title: "Files"
layout:
  grid:
    cols: 4
    rows: 2
    cells: [s1, s2, d1, d2, d3, d4, d5, d6]
components:
  - { slot: s1, component: view.text_doc, bind: { item: file/scripts/one.gd } }
  - { slot: s2, component: view.text_doc, bind: { item: file/scripts/two.gd } }
  - { slot: d1, component: view.text_doc, bind: { item: file/data/d1.json } }
  - { slot: d2, component: view.text_doc, bind: { item: file/data/d2.json } }
  - { slot: d3, component: view.text_doc, bind: { item: file/data/d3.json } }
  - { slot: d4, component: view.text_doc, bind: { item: file/data/d4.json } }
  - { slot: d5, component: view.text_doc, bind: { item: file/data/d5.json } }
  - { slot: d6, component: view.text_doc, bind: { item: file/data/d6.json } }
"#;

/// Two long scripts and six short data files, as items.
fn files_host() -> FakeHost {
    let mut host = FakeHost::default();
    let long: String = (0..200).map(|n| format!("line {n}\n")).collect();
    for (path, text) in [("scripts/one.gd", long.clone()), ("scripts/two.gd", long)] {
        let file = item("file", path, json!({ "text": text }));
        host.items.insert(file.key.clone(), file);
    }
    for at in 1..=6 {
        let path = format!("data/d{at}.json");
        let file = item(
            "file",
            &path,
            json!({ "text": format!("{{\"cell\": {at}}}") }),
        );
        host.items.insert(file.key.clone(), file);
    }
    host
}

#[test]
fn a_grids_rows_share_the_room_so_every_cell_is_on_screen() {
    for size in [egui::vec2(1200.0, 800.0), egui::vec2(1400.0, 900.0)] {
        let harness = panel_harness(view_of(FILES, None), files_host(), size);
        for at in 1..=6 {
            let cell = harness
                .query_by_label_contains(&format!("\"cell\": {at}"))
                .unwrap_or_else(|| panic!("no cell {at}"))
                .rect();
            assert!(
                cell.bottom() < size.y,
                "at {size:?} cell {at} is at {cell:?}, below the fold"
            );
        }
        // Each cell names its file.
        for path in ["scripts/one.gd", "data/d1.json", "data/d6.json"] {
            assert!(
                harness.query_by_label(path).is_some(),
                "no cell names {path}"
            );
        }
    }
}

/// Live run 10's Level Editor: a map over the level's fields, the last of
/// them below the fold.
const MAP_OVER_FIELDS: &str = r#"
panel_id: levels
title: "Levels"
header:
  - component: view.agent_status
    bind: { item: agent/brand-asset-maker }
  - controllers: [{ pack: ctl.create, kind: brand_asset, select: asset }]
layout:
  split:
    direction: vertical
    ratio: 0.65
    a: preview
    b: details
selections:
  asset: { kind: brand_asset, cardinality: one, default: first }
components:
  - slot: preview
    component: view.image_canvas
    bind: { item: $asset, asset: content }
    controllers: [ctl.navigate]
  - slot: details
    component: view.field_grid
    bind: { item: $asset }
    props: { fields: [title, rights_notes, type, weight] }
    controllers: [ctl.field_edit]
"#;

/// Live run 10's Level Editor's right column: tiles over a music player.
const TILES_OVER_MUSIC: &str = r#"
panel_id: levels
title: "Levels"
header:
  - component: view.agent_status
    bind: { item: agent/brand-asset-maker }
  - component: view.agent_status
    bind: { item: agent/brand-asset-maker }
  - controllers: [{ pack: ctl.create, kind: brand_asset, select: asset }]
layout:
  split:
    direction: horizontal
    ratio: 0.27
    a: picker
    b:
      split:
        direction: vertical
        ratio: 0.65
        a:
          split:
            direction: horizontal
            ratio: 0.65
            a: preview
            b: { split: { direction: vertical, ratio: 0.6, a: assets, b: music } }
        b: details
selections:
  asset: { kind: brand_asset, cardinality: one, default: first }
components:
  - slot: preview
    component: view.image_canvas
    bind: { item: $asset, asset: content }
    controllers: [ctl.navigate]
  - slot: picker
    component: view.table
    bind: { items: [brand_asset] }
    controllers: [{ pack: ctl.select, into: asset }]
  - slot: assets
    component: view.table
    bind: { items: [brand_asset] }
  - slot: music
    component: view.audio
    bind: { item: sfx/song, asset: audio }
    controllers: [ctl.transport]
  - slot: details
    component: view.field_grid
    bind: { item: $asset }
    props: { fields: [title, rights_notes, type, weight] }
    controllers: [ctl.field_edit]
"#;

/// The studio's host with a 30.6 second song.
fn music_host() -> FakeHost {
    let mut host = studio_host();
    let mut song = item("sfx", "song", json!({}));
    song.parts.push(panel_spec::slice::SlicePart::made(
        "audio",
        "music/song.mp3",
        "audio/mpeg",
    ));
    host.items.insert(song.key.clone(), song);
    host.durations.insert("sfx/song".into(), 30_600);
    host.waves.insert("sfx/song".into(), vec![0.5; 64]);
    host
}

/// A list over a music player in a short window: the player's pane is
/// as short as live run 10's Level Editor's at 1200 x 800.
const LIST_OVER_MUSIC: &str = r#"
panel_id: music
title: "Music"
layout: { split: { direction: vertical, ratio: 0.6, a: assets, b: music } }
components:
  - slot: assets
    component: view.table
    bind: { items: [brand_asset] }
  - slot: music
    component: view.audio
    bind: { item: sfx/song, asset: audio }
    controllers: [ctl.transport]
"#;

/// Live run 11's Music tab: a list beside a player over four fields (a
/// title, a description, two numbers).
const LIST_BESIDE_PLAYER_AND_FIELDS: &str = r#"
panel_id: music
title: "Music"
header:
  - component: view.agent_status
    bind: { item: agent/brand-asset-maker }
  - controllers: [{ pack: ctl.create, kind: brand_asset, select: asset }]
layout:
  tabs:
    - title: Music
      content:
        split:
          direction: horizontal
          ratio: 0.45
          a: assets
          b: { split: { direction: vertical, ratio: 0.4, a: music, b: details } }
    - title: Other
      content: { single: assets }
selections:
  asset: { kind: brand_asset, cardinality: one, default: first }
components:
  - slot: assets
    component: view.table
    bind: { items: [brand_asset] }
    controllers: [{ pack: ctl.select, into: asset }]
  - slot: music
    component: view.audio
    bind: { item: sfx/song, asset: audio }
    controllers: [ctl.transport]
  - slot: details
    component: view.field_grid
    bind: { item: $asset }
    props: { fields: [title, rights_notes, type, weight] }
    controllers: [ctl.field_edit]
"#;

#[test]
fn a_player_over_fields_shows_every_field_at_1200_by_800() {
    // Live run 11's Music & SFX: the fields beside the list were one
    // column, Duration under the fold.
    for size in [egui::vec2(1200.0, 800.0), egui::vec2(1400.0, 900.0)] {
        // Each field with a line of help under it, as a live kind's are.
        let mut host = music_host();
        let mut schema = crate::tests::brand_schema();
        let properties = schema["properties"].as_object_mut().unwrap();
        for (name, field) in properties.iter_mut() {
            field["description"] = json!(format!("What the {name} is."));
        }
        host.schemas.insert("brand_asset".into(), schema);
        let mut harness = panel_harness(view_of(LIST_BESIDE_PLAYER_AND_FIELDS, None), host, size);
        harness.ctx.all_styles_mut(|style| {
            style.spacing.item_spacing = egui::vec2(8.0, 8.0);
            style.spacing.button_padding = egui::vec2(12.0, 4.0);
            style.spacing.interact_size.y = 28.0;
        });
        harness.run_ok();
        let last = harness
            .get_by_role_and_label(egui::Role::Slider, "Weight")
            .rect();
        let card = cards(&harness)
            .into_iter()
            .filter(|card| card.contains(last.center()))
            .min_by(|a, b| a.height().total_cmp(&b.height()))
            .expect("the fields' card");
        assert!(
            last.bottom() < card.bottom() - 8.0,
            "at {size:?} the last field ends at {}, past its card at {}",
            last.bottom(),
            card.bottom()
        );
    }
}

/// Three agents' statuses over a button and a list.
const STATUSES: &str = r#"
panel_id: review
title: "Review"
header:
  - component: view.agent_status
    bind: { item: agent/brand-asset-maker }
  - component: view.agent_status
    bind: { item: agent/second }
  - component: view.agent_status
    bind: { item: agent/third }
  - controllers: [{ pack: ctl.create, kind: brand_asset }]
layout: { single: assets }
components:
  - slot: assets
    component: view.table
    bind: { items: [brand_asset] }
"#;

#[test]
fn agents_statuses_share_a_row() {
    let mut host = FakeHost::brand();
    for (id, name) in [("second", "Second Agent"), ("third", "Third Agent")] {
        let agent = item("agent", id, json!({ "name": name }));
        host.items.insert(agent.key.clone(), agent);
    }
    let harness = panel_harness(view_of(STATUSES, None), host, egui::vec2(1200.0, 800.0));
    let top = |name: &str| harness.get_by_label(&format!("{name}:")).rect().top();
    let first = top("Brand Asset Maker");
    assert_eq!(top("Second Agent"), first);
    assert_eq!(top("Third Agent"), first);
    // The button is on a row of its own, under them.
    let button = harness.get_by_label("New brand asset").rect();
    assert!(button.top() > first + 10.0, "{button:?}");
}

#[test]
fn another_component_in_the_header_keeps_a_row_of_its_own() {
    let mut host = FakeHost::brand();
    let second = item("agent", "second", json!({ "name": "Second Agent" }));
    host.items.insert(second.key.clone(), second);
    let yaml = STATUSES.replace(
        "  - component: view.agent_status\n    bind: { item: agent/second }\n",
        "  - component: view.item_card\n    bind: { item: brand_asset/logo }\n",
    );
    let harness = panel_harness(view_of(&yaml, None), host, egui::vec2(1200.0, 800.0));
    let maker = harness.get_by_label("Brand Asset Maker:").rect();
    let card = harness
        .query_all_by_label("Primary logo")
        .map(|node| node.rect())
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap();
    assert!(card.top() > maker.bottom(), "{card:?} under {maker:?}");
}

#[test]
fn a_grid_in_a_short_room_keeps_its_rows_natural() {
    let size = egui::vec2(1200.0, 300.0);
    let harness = panel_harness(view_of(FILES, None), files_host(), size);
    let first = harness.get_by_label("data/d1.json").rect();
    let below = harness.get_by_label("data/d3.json").rect();
    // The long scripts in the first row push the second row past them.
    assert!(below.top() > size.y, "{below:?}");
    assert!(first.top() < size.y);
}

#[test]
fn a_sound_with_no_transport_named_still_plays() {
    // Live run 10's Review panel showed its level's music with no Play.
    let bare = LIST_OVER_MUSIC.replace("    controllers: [ctl.transport]\n", "");
    let harness = panel_harness(
        view_of(&bare, None),
        music_host(),
        egui::vec2(1200.0, 800.0),
    );
    let play = harness.get_by_label(crate::packs::transport::PLAY);
    assert!(!play.accesskit_node().is_disabled());
}

#[test]
fn a_short_music_player_shrinks_its_waveform_to_keep_its_transport() {
    let size = egui::vec2(1200.0, 400.0);
    let harness = panel_harness(view_of(LIST_OVER_MUSIC, None), music_host(), size);
    let playhead = harness.get_by_label("Playhead").rect();
    assert!(
        playhead.bottom() < size.y - 12.0,
        "the playhead ends at {}, past its pane",
        playhead.bottom()
    );
}

#[test]
fn a_music_player_under_a_list_keeps_its_transport_in_its_pane() {
    for size in [egui::vec2(1200.0, 800.0), egui::vec2(1400.0, 900.0)] {
        let harness = panel_harness(view_of(TILES_OVER_MUSIC, None), music_host(), size);
        let fields = harness
            .get_text_input("Honolulu shoreline reference")
            .rect();
        let playhead = harness.get_by_label("Playhead").rect();
        // The fields' pane starts a label and a card's edge over them;
        // the player's pane ends a gap over that.
        assert!(
            playhead.bottom() < fields.top() - 56.0,
            "at {size:?} the playhead ends at {}, past its pane (the fields start at {})",
            playhead.bottom(),
            fields.top()
        );
    }
}

#[test]
fn a_wide_short_pane_of_fields_shows_them_all() {
    for size in [egui::vec2(1200.0, 800.0), egui::vec2(1400.0, 900.0)] {
        let harness = panel_harness(view_of(MAP_OVER_FIELDS, None), studio_host(), size);
        let last = harness.get_by_role(egui::Role::Slider).rect();
        assert!(
            last.bottom() < size.y - 8.0,
            "at {size:?} the last field ends at {}, below the fold",
            last.bottom()
        );
    }
}

#[test]
fn a_scrolled_pane_keeps_its_card_and_scrolls_inside_it() {
    // Live run 11's Level Editor at 1200 x 800: its fields' pane scrolled
    // card and all, so the card's top edge left and the fields ran up to
    // the pane's edge with nothing round them.
    let size = egui::vec2(700.0, 420.0);
    let mut harness = panel_harness(view_of(TOP_AND_BOTTOM, None), FakeHost::brand(), size);
    let lowest = |harness: &Harness<'static, Bench>| {
        cards(harness)
            .into_iter()
            .max_by(|a, b| a.top().total_cmp(&b.top()))
            .expect("the fields' card")
    };
    let card = lowest(&harness);
    let title = harness
        .get_text_input("Honolulu shoreline reference")
        .rect();
    harness.hover_at(card.center());
    for _ in 0..8 {
        harness.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -120.0),
            modifiers: egui::Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
        });
        harness.step();
    }
    harness.run_ok();
    let moved = harness
        .get_text_input("Honolulu shoreline reference")
        .rect();
    assert!(moved.top() < title.top(), "the fields scrolled: {moved:?}");
    let after = lowest(&harness);
    assert_eq!(after, card, "the card stays where the pane is");
    // What scrolls is clipped inside the card.
    let clipped = harness
        .output()
        .shapes
        .iter()
        .filter(|shape| matches!(shape.shape, egui::Shape::Text(_)))
        .filter(|shape| {
            shape.clip_rect.top() > card.top() - 1.0 && shape.clip_rect.top() < card.bottom()
        })
        .all(|shape| shape.clip_rect.top() >= card.top());
    assert!(clipped, "text is clipped inside the card");
}
