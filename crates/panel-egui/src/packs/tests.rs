//! The packs, through a panel: each spec is small, the host is the fake.

use egui::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use panel_spec::EditPolicy;
use panel_spec::slice::{Mutation, Region, ViewState};
use panel_spec::spec::{Cardinality, SelectionDecl};
use serde_json::json;

use super::*;
use crate::pack::PackCx;
use crate::tests::{Bench, FakeHost, Inputs, item, panel_harness, view_of};

fn size() -> egui::Vec2 {
    egui::vec2(900.0, 700.0)
}

fn host_with_extras() -> FakeHost {
    let mut host = FakeHost::brand();
    let mut one = item("level", "one", json!({"title": "Level One"}));
    one.refs.insert("next".into(), vec!["level/two".into()]);
    let two = item("level", "two", json!({"title": "Level Two"}));
    let command = item(
        "command",
        "test",
        json!({"title": "Run the tests", "argv": ["cargo", "test"]}),
    );
    for one in [one, two, command] {
        host.items.insert(one.key.clone(), one);
    }
    host
}

fn run(
    yaml: &str,
    host: FakeHost,
    saved: Option<ViewState>,
) -> egui_kittest::Harness<'static, Bench> {
    panel_harness(view_of(yaml, saved), host, size())
}

fn row(harness: &egui_kittest::Harness<'static, Bench>, title: &str) {
    harness.get_by_role_and_label(Role::Button, title).click();
}

const MANY: &str = r#"
panel_id: pick
title: Pick
layout: { single: list }
selections:
  chosen: { kind: brand_asset, cardinality: many }
components:
  - slot: list
    component: view.table
    bind: { items: [brand_asset] }
    props: { columns: [title] }
    controllers: [{ pack: ctl.select, into: chosen }]
"#;

#[test]
fn many_selections_flip_one_item_each_click() {
    let mut harness = run(MANY, FakeHost::brand(), None);
    let chosen = |harness: &egui_kittest::Harness<'static, Bench>| {
        harness
            .state()
            .view
            .view_state()
            .selected("chosen")
            .to_vec()
    };
    row(&harness, "App icon");
    harness.run_ok();
    row(&harness, "Primary logo");
    harness.run_ok();
    assert_eq!(chosen(&harness), ["brand_asset/icon", "brand_asset/logo"]);
    row(&harness, "App icon");
    harness.run_ok();
    assert_eq!(chosen(&harness), ["brand_asset/logo"]);
    row(&harness, "Primary logo");
    harness.run_ok();
    assert!(chosen(&harness).is_empty());
}

const ONE: &str = r#"
panel_id: pick
title: Pick
layout: { single: list }
selections:
  chosen: { kind: brand_asset }
components:
  - slot: list
    component: view.table
    bind: { items: [brand_asset] }
    props: { columns: [title] }
    controllers: [{ pack: ctl.select, into: chosen }]
"#;

#[test]
fn a_select_without_a_target_selection_does_nothing() {
    let yaml = ONE.replace("{ pack: ctl.select, into: chosen }", "ctl.select");
    let mut harness = run(&yaml, FakeHost::brand(), None);
    row(&harness, "App icon");
    harness.run_ok();
    assert!(harness.state().view.view_state().selections.is_empty());
    assert!(harness.state_mut().taken().errors.is_empty());
}

#[test]
fn a_write_to_an_undeclared_selection_is_dropped_and_reported() {
    let yaml = ONE.replace("into: chosen }", "into: chosn }");
    let mut harness = run(&yaml, FakeHost::brand(), None);
    row(&harness, "App icon");
    harness.run_ok();
    let out = harness.state_mut().taken();
    assert!(out.selections_changed.is_empty());
    let error = &out.errors[0];
    assert_eq!(error.code, panel_spec::ErrorCode::UnknownSelection);
    assert_eq!(error.suggestions, ["chosen"]);
}

const GRAPH: &str = r#"
panel_id: map
title: Map
layout: { single: g }
selections:
  node: { kind: level }
components:
  - slot: g
    component: view.graph
    bind: { items: [level] }
    controllers: [{ pack: ctl.navigate, into: node }]
"#;

