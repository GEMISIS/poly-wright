//! Layouts: the raw tree (split, tabs, grid, single) and what a panel does
//! with a component it cannot draw, a pack it cannot run and a layout it
//! cannot expand.

use egui::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;

use super::*;
use crate::tests::{Bench, FakeHost, panel_harness, view_of};

fn run(yaml: &str, width: f32) -> egui_kittest::Harness<'static, Bench> {
    panel_harness(
        view_of(yaml, None),
        FakeHost::brand(),
        egui::vec2(width, 900.0),
    )
}

fn cell(slot: &str, kind: &str, id: &str) -> String {
    format!(
        "  - slot: {slot}\n    component: view.item_card\n    bind: {{ item: \"{kind}/{id}\" }}\n"
    )
}

fn spec(layout: &str, slots: &[(&str, &str)]) -> String {
    let mut yaml = format!("panel_id: p\ntitle: P\nlayout: {layout}\ncomponents:\n");
    for (slot, id) in slots {
        yaml.push_str(&cell(slot, "brand_asset", id));
    }
    yaml
}

#[test]
fn the_columns_that_fit_never_exceed_what_was_asked_or_the_room() {
    assert_eq!(columns_that_fit(3, 1000.0, 10.0, 220.0), 3);
    assert_eq!(columns_that_fit(3, 500.0, 10.0, 220.0), 2);
    assert_eq!(columns_that_fit(3, 100.0, 10.0, 220.0), 1);
    assert_eq!(columns_that_fit(0, 1000.0, 10.0, 220.0), 1);
}

#[test]
fn a_horizontal_split_puts_its_halves_side_by_side_and_stacks_when_narrow() {
    let yaml = spec(
        "{ split: { direction: horizontal, ratio: 0.5, a: a, b: b } }",
        &[("a", "logo"), ("b", "icon")],
    );
    let wide = run(&yaml, 1000.0);
    let left = wide.get_by_label("Primary logo").rect();
    let right = wide.get_by_label("App icon").rect();
    assert!(right.left() > left.right() - 1.0);
    let narrow = run(&yaml, 400.0);
    let top = narrow.get_by_label("Primary logo").rect();
    let below = narrow.get_by_label("App icon").rect();
    assert!(below.top() > top.bottom() - 1.0);
}

#[test]
fn a_pane_short_of_comfortable_takes_it_from_the_other() {
    let none = [0.0, 0.0];
    // As asked, when both are comfortable.
    let (first, second) = pane_widths(1010.0, 10.0, 0.5, none);
    assert_eq!((first, second), (500.0, 500.0));
    // A narrow list is widened, the detail keeping as much.
    let (first, second) = pane_widths(810.0, 10.0, 0.2, none);
    assert_eq!(
        (first, second),
        (COMFORTABLE_PANE, 800.0 - COMFORTABLE_PANE)
    );
    let (first, second) = pane_widths(810.0, 10.0, 0.9, none);
    assert_eq!(
        (first, second),
        (800.0 - COMFORTABLE_PANE, COMFORTABLE_PANE)
    );
    // Too little room for both to be comfortable: halves.
    let (first, second) = pane_widths(410.0, 10.0, 0.2, none);
    assert_eq!((first, second), (200.0, 200.0));
}

#[test]
fn a_pane_that_needs_more_than_its_share_takes_it_from_the_other_s_slack() {
    // The first needs 400 of a 0.3 share (357): the second gives it.
    let (first, second) = pane_widths(1200.0, 10.0, 0.3, [400.0, 0.0]);
    assert_eq!((first, second), (400.0, 790.0));
    // The second needs 700 of its 833: the first gives it.
    let (first, second) = pane_widths(1200.0, 10.0, 0.3, [0.0, 900.0]);
    assert_eq!((first, second), (290.0, 900.0));
    // The other keeps its own need: the first gets what is over 500.
    let (first, second) = pane_widths(1200.0, 10.0, 0.3, [800.0, 500.0]);
    assert_eq!((first, second), (690.0, 500.0));
    // And never less than MIN_PANE.
    let (first, second) = pane_widths(1200.0, 10.0, 0.3, [2000.0, 0.0]);
    assert_eq!((first, second), (1190.0 - MIN_PANE, MIN_PANE));
    // Both need more than there is: each keeps its share.
    let (first, second) = pane_widths(700.0, 10.0, 0.3, [500.0, 500.0]);
    assert_eq!((first, second), pane_widths(700.0, 10.0, 0.3, [0.0, 0.0]));
    assert!(first >= MIN_PANE && second >= MIN_PANE);
}

