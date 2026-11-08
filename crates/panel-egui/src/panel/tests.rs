//! The panel's own API: identity, theme, restore and seed, refresh, and
//! what a changed selection clears.

use egui::Role;
use egui_kittest::kittest::Queryable;
use panel_spec::slice::{ModelSlice, Region, SelectionValue, ViewState};

use crate::tests::{Bench, FakeHost, panel_harness, view_of};
use crate::theme::Theme;

/// A list feeding `asset`, a card that shows it and a region on the card.
const WITH_REGION: &str = r#"
panel_id: with-region
title: With region
layout: { template: browser, list: assets, detail: preview }
selections:
  asset: { kind: brand_asset, default: first }
  region: { of: preview, shape: rect }
components:
  - slot: assets
    component: view.table
    bind: { items: [brand_asset] }
    props: { columns: [title] }
    controllers: [{ pack: ctl.select, into: asset }]
  - slot: preview
    component: view.item_card
    bind: { item: $asset }
"#;

fn region() -> SelectionValue {
    SelectionValue::Region(Region::Rect {
        x: 0.0,
        y: 0.0,
        w: 5.0,
        h: 5.0,
    })
}

fn harness(saved: Option<ViewState>) -> egui_kittest::Harness<'static, Bench> {
    panel_harness(
        crate::tests::view_with(WITH_REGION, saved, crate::registry::Registry::builtin()),
        FakeHost::brand(),
        egui::vec2(900.0, 600.0),
    )
}

#[test]
fn a_panel_knows_its_id_title_and_what_each_component_resolved_to() {
    let mut harness = harness(None);
    let view = &harness.state().view;
    assert_eq!(view.panel_id(), "with-region");
    assert_eq!(view.title(), "With region");
    assert!(matches!(
        view.slice_of("preview"),
        Some(ModelSlice::Item { .. })
    ));
    assert!(matches!(
        view.slice_of("assets"),
        Some(ModelSlice::Collection { .. })
    ));
    assert!(view.slice_of("nowhere").is_none());
    // The theme is the host's to set.
    harness.state_mut().view.set_theme(Theme::light());
    harness.run_ok();
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "App icon")
            .is_some()
    );
}

#[test]
fn a_region_on_what_was_selected_is_cleared_when_the_selection_moves() {
    let mut saved = ViewState::default();
    saved.select("asset", vec!["brand_asset/icon".into()]);
    saved.selections.insert("region".into(), region());
    let mut harness = harness(Some(saved));
    // Restored as it was saved.
    assert!(harness.state().view.view_state().region("region").is_some());
    harness
        .get_by_role_and_label(Role::Button, "Primary logo")
        .click();
    harness.run_ok();
    assert_eq!(
        harness.state().view.view_state().selected("asset"),
        ["brand_asset/logo"]
    );
    // A rectangle on one picture means nothing on another.
    assert!(harness.state().view.view_state().region("region").is_none());
}

#[test]
fn the_first_frame_asks_each_binding_once_and_a_refresh_asks_again() {
    let mut harness = harness(None);
    let once = harness.state().view.resolve_count();
    harness.run_ok();
    assert_eq!(harness.state().view.resolve_count(), once);
    harness.state_mut().view.refresh();
    harness.run_ok();
    assert!(harness.state().view.resolve_count() > once);
}

#[test]
fn two_lists_that_feed_one_selection_pool_their_items() {
    let yaml = r#"
panel_id: two
title: Two
layout: { split: { direction: horizontal, a: left, b: right } }
selections:
  asset: { kind: brand_asset, default: none }
components:
  - slot: left
    component: view.table
    bind: { items: [brand_asset] }
    props: { columns: [title] }
    controllers: [{ pack: ctl.select, into: asset }]
  - slot: right
    component: view.gallery
    bind: { items: [brand_asset] }
    controllers: [{ pack: ctl.select, into: asset }]
"#;
    let mut saved = ViewState::default();
    saved.select("asset", vec!["brand_asset/icon".into()]);
    let harness = panel_harness(
        view_of(yaml, Some(saved)),
        FakeHost::brand(),
        egui::vec2(900.0, 600.0),
    );
    // The item is in both lists, once in the pool: it stays selected.
    assert_eq!(
        harness.state().view.view_state().selected("asset"),
        ["brand_asset/icon"]
    );
}