#[test]
fn navigate_pans_zooms_and_picks_into_a_selection() {
    let mut harness = run(GRAPH, host_with_extras(), None);
    let center = harness
        .get_by_role_and_label(Role::Button, "Level One")
        .rect()
        .center();
    harness.hover_at(center);
    harness.run_ok();
    for _ in 0..2 {
        harness.event(egui::Event::Zoom(2.0));
        harness.run_ok();
    }
    let zoom = harness.state().view.view_state().components["g"]["zoom"]
        .as_f64()
        .unwrap();
    assert!(zoom > 1.0);
    // Zoomed in, the graph is more than the canvas shows: a drag moves it.
    let center = harness
        .get_by_role_and_label(Role::Button, "Level One")
        .rect()
        .center();
    harness.hover_at(center);
    harness.drag_at(center);
    harness.run_ok();
    for step in [(-30.0, -10.0), (-60.0, -20.0)] {
        harness.hover_at(center + egui::vec2(step.0, step.1));
        harness.run_ok();
    }
    harness.drop_at(center + egui::vec2(-60.0, -20.0));
    harness.run_ok();
    let here = &harness.state().view.view_state().components["g"];
    assert!(here["pan"][0].as_f64().unwrap() < 0.0, "{here}");
    // A click on a node picks it.
    harness
        .get_by_role_and_label(Role::Button, "Level Two")
        .click();
    harness.run_ok();
    assert_eq!(
        harness.state().view.view_state().selected("node"),
        ["level/two"]
    );
}

#[test]
fn fit_puts_the_view_back() {
    let theme = crate::theme::Theme::default();
    let host = FakeHost::default();
    let decls = std::collections::BTreeMap::new();
    let attached = panel_spec::PackRef::new("ctl.navigate");
    let cx = crate::tests::pack_cx(&theme, &host, &attached, &decls, None);
    let mut state = ViewState::default();
    state
        .components
        .insert("main".into(), json!({"pan": [5.0, 5.0], "zoom": 2.0}));
    let fit = crate::view::ViewResponse {
        fit: true,
        ..Default::default()
    };
    Navigate.handle_input(
        &cx,
        &mut state,
        &panel_spec::slice::ModelSlice::Pending,
        &fit,
    );
    assert_eq!(
        state.components["main"],
        json!({"pan": [0.0, 0.0], "zoom": 1.0})
    );
    // A view with no state yet gets one.
    let mut fresh = ViewState::default();
    Navigate.handle_input(
        &cx,
        &mut fresh,
        &panel_spec::slice::ModelSlice::Pending,
        &fit,
    );
    assert_eq!(fresh.components["main"]["zoom"], json!(1.0));
}

#[test]
fn an_exact_view_is_kept_as_asked_and_a_drag_keeps_a_small_zoom() {
    let theme = crate::theme::Theme::default();
    let host = FakeHost::default();
    let decls = std::collections::BTreeMap::new();
    let attached = panel_spec::PackRef::new("ctl.navigate");
    let cx = crate::tests::pack_cx(&theme, &host, &attached, &decls, None);
    let mut state = ViewState::default();
    let handle = |state: &mut ViewState, response: crate::view::ViewResponse| {
        Navigate.handle_input(
            &cx,
            state,
            &panel_spec::slice::ModelSlice::Pending,
            &response,
        );
    };
    // A whole chart shown far under the least zoom a factor keeps.
    let all = crate::view::ViewResponse {
        view: Some(([0.0, 0.0], 0.05)),
        ..Default::default()
    };
    handle(&mut state, all);
    assert_eq!(
        state.components["main"],
        json!({"pan": [0.0, 0.0], "zoom": 0.05_f32})
    );
    // Dragged from there, it keeps that zoom.
    let drag = crate::view::ViewResponse {
        pan: Some([-10.0, 0.0]),
        ..Default::default()
    };
    handle(&mut state, drag);
    assert_eq!(
        state.components["main"],
        json!({"pan": [-10.0, 0.0], "zoom": 0.05_f32})
    );
}

#[test]
fn navigate_without_into_only_moves_the_view() {
    let yaml = GRAPH.replace("{ pack: ctl.navigate, into: node }", "ctl.navigate");
    let mut harness = run(&yaml, host_with_extras(), None);
    harness
        .get_by_role_and_label(Role::Button, "Level Two")
        .click();
    harness.run_ok();
    assert!(harness.state().view.view_state().selections.is_empty());
}

const ANNOTATE: &str = r#"
panel_id: notes
title: Notes
layout: { single: card }
selections:
  asset: { kind: brand_asset, default: first }
  region: { of: card, shape: rect }
