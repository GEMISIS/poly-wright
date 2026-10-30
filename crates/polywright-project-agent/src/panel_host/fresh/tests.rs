//! Live run 8's New level, beside `Level 1: Pondside Hop`.

use std::sync::Arc;

use panel_spec::slice::{Actor, Origin};
use polywright_context::Envelope;
use polywright_core::item::ItemKey;
use serde_json::{Map, Value, json};

use super::*;
use crate::tests::support::{Rig, Unit};

fn fields(value: Value) -> Map<String, Value> {
    serde_json::from_value(value).unwrap()
}

/// A project with live run 8's level kind and its one level.
fn levels() -> Unit {
    let unit = Rig::new(Vec::new()).unit();
    let model = unit.service.model();
    let apply = |mutation| {
        let envelope = Envelope::new(mutation, Actor::User, Origin::System);
        model.apply(envelope).unwrap();
    };
    apply(Mutation::RegisterType {
        kind: "level".to_owned(),
        definition: json!({
            "name": "Level",
            "fields": {"type": "object", "properties": {
                "title": {"type": "string"},
                "level_number": {"type": "integer", "default": 1, "minimum": 1, "maximum": 3},
            }},
        }),
    });
    apply(Mutation::CreateItem {
        kind: "level".to_owned(),
        id: Some("level-1-pondside-hop".to_owned()),
        fields: fields(json!({"title": "Level 1: Pondside Hop", "level_number": 1})),
    });
    unit
}

/// What a New level button sends.
fn new_level() -> Mutation {
    Mutation::CreateItem {
        kind: "level".to_owned(),
        id: None,
        fields: fields(json!({"title": "Level 1", "level_number": 1})),
    }
}

#[test]
fn a_new_level_is_named_and_numbered_after_the_ones_there_are() {
    let unit = levels();
    let service = Arc::clone(&unit.service);
    service.submit("levels", "header[0]", CREATE, vec![new_level()]);
    let made = service
        .model()
        .backend()
        .load_items(&KindId::new("level").unwrap())
        .unwrap();
    let new = made
        .iter()
        .find(|item| item.id.0 != "level-1-pondside-hop")
        .expect("the new level");
    assert_eq!(new.fields["title"], "Level 2");
    assert_eq!(new.fields["level_number"], 2);
}

#[test]
fn only_a_new_button_s_item_is_made_fresh() {
    let unit = levels();
    let service = &unit.service;
    // Another pack's, one with an id of its own, and anything else, as
    // they were.
    assert_eq!(service.fresh_create("ctl.import", new_level()), new_level());
    let named = Mutation::CreateItem {
        kind: "level".to_owned(),
        id: Some("two".to_owned()),
        fields: fields(json!({"title": "Level 1"})),
    };
    assert_eq!(service.fresh_create(CREATE, named.clone()), named);
    let delete = Mutation::DeleteItem {
        item: ItemKey::parse("level/two").unwrap().to_string(),
    };
    assert_eq!(service.fresh_create(CREATE, delete.clone()), delete);
    // A kind there is no schema for, or none at all, as it was.
    let ghost = Mutation::CreateItem {
        kind: "ghost".to_owned(),
        id: None,
        fields: fields(json!({"title": "Ghost 1"})),
    };
    assert_eq!(service.fresh_create(CREATE, ghost.clone()), ghost);
}