#[test]
fn a_selection_is_left_alone_while_what_feeds_it_is_pending() {
    let mut saved = ViewState::default();
    saved.select("asset", vec!["brand_asset/icon".into()]);
    let mut host = FakeHost::brand();
    host.pending = true;
    let harness = panel_harness(
        crate::tests::view_with(
            WITH_REGION,
            Some(saved),
            crate::registry::Registry::builtin(),
        ),
        host,
        egui::vec2(900.0, 600.0),
    );
    assert_eq!(
        harness.state().view.view_state().selected("asset"),
        ["brand_asset/icon"]
    );
}

#[test]
fn a_click_on_what_is_already_selected_changes_nothing() {
    let mut harness = harness(None);
    harness.state_mut().taken();
    harness
        .get_by_role_and_label(Role::Button, "Honolulu shoreline reference")
        .click();
    harness.run_ok();
    assert!(harness.state_mut().taken().selections_changed.is_empty());
}

#[test]
fn a_view_state_that_did_not_change_says_so() {
    let mut harness = harness(None);
    harness.state_mut().taken();
    harness.run_ok();
    harness.run_ok();
    assert!(!harness.state_mut().taken().state_changed);
}

#[test]
fn an_unknown_panel_key_restores_nothing_odd() {
    // View state names a selection the spec does not declare: it is kept
    // as saved, harmlessly.
    let mut saved = ViewState::default();
    saved.select("ghost", vec!["x".into()]);
    let harness = harness(Some(saved));
    assert_eq!(harness.state().view.view_state().selected("ghost"), ["x"]);
    assert_eq!(
        view_of(WITH_REGION, None).view_state(),
        &ViewState::default()
    );
}

/// A card on a heavy transform, and one on a light one.
const HEAVY: &str = r#"
panel_id: heavy
title: Heavy
layout: { split: { direction: vertical, a: reading, b: plain } }
components:
  - slot: reading
    component: view.item_card
    bind: { item: "brand_asset/logo", asset: content, transform: [tf.ocr] }
  - slot: plain
    component: view.item_card
    bind: { item: "brand_asset/logo" }
"#;

#[test]
fn a_pending_heavy_binding_offers_refresh_and_only_a_press_asks_for_it() {
    let mut host = FakeHost::brand();
    host.pending = true;
    let view = crate::tests::view_with(HEAVY, None, crate::registry::Registry::builtin());
    let mut harness = panel_harness(view, host, egui::vec2(900.0, 600.0));
    // Waiting on a person, it asks for nothing by itself, and the light
    // binding beside it has no button.
    assert!(harness.state_mut().taken().refreshes.is_empty());
    assert_eq!(harness.get_all_by_label("Refresh").count(), 1);
    // Nothing runs yet, so no spinner: it says so calmly.
    assert!(
        harness
            .query_by_label(crate::states::NOT_COMPUTED)
            .is_some()
    );
    assert_eq!(
        harness.query_all_by_label(crate::states::PENDING).count(),
        1,
        "only the light binding, still resolving, spins"
    );
    harness.get_by_label("Refresh").click();
    harness.run_ok();
    let refreshes = harness.state_mut().taken().refreshes;
    assert_eq!(refreshes.len(), 1, "{refreshes:?}");
    assert_eq!(refreshes[0].binding.transform[0].id, "tf.ocr");
    // Once asked, the job runs: a spinner, and no second button.
    harness.run_ok();
    assert!(
        harness
            .query_by_label(crate::states::NOT_COMPUTED)
            .is_none()
    );
    assert_eq!(harness.query_all_by_label("Refresh").count(), 0);
    assert_eq!(
        harness.query_all_by_label(crate::states::PENDING).count(),
        2
    );
    // When it lands, the spinner gives way to what it made.
    harness.state_mut().host.pending = false;
    harness.state_mut().view.refresh();
    harness.run_ok();
    assert_eq!(
        harness.query_all_by_label(crate::states::PENDING).count(),
        0
    );
}

