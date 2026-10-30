use leviath_core::mime::MimeRegistry;
use panel_spec::model::ModelInfo;
use panel_spec::path::ProjectPath;
use panel_spec::slice::Mutation;
use serde_json::json;

use super::*;
use crate::fixture_tests::{character, create, env, fields, memory, project};
use crate::item::PartRef;
use crate::store::OnDuplicate;

fn record(kind: &str, id: &str, value: Value) -> ItemRecord {
    let mut record = ItemRecord::new(
        crate::kind::KindId::new(kind).unwrap(),
        crate::ids::ItemId(id.into()),
    );
    record.fields = fields(value);
    record
}

#[test]
fn names_are_compared_as_trigrams_of_their_words() {
    assert_eq!(normalize("  Mira-Vale, the 2nd! "), "mira vale the 2nd");
    assert_eq!(similarity("Mira Vale", "mira  vale!"), 1.0);
    assert!(similarity("Harbor at dusk", "Harbour at dusk") > 0.8);
    assert!(similarity("Mira", "Tomas") < 0.2);
    assert_eq!(similarity("", "x"), similarity("x", ""));
    assert_eq!(
        name_of(&record("note", "a", json!({"title": "  T "}))),
        Some("T".into())
    );
    assert_eq!(
        name_of(&record("note", "a", json!({"name": " ", "label": "L"}))),
        Some("L".into())
    );
    assert_eq!(name_of(&record("note", "a", json!({}))), None);
}

#[test]
fn near_duplicates_are_found_by_name_or_by_their_fields() {
    let store = memory();
    let catalog = store.catalog().unwrap();
    let existing = vec![
        record("note", "a", json!({"title": "Harbor at dusk"})),
        record(
            "note",
            "b",
            json!({"title": "Other", "a": "1", "b": "2", "c": "3", "d": "4"}),
        ),
        record(
            "note",
            "c",
            json!({"title": "Else", "a": "1", "b": "9", "c": "3"}),
        ),
        record("shot", "s", json!({"title": "Harbor at dusk"})),
        {
            let mut gone = record("note", "d", json!({"title": "Harbor at dusk"}));
            gone.tombstone = Some(crate::item::ItemKey::parse("note/a").unwrap());
            gone
        },
    ];
    let new = record(
        "note",
        "n",
        json!({"title": "Harbour at dusk", "a": "1", "b": "2", "c": "3", "d": "4", "z": null}),
    );
    let found = duplicates(&new, &catalog, &existing);
    let keys: Vec<&str> = found.iter().map(|c| c.existing.as_str()).collect();
    assert_eq!(keys, ["note/a", "note/b"]);
    assert!(!found[1].exact);
    assert_eq!(found[1].agree, ["a", "b", "c", "d"]);
    assert_eq!(found[1].differ, ["title"]);
    assert!(matches!(found[0].evidence[0], Evidence::Name { .. }));
    // The same file is an exact match.
    let bytes = b"same".to_vec();
    let part = PartRef::detect(
        "frame",
        ProjectPath::new("a.txt").unwrap(),
        bytes,
        &MimeRegistry::builtin(),
    );
    let mut with_file = record("shot", "t", json!({"title": "Unrelated"}));
    with_file.parts.push(part.clone());
    let mut had = record("shot", "u", json!({"title": "Other"}));
    had.parts.push(part);
    let found = duplicates(&with_file, &catalog, &[had]);
    assert!(found[0].exact);
    assert!(matches!(found[0].evidence[0], Evidence::Sha256 { .. }));
}