components:
  - slot: card
    component: view.item_card
    bind: { item: $asset }
    controllers: [ctl.annotate]
"#;

fn rect_region() -> Region {
    Region::Rect {
        x: 1.0,
        y: 2.0,
        w: 3.0,
        h: 4.0,
    }
}

fn with_asset() -> ViewState {
    let mut saved = ViewState::default();
    saved.select("asset", vec!["brand_asset/logo".into()]);
    saved
}

fn with_region() -> ViewState {
    let mut saved = ViewState::default();
    saved.select("asset", vec!["brand_asset/logo".into()]);
    saved.selections.insert(
        "region".into(),
        panel_spec::slice::SelectionValue::Region(rect_region()),
    );
    saved
}

#[test]
fn annotate_leaves_a_note_on_the_item_and_its_region() {
    let mut harness = run(ANNOTATE, FakeHost::brand(), Some(with_region()));
    // Nothing to send until something is typed.
    assert!(
        harness
            .get_by_label(ADD_NOTE_LABEL)
            .accesskit_node()
            .is_disabled()
    );
    harness.get_by_label(NOTE_LABEL).focus();
    harness.run_ok();
    harness.get_by_label(NOTE_LABEL).type_text("  too blue ");
    harness.run_ok();
    harness.get_by_label(ADD_NOTE_LABEL).click();
    harness.run_ok();
    let out = harness.state_mut().taken();
    assert_eq!(out.submissions[0].pack, "ctl.annotate");
    assert_eq!(
        out.submissions[0].mutations,
        [Mutation::Annotate {
            item: "brand_asset/logo".into(),
            note: "too blue".into(),
            region: Some(rect_region()),
        }]
    );
    // The box is empty again.
    assert!(
        harness
            .get_by_label(ADD_NOTE_LABEL)
            .accesskit_node()
            .is_disabled()
    );
}

const NOTE_LABEL: &str = "Add a note";
const ADD_NOTE_LABEL: &str = "Add note";

#[test]
fn annotate_without_a_region_notes_the_whole_item_and_needs_an_item() {
    let mut harness = run(ANNOTATE, FakeHost::brand(), Some(with_asset()));
    harness.get_by_label(NOTE_LABEL).focus();
    harness.run_ok();
    harness.get_by_label(NOTE_LABEL).type_text("fine");
    harness.run_ok();
    harness.get_by_label(ADD_NOTE_LABEL).click();
    harness.run_ok();
    let out = harness.state_mut().taken();
    assert!(matches!(
        &out.submissions[0].mutations[0],
        Mutation::Annotate { region: None, .. }
    ));
    // An empty slice has nowhere to put a note.
    let mut empty = FakeHost::brand();
    empty
        .items
        .retain(|key, _| !key.starts_with("brand_asset/"));
    let harness = run(ANNOTATE, empty, Some(with_asset()));
    assert!(harness.query_by_label(NOTE_LABEL).is_none());
}

#[test]
fn a_locked_item_can_still_be_annotated() {
    let mut host = FakeHost::brand();
    for one in host.items.values_mut() {
        one.policy = EditPolicy::Locked;
    }
    let harness = run(ANNOTATE, host, Some(with_asset()));
    assert!(harness.query_by_label(NOTE_LABEL).is_some());
}

const INVOKE: &str = r#"
panel_id: ask
title: Ask
layout: { single: card }
selections:
  asset: { kind: brand_asset, default: first }
  region: { of: card, shape: rect }
components:
  - slot: card
    component: view.item_card
    bind: { item: $asset }
    controllers: [{ pack: ctl.invoke, agent: maker, slice: $region, label: "Make it", halo: 0.25, prompt: "Redo it" }]
"#;

#[test]
fn invoke_sends_the_region_and_halo_and_its_preset_prompt_in_one_click() {
    let mut harness = run(INVOKE, FakeHost::brand(), Some(with_region()));
    harness.get_by_label("Make it").click();
    harness.run_ok();
    let out = harness.state_mut().taken();
    assert_eq!(out.invokes.len(), 1);
    let asked = &out.invokes[0];
    assert_eq!(asked.agent, "maker");
    assert_eq!(asked.prompt, "Redo it");
    // On a card bound to one item, the button is about that item.
    assert!(asked.only);
    assert_eq!(asked.items, ["brand_asset/logo"]);
    assert_eq!(asked.region, Some(rect_region()));
    assert_eq!(asked.halo, Some(0.25));
    assert!(out.submissions.is_empty());
}