#[test]
fn a_heavy_binding_with_something_to_show_has_no_refresh_button() {
    let view = crate::tests::view_with(HEAVY, None, crate::registry::Registry::builtin());
    let harness = panel_harness(view, FakeHost::brand(), egui::vec2(900.0, 600.0));
    assert_eq!(harness.query_all_by_label("Refresh").count(), 0);
}

#[test]
fn a_selection_no_pack_feeds_is_fed_by_the_list_of_its_kind() {
    // `asset` is written only by a create (no `into:`): the unfiltered
    // table of its kind feeds it, so it defaults to the first item and a
    // deleted item drops out; a filtered list of the kind does not feed.
    let yaml = r#"
panel_id: fed
title: Fed
layout: { split: { direction: horizontal, a: list, b: card } }
selections:
  asset: { kind: brand_asset, default: first }
components:
  - slot: list
    component: view.table
    bind: { items: [brand_asset] }
    props: { columns: [title] }
    controllers: [{ pack: ctl.create, kind: brand_asset, select: asset }]
  - slot: card
    component: view.item_card
    bind: { item: $asset }
"#;
    let filtered = yaml
        .replace(
            "bind: { items: [brand_asset] }",
            r#"bind: { items: [brand_asset, { title: "Primary logo" }] }"#,
        )
        .replace("default: first", "default: none");
    let mut saved = ViewState::default();
    saved.select("asset", vec!["brand_asset/icon".into()]);
    let only_filtered = panel_harness(
        view_of(&filtered, Some(saved)),
        FakeHost::brand(),
        egui::vec2(900.0, 600.0),
    );
    assert_eq!(
        only_filtered.state().view.view_state().selected("asset"),
        ["brand_asset/icon"],
        "a filtered list doesn't feed it: what it filters out stays selected"
    );
    let mut harness = panel_harness(
        view_of(yaml, None),
        FakeHost::brand(),
        egui::vec2(900.0, 600.0),
    );
    let state = harness.state().view.view_state();
    assert_eq!(state.selected("asset").len(), 1, "defaulted to the first");
    let first = state.selected("asset")[0].clone();
    // The selected item is deleted: it drops out, and the next is taken.
    harness.state_mut().host.items.remove(&first);
    harness.state_mut().view.refresh();
    harness.run_ok();
    let now = harness.state().view.view_state().selected("asset").to_vec();
    assert_eq!(now.len(), 1);
    assert_ne!(now[0], first);
}

#[test]
fn a_selection_nothing_lists_is_fed_by_every_item_of_its_kind() {
    // As the level editor has it: a create selects into `asset` and cards
    // show it, but no list on the panel shows the kind. The kind's items
    // feed it, so `default: first` picks one and a deleted one drops out.
    let yaml = r#"
panel_id: unlisted
title: Unlisted
layout: card
selections:
  asset: { kind: brand_asset, default: first }
header:
  - controllers: [{ pack: ctl.create, kind: brand_asset, select: asset }]
components:
  - slot: card
    component: view.item_card
    bind: { item: $asset }
"#;
    let mut harness = panel_harness(
        view_of(yaml, None),
        FakeHost::brand(),
        egui::vec2(900.0, 600.0),
    );
    let first = harness.state().view.view_state().selected("asset").to_vec();
    assert_eq!(first.len(), 1, "defaulted to the first of the kind");
    assert!(matches!(
        harness.state().view.slice_of("card"),
        Some(ModelSlice::Item { .. })
    ));
    // Asked once, not every frame.
    let asked = harness.state().view.resolve_count();
    harness.run_ok();
    assert_eq!(harness.state().view.resolve_count(), asked);
    harness.state_mut().host.items.remove(&first[0]);
    harness.state_mut().view.refresh();
    harness.run_ok();
    let now = harness.state().view.view_state().selected("asset").to_vec();
    assert_eq!(now.len(), 1);
    assert_ne!(now, first);
    // Saved state naming an item that is gone drops it, even with
    // `default: none`.
    let mut saved = ViewState::default();
    saved.select("asset", vec!["brand_asset/gone".into()]);
    let none = panel_harness(
        view_of(
            &yaml.replace("default: first", "default: none"),
            Some(saved),
        ),
        FakeHost::brand(),
        egui::vec2(900.0, 600.0),
    );
    assert!(none.state().view.view_state().selected("asset").is_empty());
}

