use egui::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use panel_spec::EditPolicy;
use serde_json::json;

use super::*;
use crate::tests::{FakeHost, ViewBench, brand_collection, brand_item, item, view_harness};
use crate::view::{Reorder, ViewNeeds};

fn size() -> egui::Vec2 {
    egui::vec2(1000.0, 480.0)
}

/// A task `id` in `stage`, at `order`.
fn task(id: &str, title: &str, stage: Value, order: Value) -> SliceItem {
    item(
        "task",
        id,
        json!({"title": title, "stage": stage, "owner": "Ada", "order": order}),
    )
}

/// Five tasks: two to do, one doing, one in a stage the kind no longer
/// lists, one in none.
fn tasks() -> Vec<SliceItem> {
    vec![
        task("b", "Buy paint", json!("todo"), json!(2)),
        task("a", "Ask the client", json!("todo"), json!(1)),
        task("c", "Cut the trailer", json!("doing"), json!(null)),
        task("d", "Dust the set", json!("parked"), json!(1)),
        task("e", "Email the cast", json!(null), json!(1)),
    ]
}

/// A host that knows a task's stages.
fn host() -> FakeHost {
    let mut host = FakeHost::default();
    host.schemas.insert(
        "task".into(),
        json!({"type": "object", "properties": {
            "title": {"type": "string"},
            "stage": {"enum": ["todo", "doing", "done", null]},
            "owner": {"type": "string"},
            "order": {"type": "integer"}
        }}),
    );
    host
}

/// A board of the tasks by stage, its cards dragging.
fn bench() -> ViewBench {
    let mut bench = ViewBench::new(ModelSlice::Collection { items: tasks() })
        .props(json!({"by": "stage", "fields": ["owner", "nothing"], "order": "order"}));
    bench.host = host();
    bench.kind = Some("task".to_owned());
    bench.needs = ViewNeeds {
        edits: true,
        edit_fields: Some(vec!["stage".to_owned()]),
        ..ViewNeeds::default()
    };
    bench
}

/// Where the card called `name` is.
fn card_at(harness: &Harness<'static, ViewBench>, name: &str) -> egui::Pos2 {
    harness
        .get_by_role_and_label(Role::Button, name)
        .rect()
        .center()
}

/// Where the column called `name` is headed.
fn column_at(harness: &Harness<'static, ViewBench>, name: &str) -> egui::Pos2 {
    harness.get_by_label(name).rect().center() + egui::vec2(0.0, 60.0)
}

/// Drag the card `name` to `to` in steps, and let go there.
fn drag(harness: &mut Harness<'static, ViewBench>, name: &str, to: egui::Pos2) {
    let from = card_at(harness, name);
    harness.hover_at(from);
    harness.drag_at(from);
    harness.run_ok();
    for step in 1..=4 {
        harness.hover_at(from + (to - from) * (step as f32 / 4.0));
        harness.run_ok();
    }
    harness.drop_at(to);
    harness.run_ok();
}

/// Every edit the view reported.
fn edits(harness: &Harness<'static, ViewBench>) -> Vec<FieldEdit> {
    let responses = &harness.state().responses;
    responses.iter().flat_map(|r| r.edits.clone()).collect()
}

#[test]
fn columns_are_the_listed_values_then_any_other_then_none() {
    let listed = listed(host().schemas.get("task"), "stage");
    assert_eq!(listed, [json!("todo"), json!("doing"), json!("done")]);
    assert_eq!(super::listed(None, "stage"), Vec::<Value>::new());
    assert_eq!(
        super::listed(
            Some(&json!({"properties": {"stage": {"type": "string"}}})),
            "stage"
        ),
        Vec::<Value>::new()
    );
    let tasks = tasks();
    let columns = columns(&tasks, "stage", &listed, Some("order"));
    let said: Vec<(&str, &[usize])> = columns
        .iter()
        .map(|column| (column.label.as_str(), column.cards.as_slice()))
        .collect();
    // To do in its order; an item with no place comes last in its column.
    assert_eq!(
        said,
        [
            ("todo", &[1, 0][..]),
            ("doing", &[2]),
            ("done", &[]),
            ("parked", &[3]),
            (NONE, &[4])
        ]
    );
    assert_eq!(columns[0].value, Some(json!("todo")));
    assert_eq!(columns[4].value, None);
    // With no order, as the items come; with every item placed, no None.
    let placed = &tasks[..4];
    let columns = super::columns(placed, "stage", &listed, None);
    assert_eq!(columns[0].cards, [0, 1]);
    assert_eq!(columns.len(), 4);
    // Items with no place keep the order they came in, after the placed.
    let mut loose = tasks.clone();
    loose[0].fields.remove("order");
    loose[1].fields.remove("order");
    loose.push(task("f", "Fix the door", json!("todo"), json!(7)));
    let columns = super::columns(&loose, "stage", &listed, Some("order"));
    assert_eq!(columns[0].cards, [5, 0, 1]);
}