#[test]
fn invoke_says_why_it_is_off() {
    // No agent named.
    let yaml = INVOKE.replace("agent: maker, ", "");
    let harness = run(&yaml, FakeHost::brand(), None);
    assert!(
        harness
            .query_by_label("This button names no agent")
            .is_some()
    );
}

#[test]
fn an_invoke_on_a_view_of_an_empty_selection_is_off_until_one_is_picked() {
    // Live run 6's "Design sound effect" in the sound's view stayed on
    // with no sound picked, and asked with no item.
    let mut empty = FakeHost::brand();
    empty
        .items
        .retain(|key, _| !key.starts_with("brand_asset/"));
    let mut harness = run(INVOKE, empty, None);
    assert!(
        harness
            .get_by_label("Make it")
            .accesskit_node()
            .is_disabled()
    );
    assert!(
        harness
            .query_by_label("Select a brand asset first")
            .is_some()
    );
    harness.get_by_label("Make it").click();
    harness.run_ok();
    assert!(harness.state_mut().taken().invokes.is_empty());
}

const HEADER_INVOKE: &str = r#"
panel_id: ask
title: Ask
layout: { single: list }
selections:
  asset: { kind: brand_asset, default: first }
header:
  - controllers: [{ pack: ctl.invoke, agent: maker, slice: $asset, label: "Make it", prompt: "Go" }]
components:
  - slot: list
    component: view.table
    bind: { items: [brand_asset] }
    props: { columns: [title] }
    controllers: [{ pack: ctl.select, into: asset }]
"#;

#[test]
fn an_invoke_whose_slice_selection_is_its_bound_item_asks_about_it_once() {
    let yaml = INVOKE.replace("slice: $region", "slice: $asset");
    let mut harness = run(&yaml, FakeHost::brand(), Some(with_region()));
    harness.get_by_label("Make it").click();
    harness.run_ok();
    let out = harness.state_mut().taken();
    assert_eq!(out.invokes[0].items, ["brand_asset/logo"]);
}

#[test]
fn an_invoke_on_a_list_asks_about_its_items_and_its_selection_once_each() {
    // On a list, the button isn't about one item: it asks about the
    // list's items, the picked one among them only once.
    let yaml = HEADER_INVOKE
        .replace(
            "  - controllers: [{ pack: ctl.invoke, agent: maker, slice: $asset, label: \"Make it\", prompt: \"Go\" }]\n",
            "  - component: view.agent_status\n    bind: { item: agent/maker }\n",
        )
        .replace(
            "controllers: [{ pack: ctl.select, into: asset }]",
            "controllers: [{ pack: ctl.select, into: asset }, { pack: ctl.invoke, agent: maker, \
             slice: $asset, label: \"Make it\", prompt: \"Go\" }]",
        );
    let mut harness = run(&yaml, FakeHost::brand(), None);
    harness.run_ok();
    harness.get_by_label("Make it").click();
    harness.run_ok();
    let out = harness.state_mut().taken();
    assert_eq!(out.invokes.len(), 1);
    assert!(!out.invokes[0].only);
    let all = FakeHost::brand()
        .items
        .keys()
        .filter(|key| key.starts_with("brand_asset/"))
        .count();
    assert_eq!(out.invokes[0].items.len(), all);
}

#[test]
fn a_header_invoke_asks_about_the_items_its_slice_selection_holds() {
    let mut harness = run(HEADER_INVOKE, FakeHost::brand(), None);
    harness.run_ok();
    harness.get_by_label("Make it").click();
    harness.run_ok();
    let out = harness.state_mut().taken();
    assert_eq!(out.invokes.len(), 1);
    let selected = harness.state().view.view_state().selected("asset").to_vec();
    assert_eq!(selected.len(), 1);
    assert_eq!(out.invokes[0].items, selected);
    assert_eq!(out.invokes[0].region, None);
}

#[test]
fn an_invoke_with_no_label_names_its_agent() {
    let yaml = INVOKE.replace(", label: \"Make it\"", "");
    let harness = run(&yaml, FakeHost::brand(), None);
    assert!(harness.query_by_label("Ask Maker").is_some());
}

const RUN: &str = r#"
panel_id: runner
title: Runner
layout: { single: c }
components:
  - slot: c
    component: view.command
    bind: { item: "command/test" }
    controllers: [ctl.run]