/// A table of `columns` on the left of a 0.3 split, a card on the right.
fn table_beside_card(columns: &str) -> String {
    format!(
        "panel_id: p\ntitle: P\nlayout: {{ split: {{ direction: horizontal, ratio: 0.3, a: \
         list, b: card }} }}\ncomponents:\n  - slot: list\n    component: view.table\n    \
         bind: {{ items: [brand_asset] }}\n    props: {{ columns: [{columns}] }}\n{}",
        cell("card", "brand_asset", "logo")
    )
}

#[test]
fn a_table_s_pane_is_widened_to_show_every_column() {
    // Five columns need more than 0.3 of 1200; the card beside has slack.
    let harness = run(
        &table_beside_card("title, type, approved, priority, tags"),
        1200.0,
    );
    // The leftmost and rightmost of what is labelled so: the table's
    // header or cell on the left, the card's field on the right.
    let edges = |harness: &egui_kittest::Harness<'static, Bench>, label: &str| {
        let rects: Vec<egui::Rect> = harness
            .query_all_by_label(label)
            .map(|n| n.rect())
            .collect();
        assert!(!rects.is_empty(), "{label}");
        let left = rects
            .iter()
            .map(|r| r.right())
            .fold(f32::INFINITY, f32::min);
        let right = rects
            .iter()
            .map(|r| r.left())
            .fold(f32::NEG_INFINITY, f32::max);
        (left, right)
    };
    for header in ["Title", "Type", "Approved", "Priority", "Tags"] {
        edges(&harness, header);
    }
    let (table_right, _) = edges(&harness, "Tags");
    let (_, card_left) = edges(&harness, "Primary logo");
    assert!(
        card_left > table_right,
        "card at {card_left} beside the table ending {table_right}"
    );
    assert!(
        card_left > 1200.0 * 0.3 + 32.0,
        "the table's pane was widened past its share"
    );
    assert!(
        card_left < 1200.0 - MIN_PANE + 2.0 * 16.0,
        "the card kept its least"
    );
    // Two columns fit the share as it is: the ratio holds.
    let harness = run(&table_beside_card("title, type"), 1200.0);
    let (_, card_left) = edges(&harness, "Primary logo");
    assert!(card_left < 1200.0 * 0.3 + 60.0, "{card_left}");
}

/// A lone list on the left; three cards stacked on the right.
fn list_and_cards() -> String {
    let mut yaml = "panel_id: p\ntitle: P\nlayout: { split: { direction: horizontal, a: list, \
                    b: { split: { direction: vertical, a: one, b: { split: { direction: \
                    vertical, a: two, b: three } } } } } }\ncomponents:\n  - slot: list\n    \
                    component: view.table\n    bind: { items: [brand_asset] }\n    \
                    props: { columns: [title] }\n"
        .to_owned();
    for (slot, id) in [("one", "logo"), ("two", "icon"), ("three", "honolulu")] {
        yaml.push_str(&cell(slot, "brand_asset", id));
    }
    yaml
}

#[test]
fn side_by_side_panes_scroll_on_their_own_in_a_room_with_an_end() {
    let harness = panel_harness(
        view_of(&list_and_cards(), None),
        FakeHost::brand(),
        egui::vec2(1000.0, 300.0),
    );
    // The list fills its pane from the top, and the first card is in view
    // beside it; the cards past the room scroll inside their pane.
    let top = |label: &str| {
        harness
            .query_all_by_label(label)
            .map(|node| node.rect().top())
            .fold(f32::INFINITY, f32::min)
    };
    assert!(top("Title") < 150.0);
    assert!(top("Primary logo") < 150.0);
}

#[test]
fn in_a_short_room_side_by_side_panes_take_their_natural_height() {
    let harness = panel_harness(
        view_of(&list_and_cards(), None),
        FakeHost::brand(),
        egui::vec2(1000.0, 180.0),
    );
    assert!(harness.query_all_by_label("Primary logo").count() >= 1);
    assert!(harness.query_by_label("Title").is_some());
}

#[test]
fn a_vertical_split_stacks() {
    let yaml = spec(
        "{ split: { direction: vertical, ratio: 0.3, a: a, b: b } }",
        &[("a", "logo"), ("b", "icon")],
    );
    let harness = run(&yaml, 1000.0);
    let top = harness.get_by_label("Primary logo").rect();
    let below = harness.get_by_label("App icon").rect();
    assert!(below.top() > top.bottom() - 1.0);
}

