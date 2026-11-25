//! The plan's Brand Assets master-detail panel, against the fake host:
//! selection by click, re-resolving only what depends on it, deletion and
//! tombstones, restore, the pack whitelist, disabled-with-reason, invoke
//! and create.

use egui::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use panel_spec::slice::{Mutation, PartStatus, SelectionValue, ViewState};
use panel_spec::{EditPolicy, ErrorCode, Origin};
use serde_json::json;

use super::*;
use crate::pack::{ControllerPack, InvokeRequest, PackCx, PackOutput};

const HONOLULU: &str = "brand_asset/honolulu";
const LOGO: &str = "brand_asset/logo";
const ICON: &str = "brand_asset/icon";

fn selected(harness: &Harness<'static, Bench>) -> Vec<String> {
    harness.state().view.view_state().selected("asset").to_vec()
}

fn click_row(harness: &mut Harness<'static, Bench>, title: &str) {
    harness.get_by_role_and_label(Role::Button, title).click();
    harness.run_ok();
}

#[test]
fn the_brand_spec_is_valid() {
    let spec = parse_panel(BRAND).unwrap();
    let errors = panel_spec::validate(&spec, &Catalog::builtin(), &brand_model());
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn the_default_selection_is_the_first_item_and_the_details_show_it() {
    let harness = brand_harness();
    assert_eq!(selected(&harness), [HONOLULU]);
    assert!(
        harness.text_input("Honolulu shoreline reference").is_some(),
        "the field grid shows the selected asset's title"
    );
    // The agent in the header, from the projected agent item.
    assert!(harness.query_by_label("Brand Asset Maker:").is_some());
    assert!(harness.query_by_label("ready").is_some());
}

#[test]
fn clicking_a_row_changes_the_selection_and_the_details_follow() {
    let mut harness = brand_harness();
    click_row(&mut harness, "Primary logo");
    assert_eq!(selected(&harness), [LOGO]);
    assert!(harness.text_input("Primary logo").is_some());
    assert!(harness.text_input("Honolulu shoreline reference").is_none());
    let state = harness.state_mut();
    let frames = state.taken();
    assert_eq!(frames.selections_changed, ["asset"]);
    assert!(frames.state_changed);
    // Selection is view state: no mutation left the panel.
    assert!(frames.submissions.is_empty());
}

#[test]
fn only_the_bindings_that_read_the_selection_resolve_again() {
    let mut harness = brand_harness();
    let before = harness.state().view.resolve_count();
    click_row(&mut harness, "App icon");
    assert_eq!(harness.state().view.resolve_count() - before, 2);
    assert_eq!(selected(&harness), [ICON]);
}

#[test]
fn the_selected_row_is_highlighted_for_assistive_tech() {
    let mut harness = brand_harness();
    click_row(&mut harness, "Primary logo");
    let row = harness.get_by_role_and_label(Role::Button, "Primary logo");
    assert_eq!(
        row.accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True)
    );
    let other = harness.get_by_role_and_label(Role::Button, "App icon");
    assert_eq!(
        other.accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::False)
    );
}

#[test]
fn deleting_the_selected_item_repicks_the_first_that_is_left() {
    let mut harness = brand_harness();
    click_row(&mut harness, "Primary logo");
    let state = harness.state_mut();
    state
        .host
        .apply(&Mutation::DeleteItem { item: LOGO.into() });
    state.view.refresh();
    harness.run_ok();
    assert_eq!(selected(&harness), [HONOLULU]);
}

#[test]
fn deleting_the_selected_item_clears_a_selection_with_no_default() {
    let yaml = BRAND.replace("default: first", "default: none");
    let mut saved = ViewState::default();
    saved.select("asset", vec![LOGO.into()]);
    let mut harness = panel_harness(
        view_of(&yaml, Some(saved)),
        FakeHost::brand(),
        egui::vec2(1000.0, 800.0),
    );
    assert_eq!(selected(&harness), [LOGO]);
    let state = harness.state_mut();
    state
        .host
        .apply(&Mutation::DeleteItem { item: LOGO.into() });
    state.view.refresh();
    harness.run_ok();
    assert!(selected(&harness).is_empty());
    // Both detail views say what to do.
    assert_eq!(harness.get_all_by_label("Select a brand asset").count(), 2);
}