#[test]
fn the_registry_describes_kinds_counts_and_links() {
    let store = memory();
    character(&store, "mira", "Mira");
    character(&store, "tomas", "Tomas");
    create(&store, "shot", "s1", json!({"title": "One"})).unwrap();
    store
        .apply(env(Mutation::AddLink {
            from: "shot/s1".into(),
            link: "cast".into(),
            to: "character/mira".into(),
        }))
        .unwrap();
    store
        .apply(env(Mutation::AddLink {
            from: "shot/s1".into(),
            link: "related_to".into(),
            to: "character/tomas".into(),
        }))
        .unwrap();
    let registry = store.describe_registry().unwrap();
    let character = registry.kinds.iter().find(|k| k.id == "character").unwrap();
    assert_eq!(character.count, 2);
    assert_eq!(character.identity, ["name"]);
    assert!(!character.core);
    assert_eq!(character.parts[0].name, "sheet");
    assert_eq!(character.refs[0].kind.as_deref(), Some("character"));
    let file = registry.kinds.iter().find(|k| k.id == "file").unwrap();
    assert!(file.core);
    let note = registry.kinds.iter().find(|k| k.id == "note").unwrap();
    assert!(note.internal);
    let cast = registry
        .links
        .iter()
        .find(|l| l.from == "shot" && l.link == "cast")
        .unwrap();
    assert_eq!((cast.to.as_str(), cast.count), ("character", 1));
    let related = registry
        .links
        .iter()
        .find(|l| l.link == "related_to")
        .unwrap();
    assert_eq!((related.to.as_str(), related.count), ("character", 1));
    // A link to any kind with none made yet shows as `*`.
    assert!(
        registry
            .links
            .iter()
            .any(|l| l.from == "collection" && l.to == "*")
    );
    let json = serde_json::to_value(&registry).unwrap();
    assert!(json["kinds"].is_array());
}