#[test]
fn tabs_show_one_content_at_a_time_and_remember_which() {
    let yaml = spec(
        "{ tabs: [{ title: First, content: a }, { title: Second, content: b }] }",
        &[("a", "logo"), ("b", "icon")],
    );
    let mut harness = run(&yaml, 800.0);
    assert!(harness.query_by_label("Primary logo").is_some());
    assert!(harness.query_by_label("App icon").is_none());
    harness.get_by_label("Second").click();
    harness.run_ok();
    assert!(harness.query_by_label("App icon").is_some());
    assert!(harness.query_by_label("Primary logo").is_none());
    assert_eq!(
        harness.state().view.view_state().components[LAYOUT_STATE]["tabs"]["root"],
        json!(1)
    );
    // It comes back from saved state.
    let mut saved = harness.state().view.view_state().clone();
    saved
        .components
        .insert(LAYOUT_STATE.into(), json!({"tabs": {"root": 9}}));
    // Layout state with no tabs in it means the first tab.
    let mut other = panel_spec::slice::ViewState::default();
    other
        .components
        .insert(LAYOUT_STATE.into(), json!({"unrelated": 1}));
    let harness = panel_harness(
        view_of(&yaml, Some(other)),
        FakeHost::brand(),
        egui::vec2(800.0, 900.0),
    );
    assert!(harness.query_by_label("Primary logo").is_some());
    // A saved tab that is gone is clamped to the last.
    let harness = panel_harness(
        view_of(&yaml, Some(saved)),
        FakeHost::brand(),
        egui::vec2(800.0, 900.0),
    );
    assert!(harness.query_by_label("App icon").is_some());
}

#[test]
fn tabs_with_no_tabs_draw_nothing() {
    let yaml = spec("{ tabs: [] }", &[("a", "logo")]);
    let harness = run(&yaml, 800.0);
    assert!(harness.query_by_label("Primary logo").is_some());
}

#[test]
fn a_grid_drops_columns_when_the_room_is_short() {
    let yaml = spec(
        "{ grid: { rows: 2, cols: 2, cells: [a, b, c, d] } }",
        &[
            ("a", "logo"),
            ("b", "icon"),
            ("c", "honolulu"),
            ("d", "logo"),
        ],
    )
    .replace(
        "slot: d\n    component: view.item_card\n    bind: { item: \"brand_asset/logo\" }",
        "slot: d\n    component: view.item_card\n    bind: { item: \"brand_asset/icon\" }",
    );
    let wide = run(&yaml, 1000.0);
    let first = wide.get_by_label("Primary logo").rect();
    let second = wide.get_all_by_label("App icon").next().unwrap().rect();
    assert!(second.left() > first.right() - 1.0);
    assert!(
        wide.get_by_label("Honolulu shoreline reference")
            .rect()
            .top()
            > first.bottom() - 1.0
    );
    let narrow = run(&yaml, 300.0);
    let first = narrow.get_by_label("Primary logo").rect();
    let second = narrow.get_all_by_label("App icon").next().unwrap().rect();
    assert!(second.top() > first.bottom() - 1.0);
}

#[test]
fn several_components_in_one_slot_stack_and_a_component_in_no_slot_is_still_drawn() {
    let mut yaml = spec("a", &[("a", "logo"), ("a", "icon")]);
    yaml.push_str(&cell("nowhere", "brand_asset", "honolulu"));
    let harness = run(&yaml, 800.0);
    let one = harness.get_by_label("Primary logo").rect();
    let two = harness.get_by_label("App icon").rect();
    assert!(two.top() > one.bottom() - 1.0);
    assert!(
        harness
            .query_by_label("Honolulu shoreline reference")
            .is_some()
    );
}

#[test]
fn a_layout_that_cannot_be_expanded_says_why_and_the_components_still_show() {
    let yaml = spec("{ template: nonesuch, main: a }", &[("a", "logo")]);
    let harness = run(&yaml, 800.0);
    assert!(
        harness
            .query_by_label_contains("there is no layout template")
            .is_some()
    );
    assert!(harness.query_by_label("Primary logo").is_some());
}

#[test]
fn problems_with_a_component_and_its_packs_are_shown_inline() {
    let yaml = "panel_id: p
title: P
layout: { single: a }
bindings:
  loop_a: loop_b
  loop_b: loop_a
components:
  - slot: a
    component: view.tabel
  - slot: a
    component: view.item_card
    bind: nonesuch
  - slot: a
    component: view.item_card
    bind: loop_a
  - slot: a
    component: view.table
    bind: { items: [brand_asset] }
    controllers: [ctl.nonesuch, ctl.field_edit]
  - slot: a
    component: view.web
    props: { entry: page.html }
    controllers: [{ pack: ctl.web_bridge, emits: [SetField] }]
";
    let harness = run(yaml, 800.0);
    for text in [
        "UnknownComponent: there is no component \"view.tabel\"",
        "BindingUnresolvable: there is no named binding \"nonesuch\"",
        "BindingUnresolvable: named bindings point at each other in a loop",
        "UnknownPack: there is no pack \"ctl.nonesuch\"",
        "PackNotApplicable: ctl.field_edit does not apply to view.table",
        "UnknownPack: this build cannot run ctl.web_bridge yet",
    ] {
        assert!(harness.query_by_label(text).is_some(), "{text}");
    }
    // The table with the problem packs still draws.
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "Primary logo")
            .is_some()
    );
}

