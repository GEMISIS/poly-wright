use panel_spec::slice::{ModelSlice, MutationKind};
use panel_spec::{EditPolicy, Mutation};
use serde_json::{Map, json};

use super::*;
use crate::tests::item;

#[test]
fn a_policy_refuses_with_a_reason_a_person_can_act_on() {
    assert_eq!(
        refusal(EditPolicy::Authored, MutationKind::SetField, "X"),
        None
    );
    assert_eq!(
        refusal(EditPolicy::Derived, MutationKind::SetField, "This report").as_deref(),
        Some("This report is derived: change what it is made from instead")
    );
    assert_eq!(
        refusal(EditPolicy::Referenced, MutationKind::SetField, "This link").as_deref(),
        Some("This link points at something outside: edit it there")
    );
    assert_eq!(
        refusal(EditPolicy::Locked, MutationKind::AddLink, "This file").as_deref(),
        Some("This file is locked")
    );
    // What the policy permits is not refused.
    assert_eq!(
        refusal(EditPolicy::Derived, MutationKind::AddLink, "X"),
        None
    );
    assert_eq!(
        refusal(EditPolicy::Locked, MutationKind::Annotate, "X"),
        None
    );
}

#[test]
fn the_items_a_slice_is_bound_to_are_its_keys() {
    let one = item("k", "a", json!({}));
    let two = item("k", "b", json!({}));
    assert_eq!(
        bound_items(&ModelSlice::Item { item: one.clone() }),
        ["k/a"]
    );
    assert_eq!(
        bound_items(&ModelSlice::Asset {
            item: one.clone(),
            slot: "s".into()
        }),
        ["k/a"]
    );
    assert_eq!(
        bound_items(&ModelSlice::Collection {
            items: vec![one.clone(), two]
        }),
        ["k/a", "k/b"]
    );
    assert_eq!(
        bound_items(&ModelSlice::Field {
            item: "k/c".into(),
            path: "/x".into(),
            value: json!(1)
        }),
        ["k/c"]
    );
    for slice in [
        ModelSlice::Empty {
            hint: String::new(),
        },
        ModelSlice::Pending,
        ModelSlice::Log {
            entries: Vec::new(),
        },
        ModelSlice::Value { value: json!(1) },
    ] {
        assert!(bound_items(&slice).is_empty());
    }
}

#[test]
fn only_a_slice_about_one_item_has_a_single_item() {
    let one = item("k", "a", json!({}));
    assert_eq!(
        single_item(&ModelSlice::Item { item: one.clone() })
            .unwrap()
            .0
            .key,
        "k/a"
    );
    assert!(
        single_item(&ModelSlice::Asset {
            item: one,
            slot: "s".into()
        })
        .is_some()
    );
    assert!(single_item(&ModelSlice::Pending).is_none());
}

#[test]
fn an_output_with_nothing_in_it_is_empty() {
    assert!(PackOutput::default().is_empty());
    let busy = PackOutput {
        mutations: vec![Mutation::CreateItem {
            kind: "k".into(),
            id: None,
            fields: Map::new(),
        }],
        ..PackOutput::default()
    };
    assert!(!busy.is_empty());
}

#[test]
fn a_pack_that_does_nothing_draws_nothing_and_emits_nothing() {
    let pack = NoPack;
    assert_eq!(pack.id(), "");
    let theme = crate::theme::Theme::default();
    let host = crate::tests::FakeHost::brand();
    let decls = std::collections::BTreeMap::new();
    let attached = panel_spec::PackRef::new("ctl.none");
    let _harness = crate::tests::ui_harness(
        panel_spec::slice::ViewState::default(),
        egui::vec2(200.0, 100.0),
        move |ui, state| {
            let cx = PackCx {
                linked: None,
                theme: &theme,
                host: &host,
                instance: "i",
                id: egui::Id::unique("p"),
                attached: &attached,
                decls: &decls,
                binding: None,
                props: crate::tests::no_props(),
                playback: Default::default(),
                scope: &crate::pack::NoScope,
            };
            let slice = ModelSlice::Pending;
            assert!(!pack.has_affordances(&cx, &slice));
            assert!(pack.affordances(ui, &cx, state, &slice).is_empty());
            assert!(
                pack.handle_input(&cx, state, &slice, &crate::view::ViewResponse::default())
                    .is_empty()
            );
            let mut needs = crate::view::ViewNeeds::default();
            pack.configure(&attached, &mut needs);
            assert_eq!(needs, crate::view::ViewNeeds::default());
        },
    );
}
