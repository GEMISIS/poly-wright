//! `ctl.copy`, through a panel.

use egui_kittest::kittest::Queryable;
use panel_spec::EditPolicy;
use panel_spec::slice::{CopyMap, Mutation, ViewState};
use serde_json::Map;

use crate::tests::{Bench, FakeHost, panel_harness, view_of};

/// A panel whose header holds the copy button `pack`, over a table that
/// picks into `asset` (one) and `chosen` (many).
fn panel(pack: &str) -> String {
    format!(
        "panel_id: dup\ntitle: Dup\nlayout: {{ single: list }}\nselections:\n  asset: {{ kind: brand_asset }}\n  chosen: {{ kind: brand_asset, cardinality: many }}\n  maker: {{ kind: agent }}\nheader:\n  - controllers: [{pack}]\ncomponents:\n  - slot: list\n    component: view.table\n    bind: {{ items: [brand_asset] }}\n    props: {{ columns: [title] }}\n    controllers: [{{ pack: ctl.select, into: asset }}]\n"
    )
}

/// The view state with `keys` selected into `name`.
fn selected(name: &str, keys: &[&str]) -> ViewState {
    let mut state = ViewState::default();
    state.select(name, keys.iter().map(|key| (*key).to_owned()).collect());
    state
}

fn run(
    pack: &str,
    host: FakeHost,
    saved: Option<ViewState>,
) -> egui_kittest::Harness<'static, Bench> {
    panel_harness(view_of(&panel(pack), saved), host, egui::vec2(900.0, 700.0))
}

/// The mutations a press of `label` submits.
fn pressed(harness: &mut egui_kittest::Harness<'static, Bench>, label: &str) -> Vec<Mutation> {
    harness.get_by_label(label).click();
    harness.run_ok();
    let out = harness.state_mut().taken();
    out.submissions
        .into_iter()
        .flat_map(|submission| submission.mutations)
        .collect()
}

/// A copy of `from` with everything carried.
fn copy(from: &str, onto: Option<&str>, kind: Option<&str>) -> Mutation {
    Mutation::CopyItem {
        from: from.to_owned(),
        onto: onto.map(str::to_owned),
        kind: kind.map(str::to_owned),
        id: None,
        fields: None,
        parts: None,
        links: None,
        map: CopyMap::default(),
        set: Map::new(),
    }
}

#[test]
fn a_press_copies_the_selected_item_and_selects_the_copy_once_it_is_made() {
    let saved = selected("asset", &["brand_asset/logo"]);
    let mut harness = run(
        "{ pack: ctl.copy, item: $asset, select: asset }",
        FakeHost::brand(),
        Some(saved),
    );
    let sent = pressed(&mut harness, "Duplicate");
    assert_eq!(sent, [copy("brand_asset/logo", None, None)]);
    // The host says what was made: it is selected.
    let view = &mut harness.state_mut().view;
    assert!(view.item_created("brand_asset", "brand_asset/logo-copy"));
    assert_eq!(
        view.view_state().selected("asset"),
        ["brand_asset/logo-copy"]
    );
}

#[test]
fn a_button_with_nothing_to_copy_says_what_to_select() {
    let mut harness = run(
        "{ pack: ctl.copy, item: $asset, select: asset }",
        FakeHost::brand(),
        None,
    );
    assert!(
        harness
            .query_by_label("Select a brand asset first")
            .is_some()
    );
    assert_eq!(pressed(&mut harness, "Duplicate"), []);
}

#[test]
fn a_fixed_item_and_each_of_several_selected_are_copied() {
    let mut fixed = run(
        "{ pack: ctl.copy, item: brand_asset/icon, label: Another icon }",
        FakeHost::brand(),
        None,
    );
    let sent = pressed(&mut fixed, "Another icon");
    assert_eq!(sent, [copy("brand_asset/icon", None, None)]);
    // With no `select`, the copy is waited on and selects nothing.
    let view = &mut fixed.state_mut().view;
    assert!(view.item_created("brand_asset", "brand_asset/icon-copy"));
    assert!(view.view_state().selected("asset").is_empty());

    let saved = selected("chosen", &["brand_asset/logo", "brand_asset/icon"]);
    let mut many = run(
        "{ pack: ctl.copy, item: $chosen }",
        FakeHost::brand(),
        Some(saved),
    );
    let sent = pressed(&mut many, "Duplicate");
    assert_eq!(
        sent,
        [
            copy("brand_asset/logo", None, None),
            copy("brand_asset/icon", None, None)
        ]
    );
}