"#;

#[test]
fn run_asks_the_host_to_run_the_bound_command_and_never_runs_it() {
    let mut harness = run(RUN, host_with_extras(), None);
    harness.get_by_label("Run").click();
    harness.run_ok();
    let out = harness.state_mut().taken();
    assert_eq!(out.runs.len(), 1);
    assert_eq!(out.runs[0].command, "command/test");
    assert!(out.submissions.is_empty() && out.invokes.is_empty());
}

#[test]
fn run_can_name_its_command_and_its_label_and_says_when_there_is_none() {
    let yaml = RUN.replace(
        "ctl.run]",
        "{ pack: ctl.run, command: \"command/other\", label: \"Go\" }]",
    );
    let mut harness = run(&yaml, host_with_extras(), None);
    harness.get_by_label("Go").click();
    harness.run_ok();
    assert_eq!(harness.state_mut().taken().runs[0].command, "command/other");
    let harness = run(RUN, FakeHost::brand(), None);
    assert!(
        harness
            .query_by_label(crate::packs::invoke::NOTHING_TO_RUN)
            .is_some()
    );
    assert!(harness.get_by_label("Run").accesskit_node().is_disabled());
}

const CREATE: &str = r#"
panel_id: maker
title: Maker
layout: { single: list }
header:
  - controllers: [{ pack: ctl.create, kind: brand_asset, label: "Add one" }]
components:
  - slot: list
    component: view.table
    bind: { items: [brand_asset] }
"#;

#[test]
fn create_emits_one_create_item_and_no_selection_without_a_select_param() {
    let mut harness = run(CREATE, FakeHost::brand(), None);
    harness.get_by_label("Add one").click();
    harness.run_ok();
    let out = harness.state_mut().taken();
    assert_eq!(out.submissions.len(), 1);
    // Nothing was waiting to select: the host's confirmation finds nothing
    // to do.
    assert!(
        harness
            .state_mut()
            .view
            .item_created("brand_asset", "brand_asset/x")
    );
    assert!(harness.state().view.view_state().selections.is_empty());
}

#[test]
fn create_without_a_kind_says_so() {
    let yaml = CREATE.replace("kind: brand_asset, ", "");
    let harness = run(&yaml, FakeHost::brand(), None);
    assert!(
        harness
            .query_by_label("This button names no kind")
            .is_some()
    );
}

#[test]
fn create_for_a_kind_no_item_can_start_for_is_not_pressed_and_says_why() {
    let mut host = FakeHost::brand();
    host.schemas.insert(
        "brand_asset".into(),
        serde_json::json!({"required": ["code"], "properties": {
            "code": {"type": "string", "minLength": 3}
        }}),
    );
    let mut harness = run(CREATE, host, None);
    assert!(
        harness
            .get_by_label("Add one")
            .accesskit_node()
            .is_disabled()
    );
    assert!(
        harness
            .query_by_label_contains("A brand asset can't be made yet: its setup needs a fix")
            .is_some()
    );
    harness.get_by_label("Add one").click();
    harness.run_ok();
    assert!(harness.state_mut().taken().submissions.is_empty());
}

const ARRANGE: &str = r#"
panel_id: order
title: Order
layout: { single: list }
components:
  - slot: list
    component: view.table
    bind: { items: [brand_asset] }
    props: { columns: [title] }
    controllers: [{ pack: ctl.arrange, field: rank }]
"#;