#[test]
fn columns_share_the_room_within_their_least_and_most() {
    assert_eq!(column_width(616.0, 8.0, 3), 200.0);
    assert_eq!(column_width(300.0, 8.0, 3), MIN_COLUMN);
    assert_eq!(column_width(2000.0, 8.0, 2), MAX_COLUMN);
    assert_eq!(column_width(250.0, 8.0, 0), 250.0);
}

#[test]
fn a_card_s_lines_are_the_fields_it_holds() {
    let one = task("a", "Ask", json!("todo"), json!(1));
    let fields = ["owner".to_owned(), "missing".to_owned(), "order".to_owned()];
    assert_eq!(card_lines(&one, &fields), ["Owner: Ada", "Order: 1"]);
    assert!(card_lines(&one, &[]).is_empty());
}

#[test]
fn a_board_shows_every_column_and_each_item_s_card_in_its_own() {
    let harness = view_harness(Board, bench(), size());
    for column in ["todo", "doing", "done", "parked", NONE] {
        assert!(harness.query_by_label(column).is_some(), "{column}");
    }
    // The column nothing is in says so.
    assert_eq!(harness.query_all_by_label(EMPTY_COLUMN).count(), 1);
    // To do's cards in their order, each under its column.
    let ask = card_at(&harness, "Ask the client");
    let buy = card_at(&harness, "Buy paint");
    let cut = card_at(&harness, "Cut the trailer");
    assert!(ask.y < buy.y && (ask.x - buy.x).abs() < 1.0);
    assert!(cut.x > ask.x + MIN_COLUMN / 2.0);
    // A card says the fields it holds.
    assert_eq!(harness.query_all_by_label("Owner: Ada").count(), 5);
    assert!(harness.query_by_label_contains("Nothing:").is_none());
}

#[test]
fn a_click_on_a_card_is_reported_and_the_selected_card_says_so() {
    let mut bench = bench();
    bench.selected = vec!["task/c".to_owned()];
    let mut harness = view_harness(Board, bench, size());
    let toggled = |harness: &Harness<'static, ViewBench>, name: &str| {
        let card = harness.get_by_role_and_label(Role::Button, name);
        card.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
    };
    assert!(toggled(&harness, "Cut the trailer"));
    assert!(!toggled(&harness, "Buy paint"));
    harness
        .get_by_role_and_label(Role::Button, "Buy paint")
        .click();
    harness.run_ok();
    let responses = &harness.state().responses;
    assert!(
        responses
            .iter()
            .any(|r| r.clicked.as_deref() == Some("task/b"))
    );
    assert!(
        responses
            .iter()
            .any(|r| r.hovered.as_deref() == Some("task/b"))
    );
    assert!(edits(&harness).is_empty());
}