#[test]
fn a_refused_or_crowded_create_is_not_waited_on() {
    let yaml = r#"
panel_id: make
title: Make
layout: list
selections:
  asset: { kind: brand_asset, default: none }
components:
  - slot: list
    component: view.table
    bind: { items: [brand_asset] }
    props: { columns: [title] }
    controllers: [{ pack: ctl.create, kind: brand_asset, select: asset }]
"#;
    let mut harness = panel_harness(
        view_of(yaml, None),
        FakeHost::brand(),
        egui::vec2(900.0, 600.0),
    );
    harness.get_by_label("New brand asset").click();
    harness.run_ok();
    // The store refused it: a later creation of the kind isn't taken
    // for it.
    harness.state_mut().view.creates_refused();
    assert!(
        !harness
            .state_mut()
            .view
            .item_created("brand_asset", "brand_asset/logo")
    );
    // Pressed many times with nothing confirmed, it waits on only so many.
    for _ in 0..crate::panel::MAX_PENDING + 3 {
        harness.get_by_label("New brand asset").click();
        harness.run_ok();
    }
    let view = &mut harness.state_mut().view;
    for _ in 0..crate::panel::MAX_PENDING {
        assert!(view.item_created("brand_asset", "brand_asset/logo"));
    }
    assert!(!view.item_created("brand_asset", "brand_asset/logo"));
}

#[test]
fn a_filtered_tree_defaults_to_the_first_file_it_shows() {
    // Live run 7's Build & Playtest: a tree of the project's code
    // (`extensions`) opened on README.md, the first file overall, which it
    // doesn't list. `first` is the first row it shows: folders first.
    let yaml = r#"
panel_id: code
title: Code
layout: { split: { direction: horizontal, a: files, b: card } }
selections:
  file: { kind: file, default: first }
components:
  - slot: files
    component: view.tree
    bind: { items: [file] }
    props: { extensions: [gd, tscn, godot] }
    controllers: [{ pack: ctl.select, into: file }]
  - slot: card
    component: view.item_card
    bind: { item: $file }
"#;
    let mut host = FakeHost::default();
    for path in [
        "README.md",
        "project.godot",
        "scripts/player.gd",
        "scenes/main.tscn",
    ] {
        let file = crate::tests::item("file", path, serde_json::json!({ "path": path }));
        host.items.insert(file.key.clone(), file);
    }
    let harness = panel_harness(view_of(yaml, None), host, egui::vec2(900.0, 600.0));
    assert_eq!(
        harness.state().view.view_state().selected("file"),
        ["file/scenes/main.tscn"]
    );
}

/// A header button on a fixed key no component shows, beside a list, a
/// card and a field.
const SCOPED: &str = r#"
panel_id: scoped
title: Scoped
layout: { split: { direction: horizontal, a: assets, b: { split: { direction: vertical, a: preview, b: { split: { direction: horizontal, a: name, b: picture } } } } } }
selections:
  asset: { kind: brand_asset, default: first }
header:
  - controllers: [{ pack: ctl.invoke, agent: maker, item: "brand_asset/icon", prompt: "Redo {{item.title}} beside {{slot.preview.title}} named {{slot.name}}", label: Redo icon }]
  - controllers: [{ pack: ctl.create, kind: brand_asset }]