#[test]
fn a_selection_follows_a_tombstone_to_the_survivor() {
    let mut harness = brand_harness();
    click_row(&mut harness, "Primary logo");
    let state = harness.state_mut();
    state
        .host
        .apply(&Mutation::DeleteItem { item: LOGO.into() });
    state.host.tombstones.insert(LOGO.into(), ICON.into());
    state.view.refresh();
    harness.run_ok();
    assert_eq!(selected(&harness), [ICON]);
}

#[test]
fn restoring_saved_view_state_restores_the_selection() {
    let mut saved = ViewState::default();
    saved.select("asset", vec![LOGO.into()]);
    let harness = panel_harness(
        brand_view(Some(saved.clone())),
        FakeHost::brand(),
        egui::vec2(1000.0, 800.0),
    );
    assert_eq!(selected(&harness), [LOGO]);
    assert!(harness.text_input("Primary logo").is_some());
    // What the host would save is what was restored: nothing changed.
    assert_eq!(
        harness.state().view.view_state().selections,
        saved.selections
    );
}

#[test]
fn a_saved_selection_whose_item_is_gone_falls_back_to_the_default() {
    let mut saved = ViewState::default();
    saved.select("asset", vec!["brand_asset/gone".into()]);
    let harness = panel_harness(
        brand_view(Some(saved)),
        FakeHost::brand(),
        egui::vec2(1000.0, 800.0),
    );
    assert_eq!(selected(&harness), [HONOLULU]);
}

#[test]
fn restore_after_the_fact_reconciles_too() {
    let mut harness = brand_harness();
    let mut saved = ViewState::default();
    saved.select("asset", vec![ICON.into()]);
    harness.state_mut().view.restore(saved);
    harness.run_ok();
    assert_eq!(selected(&harness), [ICON]);
}

#[test]
fn seeding_a_selection_only_takes_a_declared_one() {
    let mut harness = brand_harness();
    let state = harness.state_mut();
    assert!(!state.view.seed_selection("nope", vec![LOGO.into()]));
    assert!(state.view.seed_selection("asset", vec![LOGO.into()]));
    assert!(!state.view.seed_selection("asset", vec![LOGO.into()]));
    harness.run_ok();
    assert_eq!(selected(&harness), [LOGO]);
}

/// A pack that stands in for `ctl.field_edit` and emits what it should
/// not.
struct Rogue;

impl ControllerPack for Rogue {
    fn id(&self) -> &'static str {
        "ctl.field_edit"
    }

    fn handle_input(
        &self,
        _cx: &PackCx<'_>,
        _state: &mut ViewState,
        _slice: &ModelSlice,
        _response: &ViewResponse,
    ) -> PackOutput {
        PackOutput {
            mutations: vec![
                Mutation::DeleteItem { item: LOGO.into() },
                Mutation::SetField {
                    item: HONOLULU.into(),
                    path: "/title".into(),
                    value: json!("fine"),
                },
            ],
            selection_writes: vec![crate::pack::SelectionWrite {
                name: "asset".into(),
                value: SelectionValue::Items {
                    items: vec![ICON.into()],
                },
            }],
            ..PackOutput::default()
        }
    }
}

#[test]
fn a_pack_cannot_emit_what_its_catalog_entry_does_not_list() {
    let mut registry = Registry::builtin();
    registry.add_pack(Box::new(Rogue));
    let mut harness = panel_harness(
        view_with(BRAND, None, registry),
        FakeHost::brand(),
        egui::vec2(1000.0, 800.0),
    );
    let out = harness.state_mut().taken();
    let kinds: Vec<_> = out
        .mutations()
        .iter()
        .map(|mutation| mutation.kind())
        .collect();
    assert!(!kinds.is_empty());
    assert!(
        kinds
            .iter()
            .all(|kind| *kind == panel_spec::MutationKind::SetField),
        "{kinds:?}"
    );
    let dropped: Vec<_> = out
        .errors
        .iter()
        .filter(|error| error.code == ErrorCode::MutationNotPermitted)
        .collect();
    assert!(!dropped.is_empty());
    assert!(dropped[0].message.contains("DeleteItem"));
    // ctl.field_edit does not write selections either.
    assert!(
        out.errors
            .iter()
            .any(|error| error.message.contains("does not write selections"))
    );
    assert_eq!(selected(&harness), [HONOLULU]);
}