#[test]
fn a_template_that_was_never_expanded_says_so() {
    use panel_spec::spec::Layout;
    let template = Layout::Template {
        template: "editor".into(),
        slots: std::collections::BTreeMap::new(),
    };
    let view = view_of(&spec("a", &[("a", "logo")]), None);
    let theme = crate::theme::Theme::default();
    let harness = crate::tests::ui_harness(
        (view, FakeHost::brand(), FrameOutput::default()),
        egui::vec2(400.0, 300.0),
        move |ui, (view, host, out)| {
            view.layout(ui, host, &template, ("root", None), &theme, out);
        },
    );
    assert!(harness.query_by_label("Primary logo").is_none());
    assert!(
        harness
            .query_by_label(
                "LayoutSlotMismatch: the editor template here was not expanded, so it cannot be drawn"
            )
            .is_some()
    );
}

#[test]
fn a_template_inside_tabs_draws_its_components() {
    let yaml = spec(
        "{ tabs: [{ title: One, content: { template: editor, main: a, side: b } }] }",
        &[("a", "logo"), ("b", "icon")],
    );
    let harness = run(&yaml, 1000.0);
    assert!(harness.query_by_label("Primary logo").is_some());
    assert!(harness.query_by_label("App icon").is_some());
}

#[test]
fn a_named_binding_is_the_binding_it_names() {
    let yaml = "panel_id: p
title: P
layout: { single: a }
bindings:
  logo: { item: \"brand_asset/logo\" }
components:
  - slot: a
    component: view.item_card
    bind: logo
";
    let harness = run(yaml, 800.0);
    assert!(harness.query_by_label("Primary logo").is_some());
}

#[test]
fn a_collection_with_nothing_says_what_there_is_none_of() {
    let yaml = "panel_id: p
title: P
layout: { single: a }
components:
  - slot: a
    component: view.table
    bind: { items: [ghost_kind] }
  - slot: a
    component: view.table
    bind: { log: {} }
  - slot: a
    component: view.field_grid
    bind: { field: [\"brand_asset/logo\", /title] }
";
    let harness = run(yaml, 800.0);
    assert!(harness.query_by_label("No ghost kinds yet").is_some());
    assert!(
        harness
            .query_by_label("view.table cannot show log entries")
            .is_some()
    );
    assert!(
        harness
            .query_by_label("view.field_grid cannot show one field")
            .is_some()
    );
}

#[test]
fn a_header_component_and_a_pending_slice_are_drawn() {
    let yaml = "panel_id: p
title: P
layout: { single: a }
header:
  - component: view.agent_status
    bind: { item: \"agent/brand-asset-maker\" }
components:
  - slot: a
    component: view.table
    bind: { items: [brand_asset] }
";
    let mut host = FakeHost::brand();
    host.pending = true;
    let harness = panel_harness(view_of(yaml, None), host, egui::vec2(800.0, 600.0));
    assert!(harness.query_all_by_label("Working on it...").count() >= 2);
    let harness = run(yaml, 800.0);
    assert!(harness.query_by_label("Brand Asset Maker:").is_some());
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "App icon")
            .is_some()
    );
}

#[test]
fn a_component_in_slot_layout_or_an_odd_saved_state_never_breaks_the_tabs() {
    // A component whose slot is `layout` keeps its own state; the tabs
    // keep theirs apart, and clicking a tab doesn't panic.
    let yaml = spec(
        "{ tabs: [{ title: First, content: layout }, { title: Second, content: b }] }",
        &[("layout", "logo"), ("b", "icon")],
    );
    let mut saved = panel_spec::slice::ViewState::default();
    saved.components.insert("layout".into(), json!("a string"));
    let mut harness = panel_harness(
        view_of(&yaml, Some(saved)),
        FakeHost::brand(),
        egui::vec2(800.0, 900.0),
    );
    harness.get_by_label("Second").click();
    harness.run_ok();
    assert!(harness.query_by_label("App icon").is_some());
    let state = harness.state().view.view_state();
    assert_eq!(state.components[LAYOUT_STATE]["tabs"]["root"], json!(1));
    // Whatever odd shape the layout's own state was saved in is replaced.
    for odd in [json!("x"), json!([1]), json!({"tabs": 3}), json!(null)] {
        let mut slot = odd;
        set_tab(&mut slot, "root/a", 2);
        assert_eq!(slot, json!({"tabs": {"root/a": 2}}));
    }
    let mut slot = json!({"tabs": {"root": 1}, "other": true});
    set_tab(&mut slot, "root/b", 0);
    assert_eq!(
        slot,
        json!({"tabs": {"root": 1, "root/b": 0}, "other": true})
    );
}

/// Header buttons on the selections of two tabs' views and of a view
/// outside the layout, and one on none, with `layout`.
fn scoped(layout: &str) -> String {
    let button = |select: &str, label: &str| {
        format!(
            "  - controllers: [{{ pack: ctl.create, kind: brand_asset, {select}label: {label} }}]\n"
        )
    };
    let view = |slot: &str, selection: &str| {
        format!(
            "  - slot: {slot}\n    component: view.item_card\n    bind: {{ item: ${selection} }}\n"
        )
    };
    let mut yaml = format!("panel_id: p\ntitle: P\nlayout: {layout}\nselections:\n");
    for name in ["first", "second", "third"] {
        yaml.push_str(&format!(
            "  {name}: {{ kind: brand_asset, default: first }}\n"
        ));
    }
    yaml.push_str("header:\n");
    yaml.push_str(&button("select: first, ", "New first"));
    yaml.push_str(&button("select: second, ", "New second"));
    yaml.push_str(&button("select: third, ", "New third"));
    yaml.push_str(&button("", "New any"));
    yaml.push_str("components:\n");
    yaml.push_str(&cell("top", "brand_asset", "logo"));
    yaml.push_str(&view("a", "first"));
    yaml.push_str(&view("b", "second"));
    yaml.push_str(&view("elsewhere", "third"));
    yaml
}

/// The header buttons on screen.
fn header_buttons(harness: &egui_kittest::Harness<'static, Bench>) -> Vec<String> {
    ["New first", "New second", "New third", "New any"]
        .into_iter()
        .filter(|label| {
            harness
                .query_by_role_and_label(Role::Button, label)
                .is_some()
        })
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_header_button_on_what_only_a_tab_shows_shows_with_that_tab() {
    let layout = "{ split: { direction: vertical, a: { grid: { rows: 1, cols: 1, cells: [top] } }, \
                  b: { tabs: [{ title: First, content: a }, { title: Second, content: b }] } } }";
    let mut harness = run(&scoped(layout), 800.0);
    assert_eq!(
        header_buttons(&harness),
        ["New first", "New third", "New any"]
    );
    harness.get_by_label("Second").click();
    harness.run_ok();
    assert_eq!(
        header_buttons(&harness),
        ["New second", "New third", "New any"]
    );
    // A layout that does not expand shows them all.
    let harness = run(&scoped("{ template: nonesuch, main: a }"), 800.0);
    assert_eq!(header_buttons(&harness).len(), 4);
}

/// The ids of `entries`, in order.
fn ids(entries: Vec<Arc<Instance>>) -> Vec<String> {
    entries.iter().map(|instance| instance.id.clone()).collect()
}

#[test]
fn an_agent_s_status_is_drawn_with_its_buttons() {
    // Live run 7's Music & Sound Effects: the Sound Designer's status
    // showed on the Music tab, beside none of its buttons.
    let yaml = r#"
panel_id: audio
title: Audio
layout: { tabs: [{ title: Music, content: music }, { title: Effects, content: effects }] }
selections:
  track: { kind: brand_asset, default: first }
  sfx: { kind: brand_asset, default: first }
header:
  - component: view.agent_status
    bind: { item: agent/composer }
  - controllers: [{ pack: ctl.invoke, agent: composer, item: $track, slot: content, label: Compose, prompt: Go }]
  - component: view.agent_status
    bind: { item: agent/designer }
  - controllers: [{ pack: ctl.invoke, agent: designer, item: $sfx, slot: content, label: Design, prompt: Go }]
  - component: view.agent_status
    bind: { item: agent/helper }
  - component: view.agent_status
    bind: { item: $track }
components:
  - slot: music
    component: view.item_card
    bind: { item: $track }
  - slot: effects
    component: view.item_card
    bind: { item: $sfx }
"#;
    let mut harness = panel_harness(
        view_of(yaml, None),
        FakeHost::brand(),
        egui::vec2(800.0, 600.0),
    );
    let view = |harness: &egui_kittest::Harness<'static, Bench>, at: usize| {
        ids(harness.state().view.scoped_under("root", at))
    };
    let wide =
        |harness: &egui_kittest::Harness<'static, Bench>| ids(harness.state().view.header_now());
    // Above the tabs, on every tab: a status with no buttons, and one not
    // of an agent. Under the strip: the composer's status and button on
    // Music alone, the designer's on Effects alone.
    assert_eq!(wide(&harness), ["header[4]", "header[5]"]);
    assert_eq!(view(&harness, 0), ["header[0]", "header[1]"]);
    assert_eq!(view(&harness, 1), ["header[2]", "header[3]"]);
    assert!(harness.query_by_label("Compose").is_some());
    assert!(harness.query_by_label("Design").is_none());
    harness.get_by_label("Effects").click();
    harness.run_ok();
    assert_eq!(wide(&harness), ["header[4]", "header[5]"]);
    assert!(harness.query_by_label("Design").is_some());
    assert!(harness.query_by_label("Compose").is_none());
}

/// Outer tabs Music and Effects; Music holds inner tabs Tracks (a table
/// that fills `track`, with a card of it when `card`) and Notes; a button
/// on `track` in the header.
fn nested(card: bool) -> String {
    let (tracks, shown) = if card {
        (
            "{ split: { direction: vertical, a: list, b: card } }",
            "$track",
        )
    } else {
        ("list", "brand_asset/icon")
    };
    format!(
        r#"
panel_id: audio
title: Audio
layout:
  tabs:
    - title: Music
      content: {{ tabs: [{{ title: Tracks, content: {tracks} }}, {{ title: Notes, content: notes }}] }}
    - title: Effects
      content: effects
selections:
  track: {{ kind: brand_asset }}
header:
  - controllers: [{{ pack: ctl.invoke, agent: composer, item: $track, slot: content, label: Compose, prompt: Go }}]
components:
  - slot: list
    component: view.table
    bind: {{ items: [brand_asset] }}
    controllers: [{{ pack: ctl.select, into: track }}]
  - slot: card
    component: view.item_card
    bind: {{ item: {shown} }}
  - slot: notes
    component: view.item_card
    bind: {{ item: brand_asset/icon }}
  - slot: effects
    component: view.item_card
    bind: {{ item: brand_asset/logo }}
"#
    )
}

#[test]
fn an_entry_stays_under_the_strip_that_tells_its_tabs_apart() {
    // Only the Tracks tab shows the selection: the inner strip tells
    // Tracks from Notes, so the button is under it, on Tracks alone.
    let mut harness = run(&nested(false), 800.0);
    let compose = |harness: &egui_kittest::Harness<'static, Bench>| {
        harness
            .query_by_role_and_label(Role::Button, "Compose")
            .map(|button| button.rect())
    };
    let strip = harness.get_by_label("Tracks").rect();
    let outer = harness.get_by_label("Music").rect();
    let button = compose(&harness).expect("on Tracks");
    assert!(strip.top() > outer.bottom() && button.top() > strip.bottom());
    harness.get_by_label("Notes").click();
    harness.run_ok();
    assert_eq!(compose(&harness), None);
    harness.get_by_label("Effects").click();
    harness.run_ok();
    assert_eq!(compose(&harness), None);
}

#[test]
fn an_entry_stays_under_the_outer_strip_while_the_inner_tabs_that_all_show_it_change() {
    let mut harness = run(
        &nested(true).replace("content: notes", "content: card"),
        800.0,
    );
    let seen = |harness: &egui_kittest::Harness<'static, Bench>| {
        (
            harness
                .get_by_role_and_label(Role::Button, "Compose")
                .rect(),
            harness.get_by_label("Tracks").rect(),
            harness.get_by_label("Notes").rect(),
        )
    };
    let tracks = seen(&harness);
    // Under the outer strip, over the inner one.
    let outer = harness.get_by_label("Music").rect();
    assert!(tracks.0.top() > outer.bottom() && tracks.0.bottom() < tracks.1.top());
    harness.get_by_label("Notes").click();
    harness.run_ok();
    assert_eq!(seen(&harness), tracks, "the row or the inner strip moved");
    harness.get_by_label("Effects").click();
    harness.run_ok();
    assert!(harness.query_by_label("Compose").is_none());
}

