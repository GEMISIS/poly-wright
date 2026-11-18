//! Panels fit their window: content with a natural height is given it and
//! never scrolls inside its pane, collections take what is left, and when
//! it all needs more than the window the panel scrolls once, as a whole.
//! Each case asserts the measured check ([`crate::cutoff::cut_off`])
//! finds nothing cut off at each size the owner looks at.

use super::*;
use crate::cutoff::cut_off;

/// The window sizes looked at: a laptop's, a short one and a tall narrow
/// one; then what the app leaves a panel in windows of 1280 x 800 and
/// 960 x 620, beside its sidebar and under its title.
const SIZES: [egui::Vec2; 5] = [
    egui::vec2(1280.0, 800.0),
    egui::vec2(960.0, 620.0),
    egui::vec2(720.0, 900.0),
    egui::vec2(980.0, 500.0),
    egui::vec2(660.0, 330.0),
];

/// A list of mascots beside a mascot's sheet and its playback, over its
/// eight fields: the shape of a generated panel whose fields were squeezed
/// into a strip with a scroll bar of their own.
const MASCOTS: &str = r#"
panel_id: mascots
title: "Mascots"
layout:
  split:
    direction: horizontal
    ratio: 0.28
    a: list
    b:
      split:
        direction: vertical
        ratio: 0.6
        a: { split: { direction: horizontal, ratio: 0.55, a: sheet, b: playback } }
        b: fields
selections:
  mascot: { kind: mascot, cardinality: one, default: first }
components:
  - slot: list
    component: view.table
    bind: { items: [mascot] }
    props:
      caption: "Mascots greet visitors on the help pages; their fields are design notes."
      columns: [name, role, "part_status:sprite"]
    controllers: [{ pack: ctl.select, into: mascot }]
  - slot: sheet
    component: view.image_canvas
    bind: { item: $mascot, asset: sprite }
    controllers: [ctl.navigate]
  - slot: playback
    component: view.animation
    bind: { item: $mascot, asset: sprite }
    props: { state: idle }
    controllers: [ctl.transport]
  - slot: fields
    component: view.field_grid
    bind: { item: $mascot }
    props: { fields: [name, role, description, health, speed, frame_size, fps, states] }
    controllers: [ctl.field_edit]
"#;

/// A long description, many lines once wrapped.
pub(crate) const LONG: &str = "A friendly owl who greets visitors on the help pages. \
    She points at the search box when someone looks lost, nods when a question is answered, \
    and waves goodbye when the page is closed. Her feathers are a soft grey with a cream \
    chest; her eyes are large and amber. She never speaks, only gestures, and every gesture \
    loops cleanly so it can play while a page loads. Keep her small enough to sit in a \
    corner of the page without covering any text, and give her a calm idle that does not \
    pull the eye away from what the visitor is reading.";

/// The mascot kind: a long multi-line description among its fields.
fn mascot_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": {"type": "string"},
            "role": {"type": "string"},
            "description": {"type": "string", "format": "textarea"},
            "health": {"type": "integer"},
            "speed": {"type": "number"},
            "frame_size": {"type": "string"},
            "fps": {"type": "integer"},
            "states": {"type": "string"}
        }
    })
}

/// Two mascots, the owl with its sheet.
pub(crate) fn mascot_host() -> FakeHost {
    let mut host = FakeHost::default();
    host.schemas.insert("mascot".into(), mascot_schema());
    let sprites = super::media_panels::sprite_host();
    let hero = sprites.items.get("sprite/hero").expect("the hero").clone();
    let mut owl = item(
        "mascot",
        "owl",
        json!({"name": "Owl", "role": "Guide", "description": LONG, "health": 3,
               "speed": 1.5, "frame_size": "32x32", "fps": 8, "states": "idle, hop"}),
    );
    owl.parts = hero.parts.clone();
    owl.specs = hero.specs.clone();
    let robot = item(
        "mascot",
        "robot",
        json!({"name": "Robot", "role": "Error pages", "description": "Shrugs."}),
    );
    for one in [owl, robot] {
        host.items.insert(one.key.clone(), one);
    }
    host.images
        .insert("mascot/owl".into(), egui::TextureId::Managed(0));
    host.sizes.insert("mascot/owl".into(), [128, 64]);
    host
}