components:
  - slot: assets
    component: view.table
    bind: { items: [brand_asset] }
    props: { columns: [title] }
    controllers: [{ pack: ctl.select, into: asset }]
  - slot: preview
    component: view.item_card
    bind: { item: $asset }
  - slot: name
    component: view.text_doc
    bind: { field: { item: $asset, path: /title } }
  - slot: picture
    component: view.image_canvas
    bind: { item: "brand_asset/logo", asset: content }
"#;

#[test]
fn the_scope_finds_items_in_the_panels_slices_or_from_the_host_and_lists_the_slots() {
    use crate::pack::Scope;
    let mut host = FakeHost::brand();
    host.items.remove("brand_asset/icon");
    let elsewhere = crate::tests::item(
        "brand_asset",
        "elsewhere",
        serde_json::json!({"title": "Elsewhere"}),
    );
    let mut h = panel_harness(view_of(SCOPED, None), host, egui::vec2(900.0, 600.0));
    h.run_ok();
    let bench = h.state_mut();
    bench.host.items.insert(elsewhere.key.clone(), elsewhere);
    let scope = bench.view.scope(&bench.host);
    // Shown in a slice: found there, whatever the host now holds.
    assert_eq!(
        scope.item("brand_asset/logo").unwrap().fields["title"],
        "Primary logo"
    );
    // Shown nowhere: the host resolves it.
    assert_eq!(
        scope.item("brand_asset/elsewhere").unwrap().fields["title"],
        "Elsewhere"
    );
    assert!(scope.item("brand_asset/nowhere").is_none());
    assert_eq!(scope.slots(), ["assets", "preview", "name", "picture"]);
    assert!(matches!(
        scope.slot("assets"),
        Some(ModelSlice::Collection { .. })
    ));
    assert!(matches!(
        scope.slot("preview"),
        Some(ModelSlice::Item { .. })
    ));
    assert!(matches!(scope.slot("name"), Some(ModelSlice::Field { .. })));
    assert!(matches!(
        scope.slot("picture"),
        Some(ModelSlice::Asset { .. })
    ));
    // A pack drawn outside a panel sees nothing beyond its own slice.
    let none = crate::pack::NoScope;
    assert!(none.item("brand_asset/logo").is_none());
    assert!(none.slot("assets").is_none());
    assert!(none.slots().is_empty());
    assert!(
        scope.slot("header[0]").is_none(),
        "header entries have no slot"
    );
    assert!(scope.slot("nope").is_none());
}

#[test]
fn a_buttons_prompt_context_is_what_its_press_renders_against() {
    let mut h = panel_harness(
        view_of(SCOPED, None),
        FakeHost::brand(),
        egui::vec2(900.0, 600.0),
    );
    h.run_ok();
    let bench = h.state_mut();
    let context = bench
        .view
        .prompt_context(&bench.host, "header[0]", 0)
        .expect("the button");
    assert_eq!(context["item"]["title"], "App icon");
    assert_eq!(
        context["selection"]["asset"]["title"],
        "Honolulu shoreline reference"
    );
    assert_eq!(
        context["slot"]["preview"]["title"],
        "Honolulu shoreline reference"
    );
    assert_eq!(context["slot"]["name"], "Honolulu shoreline reference");
    assert_eq!(context["slot"]["assets"].as_array().unwrap().len(), 3);
    assert_eq!(context["slot"]["picture"]["title"], "Primary logo");
    // Not an agent button, or no such instance or pack: nothing.
    assert!(
        bench
            .view
            .prompt_context(&bench.host, "header[1]", 0)
            .is_none()
    );
    assert!(
        bench
            .view
            .prompt_context(&bench.host, "header[0]", 1)
            .is_none()
    );
    assert!(
        bench
            .view
            .prompt_context(&bench.host, "nowhere", 0)
            .is_none()
    );
    // A press renders the same context.
    h.get_by_label("Redo icon").click();
    h.run_ok();
    let out = h.state_mut().taken();
    assert_eq!(
        out.invokes[0].prompt,
        "Redo App icon beside Honolulu shoreline reference named Honolulu shoreline reference"
    );
}
