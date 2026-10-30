//! Tests for structural shape matching.

use serde_json::json;

use super::*;

fn mismatch(accepts: &Shape, actual: &Shape) -> String {
    matches(accepts, actual).unwrap_err().to_string()
}

#[test]
fn scalars_match_their_own_kind() {
    for shape in [
        Shape::Text,
        Shape::Number,
        Shape::Bool,
        Shape::Grid,
        Shape::Series,
        Shape::Document,
    ] {
        assert_eq!(matches(&shape, &shape), Ok(()));
    }
    assert_eq!(
        matches(&Shape::Text, &Shape::Enum(vec!["a".into()])),
        Ok(())
    );
    assert_eq!(matches(&Shape::Document, &Shape::Text), Ok(()));
    assert_eq!(matches(&Shape::Document, &Shape::Enum(vec![])), Ok(()));
    assert_eq!(
        mismatch(&Shape::Text, &Shape::Number),
        "expected text, got number"
    );
    assert_eq!(matches(&Shape::Any, &Shape::Grid), Ok(()));
    assert_eq!(matches(&Shape::Grid, &Shape::Any), Ok(()));
}

#[test]
fn enums_refs_and_assets() {
    let ab = Shape::Enum(vec!["a".into(), "b".into()]);
    assert_eq!(matches(&ab, &Shape::Enum(vec!["a".into()])), Ok(()));
    assert_eq!(
        mismatch(&Shape::Enum(vec!["a".into()]), &ab),
        "expected enum(a), got enum(a, b)"
    );
    let any_ref = Shape::ItemRef(None);
    let sprite = Shape::ItemRef(Some("sprite".into()));
    assert_eq!(matches(&any_ref, &sprite), Ok(()));
    assert_eq!(matches(&sprite, &sprite), Ok(()));
    assert_eq!(
        mismatch(&sprite, &any_ref),
        "expected item_ref(sprite), got item_ref"
    );
    assert_eq!(
        matches(&Shape::asset("image/*"), &Shape::asset("image/png")),
        Ok(())
    );
    assert_eq!(
        mismatch(&Shape::asset("image/*"), &Shape::asset("audio/*")),
        "expected asset(image/*), got asset(audio/*)"
    );
    assert_eq!(Shape::asset("nonsense"), Shape::Any);
}

#[test]
fn records_and_collections_are_structural() {
    let want = Shape::record([("title", Shape::Text)]);
    let have = Shape::record([("title", Shape::Text), ("n", Shape::Number)]);
    assert_eq!(matches(&want, &have), Ok(()));
    assert_eq!(matches(&Shape::any_record(), &have), Ok(()));
    let missing = matches(&want, &Shape::any_record()).unwrap_err();
    assert_eq!(missing.path, "fields.title");
    assert_eq!(
        missing.to_string(),
        "at fields.title: expected text, got no such field"
    );
    let wrong = Shape::record([("title", Shape::Number)]);
    assert_eq!(
        mismatch(&want, &wrong),
        "at fields.title: expected text, got number"
    );
    let many = Shape::collection(want.clone());
    assert_eq!(matches(&many, &Shape::collection(have)), Ok(()));
    assert_eq!(
        mismatch(&many, &Shape::collection(wrong)),
        "at [].fields.title: expected text, got number"
    );
    assert_eq!(
        mismatch(&many, &want),
        "expected collection(record{title: text}), got record{title: text}"
    );
}

#[test]
fn one_of_on_either_side() {
    let either = Shape::OneOf(vec![Shape::Grid, Shape::collection(Shape::any_record())]);
    assert_eq!(matches(&either, &Shape::Grid), Ok(()));
    assert_eq!(
        mismatch(&either, &Shape::Text),
        "expected one_of(grid | collection(record{})), got text"
    );
    assert_eq!(
        matches(
            &Shape::Text,
            &Shape::OneOf(vec![Shape::Text, Shape::Enum(vec![])])
        ),
        Ok(())
    );
    assert_eq!(
        mismatch(
            &Shape::Text,
            &Shape::OneOf(vec![Shape::Text, Shape::Number])
        ),
        "expected text, got number"
    );
}

#[test]
fn fields_by_pointer() {
    let rec = Shape::record([
        ("size", Shape::record([("w", Shape::Number)])),
        ("a/b", Shape::Text),
        ("tags", Shape::collection(Shape::Text)),
    ]);
    assert_eq!(rec.field(""), Some(rec.clone()));
    assert_eq!(rec.field("/size/w"), Some(Shape::Number));
    assert_eq!(rec.field("/a~1b"), Some(Shape::Text));
    assert_eq!(rec.field("/tags/0"), Some(Shape::Text));
    assert_eq!(rec.field("/tags/x"), None);
    assert_eq!(rec.field("/nope"), None);
    assert_eq!(Shape::Any.field("/x/y"), Some(Shape::Any));
    assert_eq!(rec.field_names(), vec!["a/b", "size", "tags"]);
    assert_eq!(Shape::Text.field_names(), Vec::<String>::new());
}

#[test]
fn shapes_serialize_compactly() {
    let shape = Shape::OneOf(vec![
        Shape::Text,
        Shape::asset("image/*"),
        Shape::ItemRef(None),
        Shape::collection(Shape::record([("t", Shape::Bool)])),
        Shape::Enum(vec!["x".into()]),
    ]);
    let value = serde_json::to_value(&shape).unwrap();
    assert_eq!(
        value,
        json!({"one_of": ["text", {"asset": "image/*"}, {"item_ref": null},
            {"collection": {"record": {"t": "bool"}}}, {"enum": ["x"]}]})
    );
    assert_eq!(serde_json::from_value::<Shape>(value).unwrap(), shape);
    assert_eq!(Shape::ItemRef(Some("k".into())).to_string(), "item_ref(k)");
    assert_eq!(Shape::Any.to_string(), "any");
}

#[test]
fn every_shape_displays() {
    let names: Vec<String> = [
        Shape::Bool,
        Shape::Grid,
        Shape::Series,
        Shape::Document,
        Shape::Number,
        Shape::Text,
    ]
    .iter()
    .map(Shape::to_string)
    .collect();
    assert_eq!(
        names,
        ["bool", "grid", "series", "document", "number", "text"]
    );
}