/// What the last frame of `yaml` over `host` cut off at each of
/// [`SIZES`], in words, each with its size.
pub(crate) fn cuts_at_each_size(yaml: &str, host: impl Fn() -> FakeHost) -> Vec<String> {
    SIZES
        .iter()
        .flat_map(|size| {
            let harness = panel_harness(view_of(yaml, None), host(), *size);
            cut_off(&harness.ctx)
                .iter()
                .map(|cut| format!("at {size:?}: {}", cut.words()))
                .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn media_over_a_long_form_is_cut_off_nowhere() {
    assert_eq!(
        cuts_at_each_size(MASCOTS, mascot_host),
        Vec::<String>::new()
    );
}

/// A list of assets with a note under it, its rows busy, beside the
/// picked one's fields.
pub(crate) const BOARD: &str = r#"
panel_id: board
title: "Board"
layout: { split: { direction: horizontal, ratio: 0.45, a: list, b: fields } }
selections:
  asset: { kind: brand_asset, cardinality: one, default: first }
components:
  - slot: list
    component: view.table
    bind: { items: [brand_asset] }
    props:
      caption: "Rights notes are checked by the legal team every quarter; a row being redrawn says so."
      columns: [title, rights_notes]
    controllers: [{ pack: ctl.select, into: asset }]
  - slot: fields
    component: view.field_grid
    bind: { item: $asset }
    controllers: [ctl.field_edit]
"#;

/// The brand host with every asset being redrawn, the logo's rights
/// note long enough to run under a badge.
pub(crate) fn busy_host() -> FakeHost {
    let mut host = FakeHost::brand();
    let logo = host.items.get_mut("brand_asset/logo").expect("the logo");
    logo.fields.insert(
        "rights_notes".into(),
        json!("Ours, registered in every market we sell in"),
    );
    let keys: Vec<String> = ["logo", "icon", "honolulu"]
        .map(|id| format!("brand_asset/{id}"))
        .to_vec();
    host.actions = vec![panel_spec::action::Action {
        key: panel_spec::action::ActionKey::agent("brand-asset-maker", keys, None),
        state: panel_spec::action::ActionState::Running,
        title: String::new(),
        since_ms: 0,
        said: String::new(),
        output: String::new(),
        step: None,
    }];
    host
}

/// The rectangle of each text drawn, with its text.
fn texts(harness: &Harness<'static, Bench>) -> Vec<(String, egui::Rect)> {
    harness
        .output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) => Some((
                text.galley.text().to_owned(),
                egui::Rect::from_min_size(text.pos, text.galley.size()),
            )),
            _ => None,
        })
        .collect()
}

#[test]
fn a_table_s_note_and_its_rows_badges_have_their_own_room() {
    assert_eq!(cuts_at_each_size(BOARD, busy_host), Vec::<String>::new());
    for size in SIZES {
        let harness = panel_harness(view_of(BOARD, None), busy_host(), size);
        let drawn = texts(&harness);
        let badges: Vec<egui::Rect> = drawn
            .iter()
            .filter(|(text, _)| text == crate::views::RUNNING_BADGE)
            .map(|(_, rect)| rect.expand2(egui::vec2(12.0, 2.0)))
            .collect();
        assert!(!badges.is_empty(), "at {size:?} no badge");
        for badge in &badges {
            let under: Vec<&(String, egui::Rect)> = drawn
                .iter()
                .filter(|(text, rect)| {
                    text != crate::views::RUNNING_BADGE && rect.intersects(*badge)
                })
                .collect();
            assert!(under.is_empty(), "at {size:?} {badge:?} covers {under:?}");
        }
    }
}