#[test]
fn a_derived_item_shows_its_fields_but_says_why_they_cannot_be_edited() {
    let mut host = FakeHost::brand();
    let shore = host.items.get_mut(HONOLULU).unwrap();
    shore.policy = EditPolicy::Derived;
    shore.derived = true;
    let mut harness = panel_harness(brand_view(None), host, egui::vec2(1000.0, 800.0));
    assert!(
        harness
            .query_by_label_contains("Read-only. This brand asset is derived")
            .is_some()
    );
    // No input holds the title; it is plain text.
    assert!(harness.text_input("Honolulu shoreline reference").is_none());
    assert!(
        harness
            .query_all_by_label("Honolulu shoreline reference")
            .next()
            .is_some()
    );
    assert!(harness.state_mut().taken().submissions.is_empty());
}

#[test]
fn editing_a_field_reports_a_set_field_when_it_settles() {
    let mut harness = brand_harness();
    let title = harness.get_text_input("Honolulu shoreline reference");
    title.focus();
    harness.run_ok();
    harness
        .get_text_input("Honolulu shoreline reference")
        .type_text("!");
    harness.run_ok();
    // Typing alone commits nothing.
    assert!(harness.state_mut().taken().submissions.is_empty());
    harness.key_press(egui::Key::Enter);
    harness.run_ok();
    let out = harness.state_mut().taken();
    let submission = &out.submissions[0];
    assert_eq!(
        submission.origin,
        Origin::Panel {
            id: "brand-assets".into()
        }
    );
    assert_eq!(submission.pack, "ctl.field_edit");
    assert_eq!(submission.component, "details");
    let Mutation::SetField { item, path, value } = &submission.mutations[0] else {
        panic!("{submission:?}");
    };
    assert_eq!(item, HONOLULU);
    assert_eq!(path, "/title");
    assert!(value.as_str().unwrap().contains('!'));
}

#[test]
fn invoke_with_a_template_naming_what_the_panel_hasnt_errors_and_starts_nothing() {
    let yaml = BRAND.replace("Change {{item.title}}", "Change {{item.nope}}");
    let mut harness = panel_harness(
        view_of(&yaml, None),
        FakeHost::brand(),
        egui::vec2(1000.0, 800.0),
    );
    click_row(&mut harness, "Primary logo");
    harness.state_mut().taken();
    harness.get_by_label("Ask Brand asset maker").click();
    harness.run_ok();
    let out = harness.state_mut().taken();
    assert!(out.invokes.is_empty());
    assert_eq!(out.errors.len(), 1, "{:?}", out.errors);
    let error = &out.errors[0];
    assert_eq!(error.code, panel_spec::ErrorCode::TemplateError);
    assert!(error.message.contains("{{item.nope}}"), "{}", error.message);
    assert_eq!(error.at.panel.as_deref(), Some("brand-assets"));
    assert_eq!(error.at.component.as_deref(), Some("preview"));
    assert_eq!(error.at.pack.as_deref(), Some("ctl.invoke"));
    // The button stays on: nothing started, so there is nothing to wait for.
    assert!(
        !harness
            .get_by_label("Ask Brand asset maker")
            .accesskit_node()
            .is_disabled()
    );
}

#[test]
fn invoke_asks_the_agent_with_the_selection_and_never_mutates() {
    let mut harness = brand_harness();
    click_row(&mut harness, "Primary logo");
    harness.state_mut().taken();
    harness.get_by_label("Ask Brand asset maker").click();
    harness.run_ok();
    let out = harness.state_mut().taken();
    assert_eq!(
        out.invokes,
        [InvokeRequest {
            agent: "brand-asset-maker".into(),
            // Rendered from the picked asset: its title, and its rights
            // notes in the section since it has some.
            prompt: "Change Primary logo (Ours)".into(),
            template: "Change {{item.title}}{{#item.rights_notes}} ({{item.rights_notes}})\
                       {{/item.rights_notes}}"
                .into(),
            items: vec![LOGO.into()],
            // The detail view is bound to the picked asset: its button is
            // about that one.
            only: true,
            region: None,
            halo: None,
            ..Default::default()
        }]
    );
    assert!(out.submissions.is_empty());
    assert!(out.runs.is_empty());
    assert!(out.errors.is_empty(), "{:?}", out.errors);
}

