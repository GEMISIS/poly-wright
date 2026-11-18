//! The context a press renders against: every name the panel can give,
//! `null` where it has no value now.

use std::collections::BTreeMap;

use panel_spec::slice::{ModelSlice, Region, SelectionValue, SliceItem, ViewState};
use panel_spec::spec::Cardinality;
use panel_spec::{Binding, ItemRef, PackRef, SelectionDecl, Source};
use serde_json::{Value, json};

use super::*;
use crate::tests::{FakeHost, item};

/// A scope over a few slots.
struct Slots(BTreeMap<String, ModelSlice>, Vec<SliceItem>);

impl Scope for Slots {
    fn item(&self, key: &str) -> Option<SliceItem> {
        self.1.iter().find(|item| item.key == key).cloned()
    }

    fn slot(&self, slot: &str) -> Option<ModelSlice> {
        self.0.get(slot).cloned()
    }

    fn slots(&self) -> Vec<String> {
        self.0.keys().cloned().collect()
    }
}

fn decl(kind: &str, cardinality: Cardinality) -> SelectionDecl {
    SelectionDecl {
        kind: Some(kind.to_owned()),
        cardinality,
        ..SelectionDecl::default()
    }
}

#[test]
fn an_item_has_its_keys_its_schema_fields_and_its_own_values() {
    let host = FakeHost::brand();
    let logo = item(
        "brand_asset",
        "logo",
        json!({"title": "Primary logo", "type": "logo", "extra": 1}),
    );
    let object = item_object(&host, &logo);
    assert_eq!(object["key"], "brand_asset/logo");
    assert_eq!(object["kind"], "brand_asset");
    assert_eq!(object["id"], "logo");
    assert_eq!(object["title"], "Primary logo");
    // Schema fields the item never set are there as null; its own values
    // outside the schema are there too.
    assert_eq!(object["rights_notes"], Value::Null);
    assert!(object.as_object().unwrap().contains_key("approved"));
    assert_eq!(object["extra"], 1);
    // A kind with no schema: the item's own values, and the keys.
    let odd = item("odd", "one", json!({"a": "b"}));
    let object = item_object(&host, &odd);
    assert_eq!(
        object,
        json!({"key": "odd/one", "kind": "odd", "id": "one", "a": "b"})
    );
}

#[test]
fn the_context_has_the_items_every_selection_and_every_slot() {
    let host = FakeHost::brand();
    let logo = item("brand_asset", "logo", json!({"title": "Primary logo"}));
    let icon = item("brand_asset", "icon", json!({"title": "App icon"}));
    let mut slots = BTreeMap::new();
    slots.insert(
        "details".to_owned(),
        ModelSlice::Item { item: logo.clone() },
    );
    slots.insert(
        "list".to_owned(),
        ModelSlice::Collection {
            items: vec![logo.clone(), icon.clone()],
        },
    );
    slots.insert(
        "name".to_owned(),
        ModelSlice::Field {
            item: logo.key.clone(),
            path: "/title".into(),
            value: json!("Primary logo"),
        },
    );
    slots.insert("empty".to_owned(), ModelSlice::Pending);
    let scope = Slots(slots, vec![logo.clone(), icon.clone()]);
    let mut decls = BTreeMap::new();
    decls.insert("asset".to_owned(), decl("brand_asset", Cardinality::One));
    decls.insert("many".to_owned(), decl("brand_asset", Cardinality::Many));
    decls.insert("none".to_owned(), decl("brand_asset", Cardinality::One));
    decls.insert(
        "area".to_owned(),
        SelectionDecl {
            of: Some("details".to_owned()),
            ..SelectionDecl::default()
        },
    );
    decls.insert(
        "blank".to_owned(),
        SelectionDecl {
            of: Some("details".to_owned()),
            ..SelectionDecl::default()
        },
    );
    let mut state = ViewState::default();
    state.select("asset", vec![logo.key.clone()]);
    state.select("many", vec![logo.key.clone(), icon.key.clone()]);
    state.selections.insert(
        "area".to_owned(),
        SelectionValue::Region(Region::Rect {
            x: 1.0,
            y: 2.0,
            w: 3.0,
            h: 4.0,
        }),
    );
    let own = ModelSlice::Item { item: icon.clone() };
    let subject = Subject {
        host: &host,
        scope: &scope,
        decls: &decls,
        state: &state,
        slice: &own,
    };
    // One item: `item` is it; the own slice is looked in first, the scope
    // after.
    let context = subject.context(std::slice::from_ref(&icon.key));
    assert_eq!(context["item"]["title"], "App icon");
    assert_eq!(context["items"].as_array().unwrap().len(), 1);
    assert_eq!(context["selection"]["asset"]["title"], "Primary logo");
    assert_eq!(context["selection"]["many"].as_array().unwrap().len(), 2);
    assert_eq!(context["selection"]["none"], Value::Null);
    assert_eq!(context["selection"]["area"]["shape"], "rect");
    assert_eq!(context["selection"]["blank"], Value::Null);
    assert_eq!(context["slot"]["details"]["title"], "Primary logo");
    assert_eq!(context["slot"]["list"].as_array().unwrap().len(), 2);
    assert_eq!(context["slot"]["name"], "Primary logo");
    assert_eq!(context["slot"]["empty"], Value::Null);
    // Two items, or none: `item` is null, `items` has them; one that is
    // nowhere is left out.
    let context = subject.context(&[
        logo.key.clone(),
        icon.key.clone(),
        "brand_asset/x".to_owned(),
    ]);
    assert_eq!(context["item"], Value::Null);
    assert_eq!(context["items"].as_array().unwrap().len(), 2);
    let context = subject.context(&[]);
    assert_eq!(context["item"], Value::Null);
    assert_eq!(context["items"], json!([]));
    // A collection as the own slice is looked in too.
    let list = ModelSlice::Collection {
        items: vec![logo.clone()],
    };
    let listed = Subject {
        slice: &list,
        ..subject
    };
    assert_eq!(
        listed.context(std::slice::from_ref(&logo.key))["item"]["title"],
        "Primary logo"
    );
}