#[test]
fn a_copy_into_another_kind_waits_on_an_item_of_that_kind() {
    let saved = selected("asset", &["brand_asset/logo"]);
    let mut harness = run(
        "{ pack: ctl.copy, item: $asset, kind: agent, select: maker, label: Make an agent }",
        FakeHost::brand(),
        Some(saved.clone()),
    );
    let sent = pressed(&mut harness, "Make an agent");
    assert_eq!(sent, [copy("brand_asset/logo", None, Some("agent"))]);
    let view = &mut harness.state_mut().view;
    assert!(!view.item_created("brand_asset", "brand_asset/x"));
    assert!(view.item_created("agent", "agent/logo-copy"));
    assert_eq!(view.view_state().selected("maker"), ["agent/logo-copy"]);
    // A kind that takes no new item says so, and nothing is sent.
    let mut host = FakeHost::brand();
    host.policies.insert("agent".into(), EditPolicy::Locked);
    let mut locked = run(
        "{ pack: ctl.copy, item: $asset, kind: agent, label: Make an agent }",
        host,
        Some(saved),
    );
    assert!(locked.query_by_label("Agent is locked").is_some());
    assert_eq!(pressed(&mut locked, "Make an agent"), []);
}

#[test]
fn a_copy_onto_an_item_carries_what_the_button_names_and_selects_it() {
    let onto = "{ pack: ctl.copy, item: brand_asset/logo, onto: $asset, fields: [title, 3], parts: [content], links: [], map: { fields: { title: name } }, select: chosen, label: Use the logo }";
    let saved = selected("asset", &["brand_asset/icon"]);
    let mut harness = run(onto, FakeHost::brand(), Some(saved.clone()));
    let sent = pressed(&mut harness, "Use the logo");
    assert_eq!(
        sent,
        [Mutation::CopyItem {
            from: "brand_asset/logo".into(),
            onto: Some("brand_asset/icon".into()),
            kind: None,
            id: None,
            fields: Some(vec!["title".into()]),
            parts: Some(vec!["content".into()]),
            links: Some(Vec::new()),
            map: CopyMap {
                fields: [("title".to_owned(), "name".to_owned())].into(),
                ..CopyMap::default()
            },
            set: Map::new(),
        }]
    );
    // The item copied onto is there already: it is selected at once.
    let view = &mut harness.state_mut().view;
    assert_eq!(view.view_state().selected("chosen"), ["brand_asset/icon"]);
    assert!(!view.item_created("brand_asset", "brand_asset/icon"));

    // With nothing to copy onto, it says so.
    let mut empty = run(onto, FakeHost::brand(), None);
    assert!(
        empty
            .query_by_label("Select the item to copy onto first")
            .is_some()
    );
    assert_eq!(pressed(&mut empty, "Use the logo"), []);

    // Onto a fixed item, with no selection to write; a map that is no
    // map of names renames nothing.
    let fixed =
        "{ pack: ctl.copy, item: $asset, onto: brand_asset/logo, fields: all, map: { fields: 3 } }";
    let mut harness = run(fixed, FakeHost::brand(), Some(saved.clone()));
    let sent = pressed(&mut harness, "Duplicate");
    assert_eq!(
        sent,
        [copy("brand_asset/icon", Some("brand_asset/logo"), None)]
    );

    // An item that takes no copy says so.
    let mut host = FakeHost::brand();
    host.policies
        .insert("brand_asset".into(), EditPolicy::Derived);
    let mut derived = run(fixed, host, Some(saved));
    assert!(
        derived
            .query_by_label("Brand asset is derived: change what it is made from instead")
            .is_some()
    );
    assert_eq!(pressed(&mut derived, "Duplicate"), []);
}