#[test]
fn two_tab_rows_that_hold_the_selection_each_keep_their_own_copy() {
    let yaml = r#"
panel_id: audio
title: Audio
layout:
  split:
    direction: vertical
    a: { tabs: [{ title: One, content: list }, { title: Two, content: other }] }
    b: { tabs: [{ title: Three, content: other2 }, { title: Four, content: card }] }
selections:
  track: { kind: brand_asset }
header:
  - controllers: [{ pack: ctl.invoke, agent: composer, item: $track, slot: content, label: Compose, prompt: Go }]
components:
  - slot: list
    component: view.table
    bind: { items: [brand_asset] }
    controllers: [{ pack: ctl.select, into: track }]
  - slot: card
    component: view.item_card
    bind: { item: $track }
  - slot: other
    component: view.item_card
    bind: { item: brand_asset/icon }
  - slot: other2
    component: view.item_card
    bind: { item: brand_asset/logo }
"#;
    let mut harness = run(yaml, 800.0);
    let copies = |harness: &egui_kittest::Harness<'static, Bench>| {
        harness
            .query_all_by_role_and_label(Role::Button, "Compose")
            .map(|button| button.rect())
            .collect::<Vec<_>>()
    };
    // Tab One holds the table, tab Four the card: on One alone in the
    // upper row, and on Four alone in the lower one.
    assert_eq!(copies(&harness).len(), 1);
    harness.get_by_label("Four").click();
    harness.run_ok();
    let both = copies(&harness);
    assert_eq!(both.len(), 2);
    // Switching the lower row's tab leaves the upper copy where it was and
    // removes only the lower.
    harness.get_by_label("Three").click();
    harness.run_ok();
    assert_eq!(copies(&harness), [both[0]]);
    // And the other way round.
    harness.get_by_label("Four").click();
    harness.get_by_label("Two").click();
    harness.run_ok();
    assert_eq!(copies(&harness).len(), 1);
    assert!(copies(&harness)[0].top() > harness.get_by_label("Three").rect().bottom());
}