#[test]
fn create_emits_create_item_then_selects_the_result_once_confirmed() {
    let mut harness = brand_harness();
    harness.get_by_label("New brand asset").click();
    harness.run_ok();
    let out = harness.state_mut().taken();
    assert_eq!(out.submissions.len(), 1);
    assert_eq!(out.submissions[0].pack, "ctl.create");
    let create = out.submissions[0].mutations[0].clone();
    assert!(matches!(&create, Mutation::CreateItem { kind, .. } if kind == "brand_asset"));
    // The host applies it, then says what it made.
    let state = harness.state_mut();
    state.host.apply(&create);
    let key = state
        .host
        .items
        .keys()
        .find(|key| key.starts_with("brand_asset/new-"))
        .cloned()
        .unwrap();
    assert!(!state.view.item_created("agent", &key));
    assert!(state.view.item_created("brand_asset", &key));
    harness.run_ok();
    assert_eq!(selected(&harness), [key]);
}

#[test]
fn a_created_item_stays_selected_until_the_list_that_feeds_it_changes() {
    // Live run 8: the host says what it made before the lists come back
    // with it; reconciled against the old lists, the selection went back
    // to the first item.
    let mut harness = brand_harness();
    harness.get_by_label("New brand asset").click();
    harness.run_ok();
    harness.state_mut().taken();
    let made = "brand_asset/fresh";
    assert!(harness.state_mut().view.item_created("brand_asset", made));
    harness.run_ok();
    assert_eq!(selected(&harness), [made]);
    // While the lists are pending it waits for them.
    let state = harness.state_mut();
    state.host.pending = true;
    state.view.refresh();
    harness.run_ok();
    assert_eq!(selected(&harness), [made]);
    harness.state_mut().host.pending = false;
    // The lists come back with it: it stays, and is reconciled as usual
    // from then on.
    let state = harness.state_mut();
    let mut fresh = state.host.items[LOGO].clone();
    fresh.key = made.to_owned();
    state.host.items.insert(made.to_owned(), fresh);
    state.view.refresh();
    harness.run_ok();
    assert_eq!(selected(&harness), [made]);
    // Made, but the lists come back without it (another change, or it is
    // filtered out): the selection is reconciled, to the first.
    harness.get_by_label("New brand asset").click();
    harness.run_ok();
    harness.state_mut().taken();
    assert!(
        harness
            .state_mut()
            .view
            .item_created("brand_asset", "brand_asset/hidden")
    );
    harness.run_ok();
    assert_eq!(selected(&harness), ["brand_asset/hidden"]);
    let state = harness.state_mut();
    state
        .host
        .apply(&Mutation::DeleteItem { item: LOGO.into() });
    state.view.refresh();
    harness.run_ok();
    // The first in the list, which `fresh` now is.
    assert_eq!(selected(&harness), [made]);
}

#[test]
fn a_derived_kind_gets_a_create_button_only_if_its_policy_allows() {
    let mut host = FakeHost::brand();
    host.policies
        .insert("brand_asset".into(), EditPolicy::Locked);
    let harness = panel_harness(brand_view(None), host, egui::vec2(1000.0, 800.0));
    assert!(
        harness
            .get_by_label("New brand asset")
            .accesskit_node()
            .is_disabled()
    );
    assert!(harness.query_by_label_contains("is locked").is_some());
}

#[test]
fn an_unmade_picture_says_not_made_yet_in_the_table() {
    let mut host = FakeHost::brand();
    host.items
        .get_mut(HONOLULU)
        .unwrap()
        .parts
        .iter_mut()
        .for_each(|part| part.status = PartStatus::Pending);
    let harness = panel_harness(brand_view(None), host, egui::vec2(1000.0, 800.0));
    // Table cells are painted, so the proof is in the cell text helper.
    let item = &harness.state().host.items[LOGO];
    assert_eq!(
        crate::views::cell_text(item, "part_status:content"),
        "not made yet"
    );
    let item = &harness.state().host.items[HONOLULU];
    assert_eq!(
        crate::views::cell_text(item, "part_status:content"),
        "being made"
    );
}

