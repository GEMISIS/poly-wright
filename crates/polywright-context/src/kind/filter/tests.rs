//! Tests for which items a ref takes: matching, its words, and checking a
//! `where` against the kind it picks from.

use serde_json::json;

use super::*;
use crate::ids::ItemId;
use crate::item::ItemRef;
use crate::kind::KindId;

/// A person on a team, whose role is one of a closed set.
fn person() -> KindDef {
    serde_norway::from_str(
        r#"
id: person
name: Person
fields:
  type: object
  properties:
    name: {type: string}
    role: {type: string, enum: [author, reviewer, lead], default: author}
    tags: {type: array, items: {type: string}}
    seniority: {type: integer, minimum: 1, title: Years in post}
"#,
    )
    .unwrap()
}

/// A meeting whose reviewers are people with a reviewing role.
fn meeting(filter: &str) -> KindDef {
    serde_norway::from_str(&format!(
        r#"
id: meeting
name: Meeting
fields: {{type: object, properties: {{title: {{type: string}}}}}}
refs:
  - name: reviewers
    kind: person
    many: true
    where: {filter}
  - name: anyone
    kind: person
    many: true
"#
    ))
    .unwrap()
}

fn catalog(filter: &str) -> KindCatalog {
    let (catalog, problems) = KindCatalog::with_project(vec![person(), meeting(filter)]);
    assert!(problems.is_empty(), "{problems:?}");
    catalog
}

fn record(kind: &str, id: &str, fields: Value) -> ItemRecord {
    let mut record = ItemRecord::new(KindId::new(kind).unwrap(), ItemId(id.to_owned()));
    record.fields = fields.as_object().unwrap().clone();
    record
}

fn filter(value: Value) -> ItemFilter {
    ItemFilter::from(value.as_object().unwrap())
}

#[test]
fn a_value_or_one_of_a_list_is_taken() {
    let takes = |want: Value, got: Value| ItemFilter::takes(&want, Some(&got));
    assert!(takes(json!("lead"), json!("lead")));
    assert!(takes(json!(["lead", "reviewer"]), json!("reviewer")));
    assert!(!takes(json!(["lead", "reviewer"]), json!("author")));
    assert!(!takes(json!("lead"), json!("author")));
}

#[test]
fn a_list_field_holds_one_of_the_values_wanted() {
    let takes = |want: Value, got: Value| ItemFilter::takes(&want, Some(&got));
    assert!(takes(json!(["boss", "flying"]), json!(["small", "flying"])));
    assert!(!takes(json!(["boss", "flying"]), json!(["small"])));
    // Order and the rest of the list don't matter.
    assert!(takes(json!(["a", "b"]), json!(["b", "a"])));
    assert!(!takes(json!("boss"), json!([])));
}

#[test]
fn a_single_value_wanted_of_a_list_field_is_one_it_holds() {
    let takes = |want: Value, got: Value| ItemFilter::takes(&want, Some(&got));
    assert!(takes(json!("boss"), json!(["boss", "flying"])));
    assert!(!takes(json!("boss"), json!(["flying"])));
}

#[test]
fn numbers_match_by_value() {
    let takes = |want: Value, got: Value| ItemFilter::takes(&want, Some(&got));
    assert!(takes(json!(1), json!(1.0)));
    assert!(takes(json!([2, 3.0]), json!(3)));
    assert!(!takes(json!(1), json!(1.5)));
    assert!(!takes(json!(1), json!("1")));
}

#[test]
fn a_wanted_null_takes_an_item_with_no_value() {
    assert!(ItemFilter::takes(&json!(null), None));
    assert!(ItemFilter::takes(&json!(["lead", null]), None));
    assert!(!ItemFilter::takes(&json!(null), Some(&json!("lead"))));
    assert!(!ItemFilter::takes(&json!("lead"), None));
    // An empty list is no value too.
    assert!(ItemFilter::takes(&json!(null), Some(&json!([]))));
    assert!(!ItemFilter::takes(&json!(null), Some(&json!(["boss"]))));
    // An explicit null in the item is no value, as its kind's default is.
    let catalog = catalog("{role: author}");
    let fields = json!({"name": null});
    let unset = filter(json!({"name": null}));
    assert!(unset.matches(|field| catalog.field_value(
        "person",
        fields.as_object().unwrap(),
        field
    )));
}