/// A tabs panel: a panel-wide status above the strip, and under it on
/// the Music tab alone a button working on `track`, which that tab's
/// table fills, `default` aside.
fn steady(default: &str) -> String {
    format!(
        r#"
panel_id: audio
title: Audio
layout: {{ tabs: [{{ title: Music, content: music }}, {{ title: Effects, content: effects }}] }}
selections:
  track: {{ kind: brand_asset{default} }}
header:
  - component: view.agent_status
    bind: {{ item: agent/helper }}
  - controllers: [{{ pack: ctl.invoke, agent: composer, item: $track, slot: content, label: Compose, prompt: Go }}]
components:
  - slot: music
    component: view.table
    bind: {{ items: [brand_asset] }}
    controllers: [{{ pack: ctl.select, into: track }}]
  - slot: effects
    component: view.item_card
    bind: {{ item: brand_asset/logo }}
"#
    )
}

#[test]
fn a_tab_scoped_entry_is_drawn_once_though_nested_views_show_it() {
    // The Music tab holds a split of a grid and tabs, and both of those
    // show $track, the tabs in one tab alone: the button is under the
    // outer strip, once.
    let yaml = r#"
panel_id: audio
title: Audio
layout:
  tabs:
    - title: Music
      content:
        split:
          direction: vertical
          a: { grid: { rows: 1, cols: 1, cells: [music] } }
          b: { split: { direction: vertical, a: { tabs: [{ title: Inner, content: inner }] }, b: { tabs: [] } } }
    - title: Effects
      content: effects
selections:
  track: { kind: brand_asset }
header:
  - controllers: [{ pack: ctl.invoke, agent: composer, item: $track, slot: content, label: Compose, prompt: Go }]
components:
  - slot: music
    component: view.table
    bind: { items: [brand_asset] }
    controllers: [{ pack: ctl.select, into: track }]
  - slot: inner
    component: view.item_card
    bind: { item: $track }
  - slot: effects
    component: view.item_card
    bind: { item: brand_asset/logo }
"#;
    let mut harness = run(yaml, 800.0);
    let compose = |harness: &egui_kittest::Harness<'static, Bench>| {
        harness
            .query_all_by_role_and_label(Role::Button, "Compose")
            .count()
    };
    assert_eq!(compose(&harness), 1);
    let strip = harness.get_by_label("Music").rect();
    let button = harness.get_by_role_and_label(Role::Button, "Compose");
    assert!(button.rect().top() > strip.bottom());
    harness.get_by_label("Effects").click();
    harness.run_ok();
    assert_eq!(compose(&harness), 0);
}