/// Tabs in the top of a split, one holding a list beside notes with a
/// button scoped to it, over a fixed asset's fields.
const TABBED: &str = r#"
panel_id: tabbed
title: "Tabbed"
selections:
  asset: { kind: brand_asset, cardinality: one, default: first }
header:
  - controllers: [{ pack: ctl.invoke, agent: brand-asset-maker, item: $asset, label: Redraw, prompt: "Redraw {{item.title}}" }]
layout:
  split:
    direction: vertical
    ratio: 0.5
    a:
      tabs:
        - { title: Assets, content: { split: { direction: horizontal, ratio: 0.5, a: list, b: card } } }
        - { title: Logo, content: logo }
    b: fields
components:
  - slot: list
    component: view.table
    bind: { items: [brand_asset] }
    controllers: [{ pack: ctl.select, into: asset }]
  - slot: card
    component: view.item_card
    bind: { item: $asset }
  - slot: logo
    component: view.item_card
    bind: { item: brand_asset/logo }
  - slot: fields
    component: view.field_grid
    bind: { item: brand_asset/icon }
    controllers: [ctl.field_edit]
"#;

#[test]
fn tabs_in_a_pane_count_their_strip_and_their_buttons() {
    assert_eq!(
        cuts_at_each_size(TABBED, FakeHost::brand),
        Vec::<String>::new()
    );
}

/// A picture with its tools over the asset's fields.
const PICTURE_OVER_FORM: &str = r#"
panel_id: picture
title: "Picture"
layout: { split: { direction: vertical, a: canvas, b: fields } }
components:
  - slot: canvas
    component: view.image_canvas
    bind: { item: brand_asset/honolulu, asset: content }
    controllers: [ctl.navigate, ctl.pixel_edit]
  - slot: fields
    component: view.field_grid
    bind: { item: brand_asset/honolulu }
    controllers: [ctl.field_edit]
"#;

/// The media host as the worker answers it, with no picture it can
/// decode: the shoreline's couldn't be loaded, and says why.
fn unreadable_host() -> FakeHost {
    let mut host = super::media_panels::media_host();
    host.worker = Some(BTreeMap::new());
    host
}

#[test]
fn a_picture_that_could_not_be_loaded_leaves_room_for_why() {
    assert_eq!(
        cuts_at_each_size(PICTURE_OVER_FORM, unreadable_host),
        Vec::<String>::new()
    );
}

#[test]
fn what_runs_past_a_pane_s_right_edge_is_cut_off() {
    // A frame's tile can't shrink: in a pane narrower than one, its right
    // side is cut, and said so.
    let yaml = SPRITE_EDITOR.replace(
        "layout: { template: editor, main: canvas, side: [fields], bottom: [frames, play] }",
        "layout: { split: { direction: vertical, a: frames, b: play } }",
    );
    let harness = panel_harness(
        view_of(&yaml, None),
        super::media_panels::sprite_host(),
        egui::vec2(90.0, 700.0),
    );
    let cuts: Vec<String> = cut_off(&harness.ctx)
        .iter()
        .map(|cut| cut.words())
        .collect();
    assert!(
        cuts.iter()
            .any(|cut| cut.starts_with("The right side in Frames (`frames`)")),
        "{cuts:?}"
    );
}

#[test]
fn a_side_by_side_split_too_narrow_stacks_and_its_list_takes_the_room_left() {
    // Too narrow for the list beside the fields: the fields keep their
    // height at the bottom of the window and the list over them has the
    // rest, as one over the other would.
    let size = egui::vec2(420.0, 900.0);
    let harness = panel_harness(view_of(BOARD, None), busy_host(), size);
    let raised = crate::theme::Theme::default().raised;
    let mut cards: Vec<egui::Rect> = harness
        .output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Rect(card) if card.fill == raised => Some(card.rect),
            _ => None,
        })
        .collect();
    cards.sort_by(|a, b| a.top().total_cmp(&b.top()));
    let (list, fields) = (cards[0], *cards.last().expect("the fields' card"));
    assert!(fields.top() > list.bottom(), "{cards:?}");
    assert!(
        fields.bottom() > size.y - 20.0 && fields.bottom() <= size.y,
        "the fields end at {}",
        fields.bottom()
    );
    assert!(cut_off(&harness.ctx).is_empty());
}