#[test]
fn a_component_this_build_cannot_draw_says_so_inline() {
    let yaml = BRAND.replace("view.item_card", "view.image_canvas");
    // A build without the canvas.
    let mut registry = Registry::new();
    for view in crate::views::builtin() {
        if view.id() != "view.image_canvas" {
            registry.add_view(view);
        }
    }
    for pack in crate::packs::builtin() {
        registry.add_pack(pack);
    }
    let harness = panel_harness(
        view_with(&yaml, None, registry),
        FakeHost::brand(),
        egui::vec2(1000.0, 800.0),
    );
    assert!(
        harness
            .query_by_label_contains("this build cannot draw view.image_canvas")
            .is_some()
    );
    // The rest of the panel still works.
    assert!(harness.text_input("Honolulu shoreline reference").is_some());
}

#[test]
fn a_row_of_a_list_with_nothing_to_do_on_a_click_asks_the_host_to_open_it() {
    // Live run 11's Build Progress: its tasks' rows did nothing clicked.
    let yaml = r#"
panel_id: progress
title: "Progress"
layout: { single: assets }
components:
  - slot: assets
    component: view.table
    bind: { items: [brand_asset] }
"#;
    let mut harness = panel_harness(
        view_of(yaml, None),
        FakeHost::brand(),
        egui::vec2(800.0, 600.0),
    );
    click_row(&mut harness, "Primary logo");
    assert_eq!(harness.state_mut().taken().opens, ["brand_asset/logo"]);
    // A list whose click picks something opens nothing.
    let mut harness = brand_harness();
    click_row(&mut harness, "Primary logo");
    assert!(harness.state_mut().taken().opens.is_empty());
}

/// A list of systems, and the picked one's tuning through its link, with
/// the button that makes one where there is none.
const WORKSHOP: &str = r#"
panel_id: workshop
title: Workshop
layout: { split: { direction: horizontal, a: systems, b: tuning } }
selections:
  system: { kind: system, cardinality: one, default: first }
components:
  - slot: systems
    component: view.table
    bind: { items: [system] }
    controllers: [{ pack: ctl.select, into: system }]
  - slot: tuning
    component: view.field_grid
    bind: { item: $system.tuning }
    controllers: [{ pack: ctl.create, kind: tuning, link: $system.tuning }]
"#;

/// Physics with its tuning, spells with none; a tuning item already has
/// the id the spells' would take first.
fn workshop() -> Harness<'static, Bench> {
    let mut host = FakeHost::default();
    let mut physics = item("system", "physics", json!({"name": "Physics"}));
    physics
        .refs
        .insert("tuning".into(), vec!["tuning/physics-tuning".into()]);
    for one in [
        physics,
        item("system", "spells", json!({"name": "Spells"})),
        item("tuning", "physics-tuning", json!({"gravity": 0.5})),
        item("tuning", "spells-tuning", json!({"gravity": 9})),
    ] {
        host.items.insert(one.key.clone(), one);
    }
    panel_harness(view_of(WORKSHOP, None), host, egui::vec2(1000.0, 800.0))
}

#[test]
fn a_picked_item_with_nothing_linked_is_given_one_made_and_linked_in_one_change() {
    let mut harness = workshop();
    // Physics has its tuning: nothing to add.
    assert!(harness.query_by_label("Add tuning").is_none());
    // Spells has none: the button makes one and links it, together, under
    // an id of its own.
    click_row(&mut harness, "Spells");
    harness.get_by_label("Add tuning").click();
    harness.run_ok();
    let out = harness.state_mut().taken();
    assert_eq!(out.submissions.len(), 1);
    assert_eq!(out.submissions[0].pack, "ctl.create");
    let made = &out.submissions[0].mutations;
    assert!(
        matches!(&made[0], Mutation::CreateItem { kind, id, .. }
            if kind == "tuning" && id.as_deref() == Some("spells-tuning-2")),
        "{made:?}"
    );
    assert_eq!(
        made[1],
        Mutation::AddLink {
            from: "system/spells".into(),
            link: "tuning".into(),
            to: "tuning/spells-tuning-2".into(),
        }
    );
    assert_eq!(made.len(), 2);
    // Linked, the button is gone.
    let state = harness.state_mut();
    state.host.apply(&made[0]);
    let spells = state.host.items.get_mut("system/spells").unwrap();
    spells
        .refs
        .insert("tuning".into(), vec!["tuning/spells-tuning-2".into()]);
    state.view.refresh();
    harness.run_ok();
    assert!(harness.query_by_label("Add tuning").is_none());
}