#[test]
fn copies_of_an_entry_under_panes_of_unequal_width_settle() {
    // The same button under a narrow and a wide tab row: each copy keeps
    // its own width, so a settled frame asks for no repaint.
    let yaml = r#"
panel_id: audio
title: Audio
layout:
  split:
    direction: horizontal
    ratio: 0.25
    a: { tabs: [{ title: One, content: list }] }
    b: { tabs: [{ title: Two, content: card }] }
selections:
  track: { kind: brand_asset }
header:
  - controllers: [{ pack: ctl.invoke, agent: composer, item: $track, slot: content, label: Compose, prompt: Go }]
  - component: view.item_card
    bind: { item: brand_asset/icon }
components:
  - slot: list
    component: view.table
    bind: { items: [brand_asset] }
    controllers: [{ pack: ctl.select, into: track }]
  - slot: card
    component: view.item_card
    bind: { item: $track }
"#;
    let mut harness = run(yaml, 900.0);
    harness.run();
    let copies = harness
        .query_all_by_role_and_label(Role::Button, "Compose")
        .count();
    assert_eq!(copies, 2);
}

#[test]
fn the_header_and_the_tab_strip_stay_put_on_every_tab() {
    for (default, picked) in [("", false), (", default: first", true)] {
        let mut harness = panel_harness(
            view_of(&steady(default), None),
            FakeHost::brand(),
            egui::vec2(800.0, 600.0),
        );
        let compose = |harness: &egui_kittest::Harness<'static, Bench>| {
            harness
                .query_by_role_and_label(Role::Button, "Compose")
                .map(|button| button.rect())
        };
        let seen = |harness: &egui_kittest::Harness<'static, Bench>| {
            (
                harness.get_by_label("Music").rect(),
                harness.get_by_label("Effects").rect(),
            )
        };
        let music = seen(&harness);
        // On its own tab the button is there, off until something is
        // picked, with what to pick beside it.
        let button = harness.get_by_role_and_label(Role::Button, "Compose");
        assert_eq!(button.accesskit_node().is_disabled(), !picked, "{default}");
        // Under the strip, not above it.
        assert!(button.rect().top() > music.0.bottom());
        assert_eq!(
            harness
                .query_by_label("Select a brand asset first")
                .is_some(),
            !picked
        );
        harness.get_by_label("Effects").click();
        harness.run_ok();
        // On the other tab it is not drawn, and the strip has not moved.
        assert_eq!(compose(&harness), None, "{default}");
        assert!(
            harness
                .query_by_label("Select a brand asset first")
                .is_none()
        );
        assert_eq!(seen(&harness), music, "the tab strip moved: {default}");
    }
}