#[test]
fn dragging_a_card_to_another_column_sets_the_field_to_that_column_s_value() {
    let mut harness = view_harness(Board, bench(), size());
    let to = column_at(&harness, "done");
    let from = card_at(&harness, "Buy paint");
    harness.hover_at(from);
    harness.drag_at(from);
    harness.run_ok();
    harness.hover_at(to);
    harness.run_ok();
    // Lifted: the view keeps which card, until it is let go.
    assert_eq!(harness.state().state, json!({"drag": "task/b"}));
    assert!(edits(&harness).is_empty());
    harness.drop_at(to);
    harness.run_ok();
    assert_eq!(
        edits(&harness),
        [FieldEdit {
            item: "task/b".to_owned(),
            path: "/stage".to_owned(),
            value: json!("done"),
        }]
    );
    assert_eq!(harness.state().state, Value::Null);
    // A value the kind doesn't list is still a column to drop into.
    let mut harness = view_harness(Board, bench(), size());
    let to = column_at(&harness, "parked");
    drag(&mut harness, "Cut the trailer", to);
    assert_eq!(edits(&harness)[0].value, json!("parked"));
    // A card with no value yet is given one.
    let mut harness = view_harness(Board, bench(), size());
    let to = column_at(&harness, "doing");
    drag(&mut harness, "Email the cast", to);
    assert_eq!(edits(&harness)[0].item, "task/e");
}

#[test]
fn a_drop_on_its_own_column_on_none_or_on_nothing_changes_nothing() {
    for to in ["todo", NONE] {
        let mut harness = view_harness(Board, bench(), size());
        let to = column_at(&harness, to);
        drag(&mut harness, "Buy paint", to);
        assert!(edits(&harness).is_empty());
        assert_eq!(harness.state().state, Value::Null);
    }
    let mut harness = view_harness(Board, bench(), size());
    drag(&mut harness, "Buy paint", egui::pos2(300.0, 470.0));
    assert!(edits(&harness).is_empty());
    assert_eq!(harness.state().state, Value::Null);
}

#[test]
fn a_card_drags_only_when_its_item_s_field_may_be_edited() {
    let unmoved = |change: &dyn Fn(&mut ViewBench)| {
        let mut bench = bench();
        change(&mut bench);
        let mut harness = view_harness(Board, bench, size());
        let to = column_at(&harness, "done");
        drag(&mut harness, "Buy paint", to);
        assert!(edits(&harness).is_empty());
        assert_eq!(harness.state().state, Value::Null);
    };
    // No pack that edits; one that edits other fields; an item that takes
    // no edit; a field held shut.
    unmoved(&|bench| bench.needs = ViewNeeds::default());
    unmoved(&|bench| bench.needs.edit_fields = Some(vec!["title".to_owned()]));
    let of = |bench: &mut ViewBench, change: &dyn Fn(&mut SliceItem)| {
        if let ModelSlice::Collection { items } = &mut bench.slice {
            change(&mut items[0]);
        }
    };
    unmoved(&|bench| of(bench, &|item| item.policy = EditPolicy::Locked));
    unmoved(&|bench| {
        of(bench, &|item| {
            item.locked.insert("stage".to_owned(), "Bound".to_owned());
        });
    });
    // A pack that edits every field moves it.
    let mut bench = bench();
    bench.needs.edit_fields = None;
    let mut harness = view_harness(Board, bench, size());
    let to = column_at(&harness, "done");
    drag(&mut harness, "Buy paint", to);
    assert_eq!(edits(&harness).len(), 1);
}

#[test]
fn a_card_is_called_by_its_caption_and_says_when_work_is_going_on_it() {
    let mut bench = ViewBench::new(brand_collection()).props(json!({
        "by": "type", "caption": "rights_notes"
    }));
    let logo = bench.host.items.get_mut("brand_asset/logo").unwrap();
    logo.fields.insert("rights_notes".into(), json!(" "));
    bench.slice = ModelSlice::Collection {
        items: bench.host.items.values().cloned().collect(),
    };
    bench.host.actions = vec![panel_spec::Action {
        key: panel_spec::ActionKey::agent("maker", vec!["brand_asset/icon".to_owned()], None),
        state: panel_spec::ActionState::Running,
        title: String::new(),
        since_ms: 0,
        said: String::new(),
        output: String::new(),
        step: None,
    }];
    bench.fill = true;
    let harness = view_harness(Board, bench, size());
    // Its kind's values, as the first item's kind lists them; the agent,
    // of another kind and with no type, sits under None.
    for column in ["logo", "photo", "icon", NONE] {
        assert!(harness.query_by_label(column).is_some(), "{column}");
    }
    let named = |name: &str| {
        harness
            .query_by_role_and_label(Role::Button, name)
            .is_some()
    };
    assert!(named("Licensed for 2026"));
    // A blank caption falls back to the item's title.
    assert!(named("Primary logo"));
    assert!(named(&format!("Ours ({RUNNING_BADGE})")));
}

