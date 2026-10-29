//! A call's arguments: a key the tool doesn't take is refused with the
//! nearest it does, and every typed argument refuses what it doesn't name.

use panel_spec::error::ErrorCode;
use polywright_context::store::{OnDuplicate, Relation};
use serde_json::json;

use super::super::specs::input_schema;
use super::*;

/// What `check` says of `args` for the tool `tool`.
fn checked(tool: &str, args: Value) -> Result<(), PanelError> {
    check(tool, &input_schema(tool).unwrap(), &args)
}

#[test]
fn a_guessed_key_is_refused_with_the_one_meant() {
    let typo = checked(
        "propose_create",
        json!({"kind": "hero", "placment": "review"}),
    )
    .unwrap_err();
    assert_eq!(typo.code, ErrorCode::SchemaViolation);
    assert_eq!(typo.actual.as_deref(), Some("placment"));
    assert_eq!(typo.suggestions, ["placement"]);
    assert!(
        typo.message
            .starts_with("propose_create: /placment: the property \"placment\" is not allowed"),
        "{}",
        typo.message
    );
    assert!(
        typo.expected.as_deref().unwrap().contains("on_duplicate"),
        "{typo:?}"
    );
    // Inside a nested object too: the layer's keys.
    let nested = checked(
        "propose_layer",
        json!({"item": "a/b", "slot": "s", "layer": {"id": "l", "kind": "image", "visble": true}}),
    )
    .unwrap_err();
    assert_eq!(nested.suggestions, ["visible"]);
    // And in a list's members: a kind's parts.
    let part = checked(
        "register_type",
        json!({"kind": "hero", "definition": {"name": "Hero", "parts": [{"name": "s", "accepts": [], "contrat": "image@1"}]}}),
    )
    .unwrap_err();
    assert_eq!(part.suggestions, ["contract"]);
    // A key nothing is near is refused all the same.
    let far = checked("read_asset", json!({"item": "a/b", "slot": "s", "zzz": 1})).unwrap_err();
    assert_eq!(far.suggestions, Vec::<String>::new());
    assert_eq!(far.actual.as_deref(), Some("zzz"));
}

#[test]
fn a_value_outside_its_enum_is_refused_never_defaulted() {
    let placement = checked(
        "propose_set_field",
        json!({"item": "a/b", "path": "/x", "value": 1, "placement": "reveiw"}),
    )
    .unwrap_err();
    assert!(placement.message.contains("/placement"), "{placement:?}");
    assert_eq!(placement.actual, None);
    let duplicate = checked(
        "propose_create",
        json!({"kind": "hero", "on_duplicate": "reuse_it"}),
    )
    .unwrap_err();
    assert!(duplicate.message.contains("/on_duplicate"), "{duplicate:?}");
    // Two problems at once are both said.
    let both = checked("look_panel", json!({"panel": 3})).unwrap_err();
    assert!(
        both.message.contains("brief") && both.message.contains("/panel"),
        "{}",
        both.message
    );
    assert_eq!(
        checked("look_panel", json!({"panel": "p", "brief": "b"})),
        Ok(())
    );
}

#[test]
fn typed_arguments_refuse_what_they_dont_name() {
    let create: Create = parse(&json!({"kind": "hero", "on_duplicate": "variant_of"})).unwrap();
    assert_eq!(create.placement, None);
    assert_eq!(
        OnDuplicate::from(create.on_duplicate),
        OnDuplicate::Link {
            rel: Relation::VariantOf
        }
    );
    let stray = parse::<Create>(&json!({"kind": "hero", "feilds": {}})).unwrap_err();
    assert_eq!(stray.code, ErrorCode::SchemaViolation);
    assert!(
        stray.message.contains("unknown field `feilds`"),
        "{stray:?}"
    );
    // Fields are an object, never silently none.
    assert!(parse::<Create>(&json!({"kind": "hero", "fields": [1]})).is_err());
    for (choice, wanted) in [
        ("ask", OnDuplicate::Ask),
        ("reuse", OnDuplicate::Reuse),
        ("create_anyway", OnDuplicate::CreateAnyway),
        (
            "derived_from",
            OnDuplicate::Link {
                rel: Relation::DerivedFrom,
            },
        ),
        (
            "related_to",
            OnDuplicate::Link {
                rel: Relation::RelatedTo,
            },
        ),
    ] {
        let create: Create = parse(&json!({"kind": "k", "on_duplicate": choice})).unwrap();
        assert_eq!(OnDuplicate::from(create.on_duplicate), wanted, "{choice}");
    }
    let model: CheckModel = parse(&json!({})).unwrap();
    assert!(model.model.is_none() && model.submission.is_none());
}

#[test]
fn each_tool_reads_its_arguments_whole_or_refuses_them() {
    // Past the schema, each tool still reads its arguments into its type:
    // what its schema let through but its type can't hold is refused.
    use super::super::*;
    let f = super::super::tests::fixture();
    f.desk(|_| {});
    let run = Run::open(&f.site).unwrap();
    let junk = json!({"junk": true});
    let code = |result: Result<Value, PanelError>| result.unwrap_err().code;
    assert_eq!(code(read_asset(&run, &junk)), ErrorCode::SchemaViolation);
    assert_eq!(code(write_panel(&run, &junk)), ErrorCode::SchemaViolation);
    assert_eq!(
        code(look_panel(&run, &junk, std::time::Duration::ZERO)),
        ErrorCode::SchemaViolation
    );
    assert_eq!(
        code(parts::describe_part(&run, &json!({"item": "shot/opening"}))),
        ErrorCode::SchemaViolation
    );
    for tool in PROPOSE_TOOLS {
        let refused = mutation(&run, tool, &junk).unwrap_err();
        assert_eq!(refused.code, ErrorCode::SchemaViolation, "{tool}");
    }
    // A name the schema lets through but names nothing.
    assert_eq!(
        named(&json!(3), "kind").unwrap_err().code,
        ErrorCode::SchemaViolation
    );
    let (item, error) = f.call("read_item", json!({"item": {"kind": "a/b", "id": "c"}}));
    assert!(error, "{item}");
    let (found, error) = f.call("find_items", json!({"id": ""}));
    assert!(error, "{found}");
    // No arguments are none; a catalog asked with some is refused.
    let none = call(&f.site, "describe_registry", &Value::Null);
    assert_eq!(none["isError"], false, "{none}");
    let (catalog, error) = f.call("describe_catalog", json!({"x": 1}));
    assert!(error, "{catalog}");
}