#[test]
fn an_item_matches_when_every_named_field_does() {
    let wanted = filter(json!({"role": ["lead", "reviewer"], "seniority": 3}));
    let fields = json!({"role": "lead", "seniority": 3});
    assert!(wanted.matches(|field| fields.get(field)));
    let fields = json!({"role": "author", "seniority": 3});
    assert_eq!(
        wanted.misfit(|field| fields.get(field)),
        Some(Misfit {
            field: "role".into(),
            got: Some(json!("author")),
        })
    );
    let fields = json!({"role": "lead"});
    let misfit = wanted.misfit(|field| fields.get(field)).unwrap();
    assert_eq!((misfit.field.as_str(), misfit.got), ("seniority", None));
    assert!(ItemFilter::default().is_empty());
    assert!(ItemFilter::default().matches(|_| None));
}

#[test]
fn a_filter_and_a_misfit_read_as_words() {
    let word = |field: &str| field.replace('_', " ");
    let list = |field: &str| field == "tags";
    let wanted = filter(json!({"role": ["author", "reviewer", "lead"], "in_house": true}));
    assert_eq!(
        wanted.describe(&word, &list),
        "in house is true and role is author, reviewer or lead"
    );
    let two = filter(json!({"role": ["reviewer", "lead"]}));
    assert_eq!(two.describe(&word, &list), "role is reviewer or lead");
    let one = filter(json!({"role": ["lead"], "tags": ["boss", "flying"]}));
    assert_eq!(
        one.describe(&word, &list),
        "role is lead and tags include boss or flying"
    );
    let unset = filter(json!({"role": null}));
    assert_eq!(unset.describe(&word, &list), "role is not set");
    let got = Misfit {
        field: "role".into(),
        got: Some(json!("author")),
    };
    assert_eq!(got.clause("Ada", "role"), "Ada's role is author");
    assert_eq!(
        got.note(&two, "Ada", "role"),
        "Ada's role is author, not reviewer or lead"
    );
    let none = Misfit {
        field: "role".into(),
        got: None,
    };
    assert_eq!(none.clause("Ada", "role"), "Ada has no role");
    assert_eq!(
        none.note(&two, "Ada", "role"),
        "Ada has no role; it takes reviewer or lead"
    );
    let tags = filter(json!({"tags": ["boss", "flying"]}));
    let held = Misfit {
        field: "tags".into(),
        got: Some(json!(["small", "fast"])),
    };
    assert_eq!(held.clause("Ada", "tags"), "Ada's tags are small, fast");
    assert_eq!(
        held.note(&tags, "Ada", "tags"),
        "Ada's tags are small, fast, none of them boss or flying"
    );
    let empty = Misfit {
        field: "tags".into(),
        got: Some(json!([])),
    };
    assert_eq!(
        empty.note(&tags, "Ada", "tags"),
        "Ada has no tags; it takes boss or flying"
    );
}

#[test]
fn a_where_is_checked_against_the_fields_it_picks_by() {
    let properties = person().fields.unwrap()["properties"]
        .as_object()
        .unwrap()
        .clone();
    let check = |value: Value| filter(value).check("person", &properties);
    assert_eq!(check(json!({"role": ["reviewer", "lead"]})), Ok(()));
    assert_eq!(check(json!({"role": null})), Ok(()));
    // A list field's values are checked as its entries.
    assert_eq!(check(json!({"tags": ["a", "b"]})), Ok(()));
    assert_eq!(check(json!({"tags": "a"})), Ok(()));
    assert_eq!(
        check(json!({"tags": [1]})).unwrap_err(),
        "picks by tags 1, which a person's tags can't be (a number 1 is not of type string)"
    );
    assert_eq!(
        check(json!({"rank": "high"})).unwrap_err(),
        "picks by \"rank\", which a person doesn't have (its fields are name, role, seniority, \
         tags)"
    );
    assert_eq!(
        check(json!({"role": []})).unwrap_err(),
        "lists no values of \"role\" to pick by"
    );
    assert_eq!(
        check(json!({"role": ["lead", "boss"]})).unwrap_err(),
        "picks by role boss, which a person's role can't be (it is author, reviewer or lead)"
    );
    assert_eq!(
        check(json!({"seniority": "many"})).unwrap_err(),
        "picks by seniority many, which a person's seniority can't be (a string \"many\" is \
         not of type integer)"
    );
    let none = Map::new();
    assert_eq!(
        filter(json!({"role": "lead"}))
            .check("item", &none)
            .unwrap_err(),
        "picks by \"role\", which an item doesn't have (it has no fields)"
    );
    // A list field that says nothing of its entries takes any.
    let loose = json!({"tags": {"type": "array"}});
    assert_eq!(
        filter(json!({"tags": [1, "a"]})).check("person", loose.as_object().unwrap()),
        Ok(())
    );
}