/// A sprite editor: the sheet on a canvas, its frames and playback under
/// it, the fields beside.
const SPRITE_EDITOR: &str = r#"
panel_id: sprite-editor
title: "Hero sprite"
layout: { template: editor, main: canvas, side: [fields], bottom: [frames, play] }
components:
  - slot: canvas
    component: view.image_canvas
    bind: { item: sprite/hero, asset: sprite }
    controllers: [ctl.navigate]
  - slot: frames
    component: view.sprite_sheet
    bind: { item: sprite/hero, asset: sprite }
  - slot: play
    component: view.animation
    bind: { item: sprite/hero, asset: sprite }
    controllers: [ctl.transport]
  - slot: fields
    component: view.field_grid
    bind: { item: sprite/hero }
    controllers: [ctl.field_edit]
"#;

#[test]
fn a_sprite_editor_shows_its_frames_and_canvas_whole_in_a_short_window() {
    assert_eq!(
        cuts_at_each_size(SPRITE_EDITOR, super::media_panels::sprite_host),
        Vec::<String>::new()
    );
    // Its canvas beside its frames over its playback, all over its
    // fields: a narrow strip of frames wraps, never running past its pane.
    let over = SPRITE_EDITOR.replace(
        "layout: { template: editor, main: canvas, side: [fields], bottom: [frames, play] }",
        "layout:\n  split:\n    direction: vertical\n    a: { split: { direction: horizontal, a: canvas, b: { split: { direction: vertical, a: frames, b: play } } } }\n    b: fields",
    );
    assert_ne!(over, SPRITE_EDITOR);
    assert_eq!(
        cuts_at_each_size(&over, super::media_panels::sprite_host),
        Vec::<String>::new()
    );
}

/// Three forms, one over the other: more than the short window.
const THREE_FORMS: &str = r#"
panel_id: forms
title: "Forms"
layout:
  split:
    direction: vertical
    a: first
    b: { split: { direction: vertical, a: second, b: third } }
components:
  - slot: first
    component: view.field_grid
    bind: { item: mascot/owl }
    controllers: [ctl.field_edit]
  - slot: second
    component: view.field_grid
    bind: { item: mascot/robot }
    controllers: [ctl.field_edit]
  - slot: third
    component: view.item_card
    bind: { item: mascot/owl }
"#;

#[test]
fn a_panel_taller_than_its_window_scrolls_as_a_whole() {
    assert_eq!(
        cuts_at_each_size(THREE_FORMS, mascot_host),
        Vec::<String>::new()
    );
    let size = SIZES[1];
    let mut harness = panel_harness(view_of(THREE_FORMS, None), mascot_host(), size);
    // The wheel scrolls the panel (it runs on below the window): the
    // forms move together, none scrolling on its own.
    let robot = harness.get_text_input("Robot").rect();
    let owl = harness.get_text_input("Owl").rect();
    harness.hover_at(egui::pos2(size.x / 2.0, size.y / 2.0));
    for _ in 0..12 {
        harness.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -200.0),
            modifiers: egui::Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
        });
        harness.step();
    }
    harness.run_ok();
    let owl_moved = harness.get_text_input("Owl").rect().top() - owl.top();
    let robot_moved = harness.get_text_input("Robot").rect().top() - robot.top();
    assert!(owl_moved < -100.0, "the panel scrolled {owl_moved}");
    assert!(
        (owl_moved - robot_moved).abs() < 0.5,
        "{owl_moved} {robot_moved}"
    );
}