#[test]
fn a_component_s_kind_is_what_its_binding_says_never_its_rows() {
    let yaml = "panel_id: p
title: P
layout: { grid: { rows: 1, cols: 19, cells: [a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p, q, r, s] } }
selections:
  asset: { kind: brand_asset, cardinality: one, default: first }
  lvl: { kind: level, cardinality: one, default: first }
  any: { cardinality: one, default: first }
components:
  - { slot: a, component: view.table, bind: { items: [file] } }
  - { slot: b, component: view.table, bind: { selection: asset } }
  - { slot: c, component: view.item_card, bind: { item: $asset } }
  - { slot: d, component: view.item_card, bind: { item: brand_asset/honolulu } }
  - { slot: e, component: view.item_card, bind: { item: $any } }
  - { slot: f, component: view.item_card, bind: { item: $nowhere } }
  - { slot: g, component: view.item_card, bind: { item: loose } }
  - { slot: h, component: view.log, bind: { log: {} } }
  - { slot: i, component: view.table, bind: { linked: [level/one, scripts] } }
  - { slot: j, component: view.table, bind: { linked: [level/one, tiles] } }
  - { slot: k, component: view.item_card, bind: { field: [level/one, /tiles] } }
  - { slot: l, component: view.table, bind: { linked: [level/one, notes] } }
  - { slot: m, component: view.table, bind: { linked: [level/one, blank] } }
  - { slot: n, component: view.table, bind: { linked: [ghost/x, tiles] } }
  - { slot: o, component: view.table, bind: { linked: [$any, tiles] } }
  - { slot: p, component: view.table, bind: { linked: [level/one, when] } }
  - { slot: q, component: view.item_card, bind: { item: $lvl.tiles } }
  - { slot: r, component: view.item_card, bind: { item: $asset.tiles } }
  - { slot: s, component: view.item_card, bind: { item: $nowhere.tiles } }
";
    let mut host = FakeHost::default();
    host.schemas.insert(
        "level".into(),
        json!({"type": "object", "properties": {
            "scripts": {"type": "array", "items": {"type": "string", "format": "ref:script"}},
            "tiles": {"type": "string", "format": "ref:tileset"},
            "notes": {"type": "string"},
            "blank": {"type": "string", "format": "ref:"},
            "when": {"type": "string", "format": "date"}
        }}),
    );
    let view = view_of(yaml, None);
    let kinds: Vec<Option<String>> = view
        .instances
        .iter()
        .map(|instance| view.bound_kind(instance, &host))
        .collect();
    let said = |kind: &str| Some(kind.to_owned());
    assert_eq!(
        kinds,
        [
            said("file"),
            said("brand_asset"),
            said("brand_asset"),
            said("brand_asset"),
            None,
            None,
            None,
            None,
            // Through a link, the kind its schema declares; else unknown.
            said("script"),
            said("tileset"),
            said("tileset"),
            None,
            None,
            None,
            None,
            None,
            // What the picked item links to: the kind its link declares,
            // unknown for a kind with no schema or no selection.
            said("tileset"),
            None,
            None
        ]
    );
}