#[test]
fn a_board_with_nothing_to_show_says_so() {
    let empty = ViewBench::new(ModelSlice::Collection { items: Vec::new() });
    let harness = view_harness(Board, empty, size());
    assert!(harness.query_by_label("Nothing here").is_some());
    let harness = view_harness(Board, ViewBench::new(brand_item("logo")), size());
    assert!(harness.query_by_label_contains("view.board").is_some());
    let pending = ViewBench::new(ModelSlice::Pending);
    let harness = view_harness(Board, pending, size());
    assert!(harness.query_by_label(crate::states::PENDING).is_some());
    // Told no field, every card is under None.
    let harness = view_harness(Board, ViewBench::new(brand_collection()), size());
    assert!(harness.query_by_label(NONE).is_some());
    assert_eq!(Board.id(), "view.board");
}

/// Every reorder the view reported.
fn reorders(harness: &Harness<'static, ViewBench>) -> Vec<Reorder> {
    let responses = &harness.state().responses;
    responses.iter().filter_map(|r| r.reorder.clone()).collect()
}

#[test]
fn a_card_dropped_on_another_of_its_column_takes_its_place_when_the_kind_keeps_an_order() {
    let ordered = || {
        let mut bench = bench();
        bench.needs.reorder = true;
        bench
    };
    // Buy paint, second of its column, onto the first: the first's place
    // among the items, and no change of stage.
    let mut harness = view_harness(Board, ordered(), size());
    let to = card_at(&harness, "Ask the client");
    drag(&mut harness, "Buy paint", to);
    assert_eq!(
        reorders(&harness),
        [Reorder {
            key: "task/b".to_owned(),
            to: 1,
        }]
    );
    assert!(edits(&harness).is_empty());
    assert_eq!(harness.state().state, Value::Null);
    // Onto a card of another column it changes column and keeps its place.
    let mut harness = view_harness(Board, ordered(), size());
    let to = card_at(&harness, "Cut the trailer");
    drag(&mut harness, "Buy paint", to);
    assert!(reorders(&harness).is_empty());
    assert_eq!(edits(&harness)[0].value, json!("doing"));
    // Onto its own column where no card is, nothing.
    let mut harness = view_harness(Board, ordered(), size());
    let to = column_at(&harness, "todo") + egui::vec2(0.0, 300.0);
    drag(&mut harness, "Buy paint", to);
    assert!(reorders(&harness).is_empty() && edits(&harness).is_empty());
    // With no pack that arranges, a drop on a card of its column is none.
    let mut harness = view_harness(Board, bench(), size());
    let to = card_at(&harness, "Ask the client");
    drag(&mut harness, "Buy paint", to);
    assert!(reorders(&harness).is_empty() && edits(&harness).is_empty());
}

#[test]
fn a_card_that_only_arranges_changes_no_column_and_a_refused_one_stays_put() {
    // Arranging, with nothing that edits the stage: it reorders, and a
    // drop on another column changes nothing.
    let arranging = || {
        let mut bench = bench();
        bench.needs = ViewNeeds {
            reorder: true,
            ..ViewNeeds::default()
        };
        bench
    };
    let mut harness = view_harness(Board, arranging(), size());
    let to = card_at(&harness, "Ask the client");
    drag(&mut harness, "Buy paint", to);
    assert_eq!(reorders(&harness).len(), 1);
    let mut harness = view_harness(Board, arranging(), size());
    let to = column_at(&harness, "done");
    drag(&mut harness, "Buy paint", to);
    assert!(reorders(&harness).is_empty() && edits(&harness).is_empty());
    // An item that takes no edit doesn't drag at all.
    let mut refused = arranging();
    if let ModelSlice::Collection { items } = &mut refused.slice {
        items[0].policy = EditPolicy::Locked;
    }
    let mut harness = view_harness(Board, refused, size());
    let to = card_at(&harness, "Ask the client");
    drag(&mut harness, "Buy paint", to);
    assert!(reorders(&harness).is_empty());
    assert_eq!(harness.state().state, Value::Null);
}
