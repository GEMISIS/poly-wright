//! Feeding a run: its context spec resolved at pinned versions, its scope,
//! and the desk and tools a dispatch is given.

use polywright_context::registry::FindQuery;
use polywright_context::testing::Seed;
use serde_json::json;

use super::*;
use crate::tests::kinds::*;
use crate::tests::support::*;

fn unit() -> Unit {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    let mut ana = item("character/ana");
    ana.fields.insert("name".to_owned(), json!("Ana"));
    rig.store.inner.save_item(&ana).unwrap();
    rig.unit()
}

fn keys(fed: &Fed) -> Vec<&str> {
    fed.items.iter().map(|(key, _)| key.as_str()).collect()
}

#[test]
fn a_spec_feeds_the_items_it_names_once_each_at_their_versions() {
    let unit = unit();
    let store = unit.service.model();
    let spec = ContextSpec {
        ids: vec![
            "shot/opening".to_owned(),
            "shot/ghost".to_owned(),
            "not a key".to_owned(),
            "shot/opening".to_owned(),
        ],
        items: vec![ItemsQuery {
            kind: "character".to_owned(),
            filter: json!({"name": "Ana"}).as_object().cloned().unwrap(),
            limit: Some(5),
        }],
        linked: vec![
            LinkedQuery {
                item: "shot/opening".to_owned(),
                link: Some("characters".to_owned()),
            },
            LinkedQuery {
                item: "shot/opening".to_owned(),
                link: None,
            },
            LinkedQuery {
                item: "shot/ghost".to_owned(),
                link: None,
            },
        ],
        search: vec![FindQuery {
            kind: Some("attachment".to_owned()),
            ..FindQuery::default()
        }],
    };
    let fed = feed(store, &spec);
    assert_eq!(
        keys(&fed),
        [
            "shot/opening",
            "character/ana",
            "character/mira",
            "attachment/drop"
        ]
    );
    assert_eq!(fed.versions()["shot/opening"], 1);
    // Without a filter, every item of the kind.
    let all = ContextSpec {
        items: vec![ItemsQuery {
            kind: "character".to_owned(),
            ..ItemsQuery::default()
        }],
        ..ContextSpec::default()
    };
    assert_eq!(
        keys(&feed(store, &all)),
        ["character/ana", "character/mira"]
    );
    // At most so many.
    let mut many = Fed::default();
    for n in 0..MAX_FED + 3 {
        many.push(format!("shot/s{n}"), 1);
    }
    assert_eq!(many.items.len(), MAX_FED);
}