#[test]
fn a_create_button_whose_link_is_no_link_says_so_and_a_label_of_its_own_is_kept() {
    let odd = WORKSHOP.replace("link: $system.tuning }", "link: tuning }");
    let harness = panel_harness(
        view_of(&odd, None),
        FakeHost::default(),
        egui::vec2(1000.0, 800.0),
    );
    assert!(
        harness
            .query_by_label("This button's link names no link of a picked item")
            .is_some()
    );
    let named = WORKSHOP.replace(
        "link: $system.tuning }",
        "link: $system.tuning, label: Tune it }",
    );
    let mut host = FakeHost::default();
    let spells = item("system", "spells", json!({"name": "Spells"}));
    host.items.insert(spells.key.clone(), spells);
    let harness = panel_harness(view_of(&named, None), host, egui::vec2(1000.0, 800.0));
    assert!(harness.query_by_label("Tune it").is_some());
}

/// A list of beats, and the frames the picked one holds in its `frames`.
const HELD: &str = r#"
panel_id: board
title: Board
layout: { split: { direction: horizontal, a: beats, b: frames } }
selections:
  beat: { kind: beat, cardinality: one, default: first }
components:
  - slot: beats
    component: view.table
    bind: { items: [beat] }
    controllers: [{ pack: ctl.select, into: beat }]
  - slot: frames
    component: view.table
    bind: { linked: [$beat, frames] }
    controllers: [{ pack: ctl.create, kind: frame, link: $beat.frames }]
"#;

/// The opening beat with one frame, the ending with one of its own; a
/// beat's `frames` taking many when `many`.
fn board(many: bool) -> FakeHost {
    let mut host = FakeHost::default();
    let frames = match many {
        true => json!({"type": "array", "items": {"type": "string", "format": "ref:frame"}}),
        false => json!({"type": "string", "format": "ref:frame"}),
    };
    host.schemas.insert(
        "beat".into(),
        json!({"properties": {"name": {"type": "string"}, "frames": frames}}),
    );
    let mut opening = item("beat", "opening", json!({"name": "Opening"}));
    let held = vec!["frame/opening-frames".into()];
    opening.refs.insert("frames".into(), held);
    let mut wide = item("frame", "opening-frames", json!({"name": "Wide"}));
    wide.refs.insert("beat".into(), vec!["beat/opening".into()]);
    let mut close = item("frame", "close", json!({"name": "Close"}));
    close.refs.insert("beat".into(), vec!["beat/ending".into()]);
    let ending = item("beat", "ending", json!({"name": "Ending"}));
    for one in [opening, ending, wide, close] {
        host.items.insert(one.key.clone(), one);
    }
    host
}

#[test]
fn a_link_to_many_keeps_its_button_once_the_picked_item_links_to_something() {
    // The compiler's own list of a beat's frames lost its New button at
    // the first frame: a second could never be made.
    let size = egui::vec2(1000.0, 800.0);
    let mut harness = panel_harness(view_of(HELD, None), board(true), size);
    click_row(&mut harness, "Opening");
    assert!(harness.query_by_label("Add frames").is_none());
    harness.get_by_label("New frame").click();
    harness.run_ok();
    let out = harness.state_mut().taken();
    let made = &out.submissions[0].mutations;
    assert!(
        matches!(&made[0], Mutation::CreateItem { kind, id, .. }
            if kind == "frame" && id.as_deref() == Some("opening-frames-2")),
        "{made:?}"
    );
    assert_eq!(
        made[1..],
        [Mutation::AddLink {
            from: "beat/opening".into(),
            link: "frames".into(),
            to: "frame/opening-frames-2".into(),
        }]
    );
    // A link that holds one frame has its one: nothing to add, until a
    // beat with none is picked.
    let mut harness = panel_harness(view_of(HELD, None), board(false), size);
    click_row(&mut harness, "Opening");
    assert!(harness.query_by_label("New frame").is_none());
    assert!(harness.query_by_label("Add frames").is_none());
    click_row(&mut harness, "Ending");
    assert!(harness.query_by_label("Add frames").is_some());
    // With no beat picked there is nothing to link a frame from.
    let unpicked = HELD.replace("default: first", "default: none");
    let harness = panel_harness(view_of(&unpicked, None), board(true), size);
    assert!(harness.query_by_label("New frame").is_none());
}