#[test]
fn items_are_found_by_kind_identity_name_and_fingerprint() {
    let p = project();
    let store = &p.store;
    create(
        store,
        "character",
        "mira",
        json!({"name": "Mira Vale", "role": "lead"}),
    )
    .unwrap();
    create(
        store,
        "character",
        "tomas",
        json!({"name": "Tomas", "role": "lead"}),
    )
    .unwrap();
    create(store, "shot", "s1", json!({"title": "Opening"})).unwrap();
    p.file("a.png", &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    store
        .apply(env(Mutation::SetAsset {
            item: "shot/s1".into(),
            slot: "frame".into(),
            path: "a.png".into(),
        }))
        .unwrap();
    let find = |query: FindQuery| -> Vec<String> {
        store
            .find_items(&query)
            .unwrap()
            .into_iter()
            .map(|f| f.key)
            .collect()
    };
    assert_eq!(find(FindQuery::default()).len(), 3);
    assert_eq!(
        find(FindQuery {
            kind: Some("character".into()),
            identity: Some(fields(json!({"role": "lead"}))),
            limit: Some(1),
            ..FindQuery::default()
        }),
        ["character/mira"]
    );
    assert_eq!(
        find(FindQuery {
            name_like: Some("mira".into()),
            ..FindQuery::default()
        }),
        ["character/mira"]
    );
    assert_eq!(
        find(FindQuery {
            name_like: Some("Openin".into()),
            ..FindQuery::default()
        }),
        ["shot/s1"]
    );
    let sha = leviath_core::mime::sha256_hex(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    assert_eq!(
        find(FindQuery {
            sha256: Some(sha.clone()),
            ..FindQuery::default()
        }),
        ["shot/s1"]
    );
    let duplicates = store
        .duplicates(&record("character", "x", json!({"name": "Mira Vale"})))
        .unwrap();
    assert_eq!(duplicates[0].existing, "character/mira");
    // Merged items are not found.
    store
        .apply(
            env(Mutation::CreateItem {
                kind: "character".into(),
                id: Some("mira2".into()),
                fields: fields(json!({"name": "Mira Vale!"})),
            })
            .on_duplicate(OnDuplicate::CreateAnyway),
        )
        .unwrap();
    store
        .apply(env(Mutation::MergeItems {
            survivor: "character/mira".into(),
            duplicate: "character/mira2".into(),
        }))
        .unwrap();
    assert_eq!(
        find(FindQuery {
            kind: Some("character".into()),
            ..FindQuery::default()
        })
        .len(),
        2
    );
    let items = p.root().join(".polywright/items");
    std::fs::remove_dir_all(&items).unwrap();
    std::fs::write(&items, "x").unwrap();
    assert!(store.find_items(&FindQuery::default()).is_err());
    assert!(store.describe_registry().is_err());
    assert!(store.duplicates(&record("note", "a", json!({}))).is_err());
    let kinds = p.root().join(".polywright/kinds");
    std::fs::remove_dir_all(&kinds).unwrap();
    std::fs::write(&kinds, "x").unwrap();
    assert!(store.find_items(&FindQuery::default()).is_err());
    assert!(store.describe_registry().is_err());
    assert!(store.duplicates(&record("note", "a", json!({}))).is_err());
}

#[test]
fn a_store_tells_a_spec_s_validator_about_its_model() {
    let store = memory();
    character(&store, "mira", "Mira");
    let info = ModelInfo::kind(&store, "character").unwrap();
    assert_eq!(info.parts["sheet"], "image/*");
    assert_eq!(info.links["friends"].target.as_deref(), Some("character"));
    assert_eq!(info.record.field("/age"), Some(Shape::Number));
    let sealed = ModelInfo::kind(&store, "sealed").unwrap();
    assert_eq!(sealed.policy, EditPolicy::Locked);
    assert_eq!(ModelInfo::kind(&store, "nope"), None);
    assert!(store.kind_ids().contains(&"character".to_owned()));
    assert_eq!(
        store.item_kind("character/mira").as_deref(),
        Some("character")
    );
    assert_eq!(store.item_kind("character/zed"), None);
    assert_eq!(store.item_kind("zed"), None);
    assert_eq!(store.item_keys(), ["character/mira"]);
    // A store that can't be read knows of nothing.
    let p = project();
    let kinds = p.root().join(".polywright/kinds");
    std::fs::remove_dir_all(&kinds).unwrap();
    std::fs::write(&kinds, "x").unwrap();
    assert!(p.store.kind_ids().is_empty());
    assert_eq!(ModelInfo::kind(&p.store, "file"), None);
    let items = p.root().join(".polywright/items");
    std::fs::write(&items, "x").unwrap();
    assert!(p.store.item_keys().is_empty());
}

#[test]
fn a_schema_reads_as_the_shape_its_values_have() {
    let schema = json!({"type": "object", "properties": {
        "name": {"type": "string"},
        "bio": {"type": "string", "format": "textarea"},
        "notes": {"type": "string", "format": "markdown"},
        "home": {"type": "string", "format": "ref:location"},
        "n": {"type": "integer"},
        "x": {"type": "number"},
        "on": {"type": "boolean"},
        "role": {"enum": ["a", "b", 3]},
        "tags": {"type": "array", "items": {"type": "string"}},
        "list": {"type": "array"},
        "size": {"properties": {"w": {"type": "number"}}},
        "blob": {"type": "object"},
        "any": {},
    }});
    let shape = shape_of(Some(&schema));
    let field = |name: &str| shape.field(&format!("/{name}")).unwrap();
    assert_eq!(field("name"), Shape::Text);
    assert_eq!(field("bio"), Shape::Document);
    assert_eq!(field("notes"), Shape::Document);
    assert_eq!(field("home"), Shape::ItemRef(Some("location".into())));
    assert_eq!(field("n"), Shape::Number);
    assert_eq!(field("x"), Shape::Number);
    assert_eq!(field("on"), Shape::Bool);
    assert_eq!(field("role"), Shape::Enum(vec!["a".into(), "b".into()]));
    assert_eq!(field("tags"), Shape::collection(Shape::Text));
    assert_eq!(field("list"), Shape::collection(Shape::Any));
    assert_eq!(shape.field("/size/w"), Some(Shape::Number));
    assert_eq!(field("blob"), Shape::any_record());
    assert_eq!(field("any"), Shape::Any);
    assert_eq!(shape_of(None), Shape::any_record());
    assert_eq!(
        shape_of(Some(&json!({"type": "object", "properties": 3}))),
        Shape::Record(Default::default())
    );
}

#[test]
fn exact_candidates_come_before_near_ones() {
    let store = memory();
    let catalog = store.catalog().unwrap();
    let existing = vec![
        record("character", "near", json!({"name": "Mira Vale"})),
        record(
            "character",
            "same",
            json!({"name": "Mira Vale!", "role": null}),
        ),
    ];
    let new = record(
        "character",
        "new",
        json!({"name": "Mira Vale!", "role": "lead"}),
    );
    let found = duplicates(&new, &catalog, &existing);
    let keys: Vec<&str> = found.iter().map(|c| c.existing.as_str()).collect();
    assert_eq!(keys, ["character/same", "character/near"]);
    assert!(found[0].exact && !found[1].exact);
    // A field one side left null neither agrees nor differs.
    assert_eq!(found[0].agree, ["name"]);
    assert!(found[0].differ.is_empty());
}

#[test]
fn a_nameless_item_is_found_by_its_id() {
    let store = memory();
    create(&store, "shot", "harbor-dusk", json!({})).unwrap();
    let found = store
        .find_items(&FindQuery {
            name_like: Some("harbor dusk".into()),
            ..FindQuery::default()
        })
        .unwrap();
    assert_eq!(found[0].key, "shot/harbor-dusk");
    assert_eq!(found[0].name, None);
}

#[test]
fn an_item_that_cannot_be_read_has_no_kind() {
    let p = project();
    character(&p.store, "mira", "Mira");
    let file = p.root().join(".polywright/items/character/mira.yaml");
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    assert_eq!(p.store.item_kind("character/mira"), None);
}

#[test]
fn an_item_with_other_files_and_no_name_is_no_candidate() {
    let store = memory();
    let catalog = store.catalog().unwrap();
    let registry = MimeRegistry::builtin();
    let part = |bytes: &[u8]| {
        PartRef::detect(
            "frame",
            ProjectPath::new("a.txt").unwrap(),
            bytes.to_vec(),
            &registry,
        )
    };
    let mut new = record("shot", "n", json!({"title": "Harbor"}));
    new.parts.push(part(b"one"));
    let mut other = record("shot", "o", json!({}));
    other.parts.push(part(b"two"));
    assert!(duplicates(&new, &catalog, &[other]).is_empty());
}

#[test]
fn a_store_tells_a_validator_what_an_agent_handles_and_what_a_file_is() {
    use crate::testing::Seed;
    let p = project();
    character(&p.store, "mira", "Mira");
    p.file("art/mira.png", b"\x89PNG\r\n\x1a\nrest");
    p.store
        .apply(env(Mutation::SetAsset {
            item: "character/mira".into(),
            slot: "sheet".into(),
            path: "art/mira.png".into(),
        }))
        .unwrap();
    assert_eq!(
        p.store.item_part_mime("character/mira", "sheet").as_deref(),
        Some("image/png")
    );
    assert_eq!(p.store.item_part_mime("character/mira", "nope"), None);
    assert_eq!(p.store.item_part_mime("character/zed", "sheet"), None);
    assert_eq!(p.store.item_part_mime("zed", "sheet"), None);
    // A slot holding files of several types (live run 8: a sprite's JSON
    // index listed before its sheet) is no one type: a view takes the
    // file of its own, so the slot is checked as all it accepts.
    let mut mira = p
        .store
        .backend()
        .load_item(&crate::item::ItemKey::parse("character/mira").unwrap())
        .unwrap()
        .unwrap();
    let mut index = mira.parts[0].clone();
    index.path = ProjectPath::new("art/mira.json").unwrap();
    index.blob.mime_type = "application/json".parse().unwrap();
    mira.parts.insert(0, index);
    p.store.backend().save_item(&mira).unwrap();
    assert_eq!(p.store.item_part_mime("character/mira", "sheet"), None);
    // The item part a project file is.
    assert_eq!(
        p.store.file_part("art/mira.png"),
        Some(("character/mira".to_owned(), "sheet".to_owned()))
    );
    assert_eq!(p.store.file_part("art/zed.png"), None);
    // An agent's kinds, as its record lists them: by kind and part, or
    // by kind alone.
    let agent = record(
        "agent",
        "painter",
        json!({"consumes": [{"kind": "level", "slot": "map"}], "produces": ["tile", 3]}),
    );
    p.store.backend().save_item(&agent).unwrap();
    let kinds = p.store.agent_kinds("painter").unwrap();
    assert_eq!(kinds.consumes, ["level"]);
    assert_eq!(kinds.produces, ["tile"]);
    let bare = record("agent", "bare", json!({}));
    p.store.backend().save_item(&bare).unwrap();
    assert_eq!(p.store.agent_kinds("bare"), Some(Default::default()));
    assert_eq!(p.store.agent_kinds("nobody"), None);
    assert_eq!(p.store.agent_kinds("not an id"), None);
}