fn drag_first_row_to_last(harness: &mut egui_kittest::Harness<'static, Bench>) {
    let from = harness
        .get_by_role_and_label(Role::Button, "Honolulu shoreline reference")
        .rect()
        .center();
    let to = harness
        .get_by_role_and_label(Role::Button, "Primary logo")
        .rect()
        .center();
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

#[test]
fn arrange_writes_the_new_order_into_the_order_field() {
    let mut harness = run(ARRANGE, FakeHost::brand(), None);
    drag_first_row_to_last(&mut harness);
    let out = harness.state_mut().taken();
    let mutations = out.mutations();
    assert_eq!(mutations.len(), 3);
    assert!(mutations.contains(&&Mutation::SetField {
        item: "brand_asset/honolulu".into(),
        path: "/rank".into(),
        value: json!(2),
    }));
    assert!(mutations.contains(&&Mutation::SetField {
        item: "brand_asset/icon".into(),
        path: "/rank".into(),
        value: json!(0),
    }));
}

#[test]
fn arrange_is_off_with_a_reason_when_an_item_refuses_the_field() {
    let mut host = FakeHost::brand();
    host.items.get_mut("brand_asset/logo").unwrap().policy = EditPolicy::Derived;
    let mut harness = run(ARRANGE, host, None);
    assert!(
        harness
            .query_by_label_contains("Cannot reorder: some brand asset items are derived")
            .is_some()
    );
    drag_first_row_to_last(&mut harness);
    assert!(harness.state_mut().taken().mutations().is_empty());
}

#[test]
fn arrange_defaults_its_field_to_order() {
    let yaml = ARRANGE.replace("{ pack: ctl.arrange, field: rank }", "ctl.arrange");
    let mut harness = run(&yaml, FakeHost::brand(), None);
    drag_first_row_to_last(&mut harness);
    let out = harness.state_mut().taken();
    assert!(matches!(
        out.mutations()[0],
        Mutation::SetField { path, .. } if path == "/order"
    ));
}

const EDIT: &str = r#"
panel_id: edit
title: Edit
layout: { single: fields }
selections:
  asset: { kind: brand_asset, default: first }
components:
  - slot: fields
    component: view.field_grid
    bind: { item: $asset }
    controllers: [{ pack: ctl.field_edit, fields: [title] }]
  - slot: fields
    component: view.text_doc
    bind: { item: $asset }
    props: { field: rights_notes }
    controllers: [ctl.text_edit]
"#;

#[test]
fn the_edit_packs_name_the_fields_they_edit_and_explain_a_refusal() {
    let harness = run(EDIT, FakeHost::brand(), Some(with_asset()));
    // Only the title is an input in the grid; the document is editable.
    assert!(harness.text_input("Primary logo").is_some());
    assert!(
        harness
            .query_by_role_and_label(Role::MultilineTextInput, "Rights notes")
            .is_none()
    );
    assert!(harness.text_input("Ours").is_some());
    // A derived item is read-only, and both packs say why.
    let mut host = FakeHost::brand();
    host.items.get_mut("brand_asset/logo").unwrap().policy = EditPolicy::Derived;
    let harness = run(EDIT, host, Some(with_asset()));
    assert_eq!(
        harness
            .query_all_by_label_contains("Read-only. This brand asset is derived")
            .count(),
        2
    );
}

#[test]
fn the_state_key_names_the_instance_and_the_pack() {
    let theme = crate::theme::Theme::default();
    let host = FakeHost::brand();
    let no_decls = std::collections::BTreeMap::new();
    let attached = panel_spec::PackRef::new("ctl.select");
    let cx = PackCx {
        linked: None,
        theme: &theme,
        host: &host,
        instance: "list",
        id: egui::Id::unique("x"),
        attached: &attached,
        decls: &no_decls,
        binding: None,
        props: crate::tests::no_props(),
        playback: Default::default(),
        scope: &crate::pack::NoScope,
    };
    assert_eq!(cx.state_key(), "list/ctl.select");
    let mut state = ViewState::default();
    state
        .components
        .insert("list/ctl.select".into(), json!("not a map"));
    assert!(pack_state(&mut state, &cx).is_object());
    // Picking: `one` replaces, `many` flips.
    let mut decls = std::collections::BTreeMap::new();
    decls.insert(
        "many".into(),
        SelectionDecl {
            cardinality: Cardinality::Many,
            ..SelectionDecl::default()
        },
    );
    let cx = PackCx {
        decls: &decls,
        binding: None,
        playback: Default::default(),
        ..cx
    };
    state.select("many", vec!["a".into()]);
    let flip = pick(&cx, &state, "many", "b");
    assert_eq!(flip.value.keys(), ["a", "b"]);
    let one = pick(&cx, &state, "undeclared", "z");
    assert_eq!(one.value.keys(), ["z"]);
}

#[test]
fn every_pack_this_crate_runs_is_in_the_catalog() {
    let catalog = panel_spec::Catalog::builtin();
    let packs = builtin();
    assert_eq!(packs.len(), 14);
    for pack in packs {
        assert!(catalog.pack(pack.id()).is_some(), "{}", pack.id());
    }
}

const SCRIPT: &str = r#"
panel_id: script
title: Script
layout: { single: code }
components:
  - slot: code
    component: view.text_doc
    bind: { item: file/scripts/hop.gd }
    props: { language: gdscript }
    controllers: [ctl.text_edit]
"#;

/// The fake host with the project file `scripts/hop.gd` read as an item,
/// its policy `policy` and its fields `fields`.
fn with_script(policy: EditPolicy, fields: serde_json::Value) -> FakeHost {
    let mut host = FakeHost::brand();
    let mut file = item("file", "scripts/hop.gd", fields);
    let mut part = panel_spec::slice::SlicePart::made("content", "scripts/hop.gd", "text/plain");
    part.sha256 = Some("v1".into());
    file.parts.push(part);
    file.policy = policy;
    host.items.insert(file.key.clone(), file);
    host
}

#[test]
fn a_script_s_editor_fills_its_pane_and_under_fields_takes_what_they_leave() {
    // Live run 8's Gameplay Code showed about 14 lines of a script, and
    // empty space under them.
    let beside = "
panel_id: script
title: Script
layout: { split: { direction: horizontal, ratio: 0.3, a: side, b: code } }
components:
  - slot: side
    component: view.field_grid
    bind: { item: file/scripts/hop.gd }
  - slot: code
    component: view.text_doc
    bind: { item: file/scripts/hop.gd }
    props: { language: gdscript }
    controllers: [ctl.text_edit]
";
    let host = with_script(EditPolicy::Authored, json!({"text": "extends Node"}));
    let harness = run(beside, host, None);
    let height = harness.get_text_input("extends Node").rect().height();
    // The pane is the window's height, less the panel's title and the
    // editor's mode tabs.
    assert!(height > size().y * 0.7, "{height}");
    // Under the fields, it takes what they leave: it runs to the bottom
    // of the window, the fields whole over it.
    let stacked = beside.replace(
        "layout: { split: { direction: horizontal, ratio: 0.3, a: side, b: code } }",
        "layout: { template: editor, main: [side, code] }",
    );
    let host = with_script(EditPolicy::Authored, json!({"text": "extends Node"}));
    let harness = run(&stacked, host, None);
    let editor = harness.get_text_input("extends Node").rect();
    assert!(editor.bottom() > size().y * 0.85, "{editor:?}");
    assert!(crate::cutoff::cut_off(&harness.ctx).is_empty());
}

#[test]
fn a_project_file_s_text_is_saved_whole_and_a_locked_one_says_why() {
    let host = with_script(EditPolicy::Authored, json!({"text": "extends Node"}));
    let mut harness = run(SCRIPT, host, None);
    harness.get_text_input("extends Node").focus();
    harness.run_ok();
    harness.get_text_input("extends Node").type_text("2D");
    harness.run_ok();
    harness.get_by_label("Read").click();
    harness.run_ok();
    let out = harness.state_mut().taken();
    assert_eq!(
        out.mutations(),
        [&Mutation::SetFileText {
            item: "file/scripts/hop.gd".into(),
            text: "extends Node2D".into(),
            base_sha256: "v1".into(),
        }]
    );
    let big = with_script(
        EditPolicy::Locked,
        json!({"text": "start", "truncated": true}),
    );
    let harness = run(SCRIPT, big, None);
    assert!(
        harness
            .query_by_label_contains("Read-only. This file is too large to edit here.")
            .is_some()
    );
    let picture = with_script(EditPolicy::Locked, json!({"size": 4}));
    let harness = run(SCRIPT, picture, None);
    assert!(
        harness
            .query_by_label_contains("Read-only. This file is not text.")
            .is_some()
    );
}

#[test]
fn a_text_edit_s_field_is_the_one_its_document_shows_and_edits() {
    let named = EDIT.replace(
        "props: { field: rights_notes }\n    controllers: [ctl.text_edit]",
        "props: { field: title }\n    controllers: [{ pack: ctl.text_edit, field: rights_notes }]",
    );
    assert_ne!(named, EDIT);
    let mut harness = run(&named, FakeHost::brand(), Some(with_asset()));
    // The document's own prop says title: the pack's field wins.
    harness.get_text_input("Ours").focus();
    harness.run_ok();
    harness.get_text_input("Ours").type_text("!");
    harness.run_ok();
    harness.get_by_label("Read").click();
    harness.run_ok();
    let out = harness.state_mut().taken();
    assert_eq!(
        out.mutations(),
        [&Mutation::SetField {
            item: "brand_asset/logo".into(),
            path: "/rights_notes".into(),
            value: json!("Ours!"),
        }]
    );
}