#[test]
fn a_where_that_no_longer_fits_keeps_its_kind_and_says_why() {
    let (catalog, problems) = KindCatalog::with_project(vec![person(), meeting("{role: boss}")]);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].kept);
    assert_eq!(
        problems[0].to_string(),
        "the kind \"meeting\": its ref \"reviewers\" picks by role boss, which a person's role \
         can't be (it is author, reviewer or lead)"
    );
    assert!(catalog.get("meeting").is_some());
    assert_eq!(
        catalog.where_problems(),
        [
            "meeting's reviewers: this link picks by role boss, which a person's role can't be (it \
          is author, reviewer or lead)"
        ]
    );
    assert!(catalog.stale_where("meeting", "reviewers").is_some());
    assert_eq!(catalog.stale_where("meeting", "anyone"), None);
    // Its picker says so; a link that still fits doesn't.
    let view = catalog.view_schema("meeting").unwrap();
    assert_eq!(
        view["properties"]["reviewers"][WHERE_PROBLEM_MARK],
        "This link picks by role boss, which a person's role can't be (it is author, reviewer \
         or lead)"
    );
    assert!(
        view["properties"]["anyone"]
            .get(WHERE_PROBLEM_MARK)
            .is_none()
    );
    assert!(catalog.view_schema("person").is_some());
    assert!(catalog.view_schema("ghost").is_none());
    // A kind with neither fields nor links has no view schema.
    let note = KindDef::new(KindId::new("note").unwrap(), "Note");
    let (bare, _) = KindCatalog::with_project(vec![note]);
    assert!(bare.view_schema("note").is_none());
    // It takes what it still can: nobody.
    let lead = record("person", "bo", json!({"name": "Bo", "role": "lead"}));
    assert!(catalog.misfit("meeting", "reviewers", &lead).is_some());
    // A link to any kind can't say which of its items it takes.
    let mut loose = meeting("{role: lead}");
    loose.refs[0].kind = None;
    let (catalog, problems) = KindCatalog::with_project(vec![person(), loose]);
    assert_eq!(
        problems[0].message,
        "its ref \"reviewers\" says which items it takes, but names no kind they are"
    );
    assert!(catalog.get("meeting").is_some());
}

#[test]
fn a_where_picks_by_the_fields_a_kind_inherits_too() {
    // A script kind extends `file`, whose items have a `path`.
    let script: KindDef = serde_norway::from_str(
        "id: script\nname: Script\nextends: file\nfields: {type: object, properties: {lang: {type: string}}}",
    )
    .unwrap();
    let review: KindDef = serde_norway::from_str(
        "id: review\nname: Review\nfields: {type: object}\nrefs:\n  - {name: rust, kind: script, where: {lang: rust}}",
    )
    .unwrap();
    let (catalog, problems) = KindCatalog::with_project(vec![script, review]);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(
        catalog.reference("review", "rust").unwrap().filter,
        filter(json!({"lang": "rust"}))
    );
    // A field neither it nor the kind it extends gives, and a fields schema
    // with no properties, have no default.
    let empty = Map::new();
    assert_eq!(catalog.field_value("script", &empty, "lang"), None);
    assert_eq!(catalog.field_value("review", &empty, "lang"), None);
    // A form is handed the ref's `where` beside its link mark.
    let view = catalog.get("review").unwrap().view_schema().unwrap();
    assert_eq!(
        view["properties"]["rust"][schema::WHERE_MARK],
        json!({"lang": "rust"})
    );
}