/// A panel whose table of brand assets carries `packs` (YAML, after its
/// select), with no header.
fn rows_panel(packs: &str) -> String {
    format!(
        "panel_id: dup\ntitle: Dup\nlayout: {{ single: list }}\nselections:\n  asset: {{ kind: brand_asset }}\n  maker: {{ kind: agent }}\ncomponents:\n  - slot: list\n    component: view.table\n    bind: {{ items: [brand_asset] }}\n    props: {{ columns: [title] }}\n    controllers: [{{ pack: ctl.select, into: asset }}, {packs}]\n"
    )
}

/// What choosing Duplicate in the menu of the row `row` submits, and the
/// errors the panel was left with.
fn from_menu(
    packs: &str,
    host: FakeHost,
    row: &str,
) -> (
    egui_kittest::Harness<'static, Bench>,
    Vec<Mutation>,
    Vec<String>,
) {
    let view = view_of(&rows_panel(packs), None);
    let mut harness = panel_harness(view, host, egui::vec2(900.0, 700.0));
    harness
        .get_by_role_and_label(egui::Role::Button, row)
        .click_secondary();
    harness.run_ok();
    harness.get_by_label("Duplicate").click();
    harness.run_ok();
    let out = harness.state_mut().taken();
    let sent = out
        .submissions
        .into_iter()
        .flat_map(|submission| submission.mutations)
        .collect();
    let errors = out.errors.into_iter().map(|error| error.message).collect();
    (harness, sent, errors)
}

#[test]
fn on_a_list_s_rows_each_row_s_menu_copies_its_own_item() {
    let rows = "{ pack: ctl.copy, rows: true, select: asset }";
    let (mut harness, sent, errors) = from_menu(rows, FakeHost::brand(), "App icon");
    assert_eq!(sent, [copy("brand_asset/icon", None, None)]);
    assert_eq!(errors, Vec::<String>::new());
    // The copy is picked once the host made it, whatever was picked.
    let view = &mut harness.state_mut().view;
    assert!(view.item_created("brand_asset", "brand_asset/icon-copy"));
    assert_eq!(
        view.view_state().selected("asset"),
        ["brand_asset/icon-copy"]
    );
    // Into another kind, when the pack says one.
    let made = "{ pack: ctl.copy, rows: true, kind: agent, select: maker }";
    let (mut harness, sent, _) = from_menu(made, FakeHost::brand(), "Primary logo");
    assert_eq!(sent, [copy("brand_asset/logo", None, Some("agent"))]);
    let view = &mut harness.state_mut().view;
    assert!(view.item_created("agent", "agent/logo-copy"));
    assert_eq!(view.view_state().selected("maker"), ["agent/logo-copy"]);
}

#[test]
fn a_kind_that_takes_no_new_item_says_so_when_a_row_is_duplicated() {
    let mut host = FakeHost::brand();
    host.policies
        .insert("brand_asset".into(), EditPolicy::Locked);
    let rows = "{ pack: ctl.copy, rows: true, select: asset }";
    let (_, sent, errors) = from_menu(rows, host, "App icon");
    assert_eq!(sent, []);
    assert_eq!(errors, ["Brand asset is locked"]);
}

#[test]
fn a_button_on_the_same_list_copies_only_what_it_names() {
    // The rows' menu and a button for one fixed item on one table: the
    // menu's choice is the rows' pack's alone, and the button is drawn.
    let both = "{ pack: ctl.copy, rows: true, select: asset }, { pack: ctl.copy, item: \
                brand_asset/logo, label: Another logo }";
    let (mut harness, sent, _) = from_menu(both, FakeHost::brand(), "App icon");
    assert_eq!(sent, [copy("brand_asset/icon", None, None)]);
    assert_eq!(
        pressed(&mut harness, "Another logo"),
        [copy("brand_asset/logo", None, None)]
    );
    // With no rows' pack, a row has no menu: a right click offers nothing.
    let button = "{ pack: ctl.copy, item: brand_asset/logo, label: Another logo }";
    let view = view_of(&rows_panel(button), None);
    let mut harness = panel_harness(view, FakeHost::brand(), egui::vec2(900.0, 700.0));
    harness
        .get_by_role_and_label(egui::Role::Button, "App icon")
        .click_secondary();
    harness.run_ok();
    assert!(harness.query_by_label("Duplicate").is_none());
}
