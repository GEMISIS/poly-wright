//! A list as an arrangement compiles it, used as a person uses one: a
//! click picks a row and the item beside it follows, a row drags into
//! another order when its kind keeps one, and a row's own menu duplicates
//! its item. The panel is compiled here, from the arrangement, so what is
//! tested is what a project gets.

use egui::Role;
use egui_kittest::kittest::Queryable;
use panel_spec::arrange::{self, ArrangeKind, ArrangeModel, Arrangement};
use panel_spec::piece::{DataType, Piece, PieceSource};
use panel_spec::slice::{CopyMap, Mutation};
use serde_json::{Map, json};

use super::*;

/// A kind of shots, each with a title, and a place among them when
/// `ordered`.
fn shots(ordered: bool) -> ArrangeModel {
    let field = |name: &str, data| Piece::new(name, data, PieceSource::Field);
    let mut pieces = vec![field("title", DataType::ShortText)];
    if ordered {
        pieces.push(field("order", DataType::Number { whole: true }));
    }
    ArrangeModel {
        kinds: vec![ArrangeKind {
            id: "shot".to_owned(),
            name: "Shot".to_owned(),
            pieces,
            ..ArrangeKind::default()
        }],
        ..ArrangeModel::default()
    }
}

/// Three shots, listed in their order.
fn host() -> FakeHost {
    let mut host = FakeHost::default();
    let schema = json!({"type": "object", "properties": {
        "title": {"type": "string"}, "order": {"type": "integer"}}});
    host.schemas.insert("shot".into(), schema);
    let titles = [("a", "Wide"), ("b", "Close"), ("c", "Over the shoulder")];
    for (place, (id, title)) in titles.into_iter().enumerate() {
        let one = item("shot", id, json!({"title": title, "order": place}));
        host.items.insert(one.key.clone(), one);
    }
    host
}

/// The shots' list beside the picked shot, shown `way`, as it compiles.
fn harness(model: &ArrangeModel, way: &str) -> Harness<'static, Bench> {
    let yaml =
        format!("{{id: shots, title: Shots, areas: [{{list: shot, as: {way}}}, {{item: shot}}]}}");
    let arrangement: Arrangement = panel_spec::yaml::from_yaml(&yaml).unwrap();
    let spec = arrange::compile(&arrangement, model).unwrap();
    let view = view_of(&panel_spec::to_canonical_yaml(&spec), None);
    panel_harness(view, host(), egui::vec2(1000.0, 700.0))
}

fn picked(harness: &Harness<'static, Bench>) -> Vec<String> {
    harness.state().view.view_state().selected("shot").to_vec()
}

/// What the frames so far submitted.
fn sent(harness: &mut Harness<'static, Bench>) -> Vec<Mutation> {
    let out = harness.state_mut().taken();
    out.submissions
        .into_iter()
        .flat_map(|submission| submission.mutations)
        .collect()
}

/// Drag the row or card `from` onto `to`.
fn drag_onto(harness: &mut Harness<'static, Bench>, from: &str, to: &str) {
    let at = |harness: &Harness<'static, Bench>, name: &str| {
        let row = harness.get_by_role_and_label(Role::Button, name);
        row.rect().center()
    };
    let (from, to) = (at(harness, from), at(harness, to));
    super::media_panels::drag(harness, from, to);
}

#[test]
fn a_click_on_a_row_picks_it_whether_or_not_rows_drag() {
    // Rows that drag still take a click: the drag starts only once the
    // pointer moves.
    for (ordered, way) in [(true, "table"), (false, "table"), (true, "gallery")] {
        let mut harness = harness(&shots(ordered), way);
        assert_eq!(picked(&harness), ["shot/a"], "{ordered} {way}");
        harness.get_by_role_and_label(Role::Button, "Close").click();
        harness.run_ok();
        assert_eq!(picked(&harness), ["shot/b"], "{ordered} {way}");
        // The item beside the list is the picked one.
        assert!(harness.text_input("Close").is_some(), "{ordered} {way}");
        // A pick is view state: nothing left the panel.
        assert_eq!(sent(&mut harness), [], "{ordered} {way}");
    }
}

#[test]
fn a_row_drags_into_another_order_only_when_its_kind_keeps_one() {
    for way in ["table", "gallery"] {
        let mut harness = harness(&shots(true), way);
        drag_onto(&mut harness, "Wide", "Over the shoulder");
        let moved = sent(&mut harness);
        // Every shot whose place changed is told its new one, as one batch.
        let place = |key: &str| {
            moved.iter().find_map(|mutation| match mutation {
                Mutation::SetField { item, path, value } if item == key && path == "/order" => {
                    value.as_i64()
                }
                _ => None,
            })
        };
        assert_eq!(place("shot/a"), Some(2), "{way}: {moved:?}");
        assert_eq!(place("shot/b"), Some(0), "{way}: {moved:?}");
        assert_eq!(place("shot/c"), Some(1), "{way}: {moved:?}");
        assert_eq!(moved.len(), 3, "{way}: {moved:?}");
        // The drag picked nothing: the selection is where it was.
        assert_eq!(picked(&harness), ["shot/a"], "{way}");
    }
    // A kind with no `order` has nothing to drag by: the same gesture
    // changes nothing.
    let mut harness = harness(&shots(false), "table");
    drag_onto(&mut harness, "Wide", "Over the shoulder");
    assert_eq!(sent(&mut harness), []);
}

#[test]
fn a_row_s_menu_duplicates_its_item_and_picks_the_copy() {
    for way in ["table", "gallery"] {
        let mut harness = harness(&shots(true), way);
        // No button stands for it: it is each row's own.
        assert!(harness.query_by_label("Duplicate").is_none(), "{way}");
        harness
            .get_by_role_and_label(Role::Button, "Close")
            .click_secondary();
        harness.run_ok();
        harness.get_by_label("Duplicate").click();
        harness.run_ok();
        assert_eq!(
            sent(&mut harness),
            [Mutation::CopyItem {
                from: "shot/b".into(),
                onto: None,
                kind: None,
                id: None,
                fields: None,
                parts: None,
                links: None,
                map: CopyMap::default(),
                set: Map::new(),
            }],
            "{way}"
        );
        // The menu is gone, and the copy is picked once the host made it.
        harness.run_ok();
        assert!(harness.query_by_label("Duplicate").is_none(), "{way}");
        let view = &mut harness.state_mut().view;
        assert!(view.item_created("shot", "shot/b-copy"));
        assert_eq!(view.view_state().selected("shot"), ["shot/b-copy"]);
    }
}