#[test]
fn an_unset_field_has_its_kinds_default() {
    let catalog = catalog("{role: author}");
    let fields = json!({"role": "lead", "name": null});
    let fields = fields.as_object().unwrap();
    assert_eq!(
        catalog.field_value("person", fields, "role"),
        Some(&json!("lead"))
    );
    let empty = Map::new();
    assert_eq!(
        catalog.field_value("person", &empty, "role"),
        Some(&json!("author"))
    );
    assert_eq!(catalog.field_value("person", fields, "name"), None);
    assert_eq!(catalog.field_value("ghost", &empty, "role"), None);
}

#[test]
fn a_link_says_why_it_does_not_take_an_item() {
    let catalog = catalog("{role: [reviewer, lead]}");
    let ada = record("person", "ada", json!({"name": "Ada", "role": "author"}));
    assert_eq!(
        catalog.misfit("meeting", "reviewers", &ada).unwrap(),
        "Reviewers takes a person whose role is reviewer or lead; Ada's role is author"
    );
    // Named by its id when it has no name; its default counts.
    let nameless = record("person", "p-2", json!({}));
    assert_eq!(
        catalog.misfit("meeting", "reviewers", &nameless).unwrap(),
        "Reviewers takes a person whose role is reviewer or lead; p-2's role is author"
    );
    let lead = record("person", "bo", json!({"name": "Bo", "role": "lead"}));
    assert_eq!(catalog.misfit("meeting", "reviewers", &lead), None);
    assert_eq!(catalog.misfit("meeting", "anyone", &ada), None);
    assert_eq!(catalog.misfit("meeting", "ghost", &ada), None);
    // A picker's note, the field called by its title.
    let senior = filter(json!({"seniority": [5, 10]}));
    let fields = json!({"seniority": 2});
    assert_eq!(
        catalog
            .misfit_note("person", &senior, "Ada", fields.as_object().unwrap())
            .unwrap(),
        "Ada's years in post is 2, not 5 or 10"
    );
    assert_eq!(
        catalog.misfit_note("person", &ItemFilter::default(), "Ada", &Map::new()),
        None
    );
}

#[test]
fn links_that_hold_an_item_their_ref_no_longer_takes_are_reported() {
    let catalog = catalog("{role: [reviewer, lead]}");
    let link = |name: &str, id: &str| ItemRef {
        name: name.into(),
        kind: KindId::new("person").unwrap(),
        id: ItemId(id.into()),
    };
    let mut standup = record("meeting", "standup", json!({"title": "Standup"}));
    standup.refs = vec![
        link("reviewers", "ada"),
        link("reviewers", "bo"),
        link("reviewers", "gone"),
        link("anyone", "ada"),
    ];
    let mut merged = record("meeting", "old", json!({}));
    merged.refs = vec![link("reviewers", "ada")];
    merged.tombstone = Some(standup.key());
    let items = vec![
        standup,
        merged,
        record("person", "ada", json!({"name": "Ada", "role": "author"})),
        record("person", "bo", json!({"name": "Bo", "role": "lead"})),
    ];
    assert_eq!(
        catalog.link_misfits(&items),
        vec![
            "meeting/standup's reviewers holds person/ada, which it doesn't take: Reviewers \
             takes a person whose role is reviewer or lead; Ada's role is author"
                .to_owned()
        ]
    );
}

#[test]
fn a_where_is_written_only_when_there_is_one() {
    let def = meeting("{role: [reviewer, lead]}");
    let text = serde_norway::to_string(&def).unwrap();
    assert!(text.contains("where:"), "{text}");
    let back: KindDef = serde_norway::from_str(&text).unwrap();
    assert_eq!(back, def);
    // An old kind file reads unchanged, and writes no `where`.
    let mut old = def.clone();
    old.refs[0].filter = ItemFilter::default();
    let text = serde_norway::to_string(&old).unwrap();
    assert!(!text.contains("where"), "{text}");
}