#[test]
fn a_prompt_naming_a_field_the_item_has_no_value_for_renders_it_as_nothing() {
    // Pins what happens today: a field of the kind's schema the item never
    // set is in the context as null, so the name is defined and the render
    // goes through with an empty word and no notice. Only a name the kind
    // lacks refuses the render, naming it.
    let host = FakeHost::brand();
    let logo = item("brand_asset", "logo", json!({"title": "Primary logo"}));
    let context = json!({"item": item_object(&host, &logo)});
    assert_eq!(
        panel_spec::template::render(
            "Draw {{item.title}}, a {{item.rights_notes}} one.",
            &context
        )
        .unwrap(),
        "Draw Primary logo, a  one."
    );
    let refused = panel_spec::template::render("A {{item.nonesuch}} one.", &context).unwrap_err();
    assert!(refused.to_string().contains("item.nonesuch"));
}

#[test]
fn a_buttons_subject_is_its_item_its_bound_item_or_its_slice() {
    let logo = item("brand_asset", "logo", json!({}));
    let slice = ModelSlice::Item { item: logo.clone() };
    let mut state = ViewState::default();
    state.select("asset", vec!["brand_asset/icon".into()]);
    state.select(
        "more",
        vec!["brand_asset/logo".into(), "brand_asset/shore".into()],
    );
    let mut fixed = PackRef::new("ctl.invoke");
    fixed.params.insert("item".into(), json!("brand_asset/x"));
    assert_eq!(
        subject(&fixed, None, &state, &slice),
        (vec!["brand_asset/x".to_owned()], true)
    );
    let mut picked = PackRef::new("ctl.invoke");
    picked.params.insert("item".into(), json!("$asset"));
    assert_eq!(
        subject(&picked, None, &state, &slice),
        (vec!["brand_asset/icon".to_owned()], true)
    );
    let bound = Binding::new(Source::Item(ItemRef::Selection("asset".into())));
    let plain = PackRef::new("ctl.invoke");
    assert_eq!(
        subject(&plain, Some(&bound), &state, &slice),
        (vec!["brand_asset/logo".to_owned()], true)
    );
    let mut sliced = PackRef::new("ctl.invoke");
    sliced.params.insert("slice".into(), json!("$more"));
    let items = Binding::new(Source::Items {
        kind: "brand_asset".into(),
        filter: Default::default(),
    });
    assert_eq!(
        subject(&sliced, Some(&items), &state, &slice),
        (
            vec![
                "brand_asset/logo".to_owned(),
                "brand_asset/shore".to_owned()
            ],
            false
        )
    );
}