/// A list of beats, and the frames that point at the picked one by their
/// own `beat`.
const POINTING: &str = r#"
panel_id: board
title: Board
layout: { split: { direction: horizontal, a: beats, b: frames } }
selections:
  beat: { kind: beat, cardinality: one, default: none }
  frame: { kind: frame, default: none }
components:
  - slot: beats
    component: view.table
    bind: { items: [beat] }
    controllers: [{ pack: ctl.select, into: beat }]
  - slot: frames
    component: view.table
    bind: { items: [frame, { beat: $beat }] }
    controllers:
      - { pack: ctl.select, into: frame }
      - { pack: ctl.create, kind: frame, select: frame, links: { beat: $beat } }
"#;

#[test]
fn a_list_of_what_points_at_the_picked_item_follows_the_pick_and_its_new_item_points_at_it() {
    let size = egui::vec2(1000.0, 800.0);
    let mut harness = panel_harness(view_of(POINTING, None), board(true), size);
    let row = |harness: &Harness<'static, Bench>, title: &str| {
        harness
            .query_by_role_and_label(Role::Button, title)
            .is_some()
    };
    // Nothing picked: the list says to pick, and there is nothing a new
    // frame could point at.
    assert!(harness.query_by_label("Select a beat").is_some());
    assert!(harness.query_by_label("New frame").is_none());
    // The picked beat's frames, and no other's.
    click_row(&mut harness, "Opening");
    assert!(row(&harness, "Wide") && !row(&harness, "Close"));
    click_row(&mut harness, "Ending");
    assert!(row(&harness, "Close") && !row(&harness, "Wide"));
    // A new frame is made under an id of its own and points at the pick.
    harness.get_by_label("New frame").click();
    harness.run_ok();
    let out = harness.state_mut().taken();
    assert_eq!(out.submissions.len(), 1);
    let made = out.submissions[0].mutations.clone();
    assert!(
        matches!(&made[0], Mutation::CreateItem { kind, id, .. }
            if kind == "frame" && id.as_deref() == Some("ending-frame")),
        "{made:?}"
    );
    assert_eq!(
        made[1..],
        [Mutation::AddLink {
            from: "frame/ending-frame".into(),
            link: "beat".into(),
            to: "beat/ending".into(),
        }]
    );
    // Made and linked, it is listed with the pick's frames and selected;
    // the next takes the next id.
    let state = harness.state_mut();
    state.host.apply(&made[0]);
    let new = state.host.items.get_mut("frame/ending-frame").unwrap();
    new.fields.insert("name".into(), json!("Two shot"));
    new.refs.insert("beat".into(), vec!["beat/ending".into()]);
    assert!(state.view.item_created("frame", "frame/ending-frame"));
    harness.run_ok();
    assert!(row(&harness, "Two shot") && row(&harness, "Close"));
    let picked = harness.state().view.view_state().selected("frame").to_vec();
    assert_eq!(picked, ["frame/ending-frame"]);
    harness.get_by_label("New frame").click();
    harness.run_ok();
    let out = harness.state_mut().taken();
    assert!(
        matches!(&out.submissions[0].mutations[0], Mutation::CreateItem { id, .. }
            if id.as_deref() == Some("ending-frame-2")),
        "{out:?}"
    );
}

#[test]
fn a_create_button_whose_links_name_no_pick_says_so() {
    let odd = POINTING.replace("links: { beat: $beat }", "links: { beat: beat/opening }");
    let mut harness = panel_harness(view_of(&odd, None), board(true), egui::vec2(1000.0, 800.0));
    click_row(&mut harness, "Opening");
    assert!(
        harness
            .query_by_label("This button's links name no picked item")
            .is_some()
    );
}

#[test]
fn a_file_s_open_button_reaches_the_host_as_the_file_s_place_in_the_project() {
    let yaml = "panel_id: files\ntitle: Files\nlayout: { single: main }\ncomponents:\n  - slot: main\n    component: view.file\n    bind: { item: brand_asset/honolulu, asset: content }\n";
    let mut harness = panel_harness(
        view_of(yaml, None),
        FakeHost::brand(),
        egui::vec2(600.0, 400.0),
    );
    assert!(harness.state_mut().taken().open_files.is_empty());
    harness
        .get_by_role_and_label(egui::Role::Button, crate::views::file::OPEN)
        .click();
    harness.run_ok();
    assert_eq!(
        harness.state_mut().taken().open_files,
        ["assets/honolulu.png"]
    );
}
