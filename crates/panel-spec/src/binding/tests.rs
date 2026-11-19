//! Tests for the binding AST: every YAML form in, the canonical form out.

use serde_json::json;

use super::*;

fn parse(value: Value) -> Result<Binding, String> {
    Binding::from_value(value)
}

fn source(value: Value) -> Source {
    parse(value).unwrap().source
}

#[test]
fn item_refs() {
    assert_eq!(ItemRef::parse("$asset"), ItemRef::Selection("asset".into()));
    assert_eq!(ItemRef::parse("a/b").selection(), None);
    assert_eq!(ItemRef::parse("$x").selection(), Some("x"));
    assert_eq!(ItemRef::Selection("x".into()).to_string(), "$x");
    // `$name.link` is what the selection's item links to.
    let linked = ItemRef::parse("$system.tuning");
    assert_eq!(
        linked,
        ItemRef::Linked {
            selection: "system".into(),
            link: "tuning".into()
        }
    );
    assert_eq!(linked.selection(), Some("system"));
    assert_eq!(linked.link(), Some("tuning"));
    assert_eq!(linked.to_string(), "$system.tuning");
    assert_eq!(ItemRef::parse("$x").link(), None);
    // A key with a dot in it is a key.
    assert_eq!(ItemRef::parse("game.sprite/hero").selection(), None);
    let reads = Binding::new(Source::Item(linked));
    assert_eq!(reads.selections(), ["system"]);
    assert_eq!(json!(ItemRef::Key("a/b".into())), json!("a/b"));
    assert_eq!(
        serde_json::from_value::<ItemRef>(json!("$s")).unwrap(),
        ItemRef::Selection("s".into())
    );
}

#[test]
fn every_source_form() {
    let key = || ItemRef::Key("game.sprite/hero".into());
    assert_eq!(source(json!("sprite")), Source::Named("sprite".into()));
    assert_eq!(
        source(json!({"item": "game.sprite/hero"})),
        Source::Item(key())
    );
    let items = |kind: &str, filter: Value| Source::Items {
        kind: kind.into(),
        filter: filter.as_object().cloned().unwrap_or_default(),
    };
    assert_eq!(source(json!({"items": "task"})), items("task", json!({})));
    assert_eq!(source(json!({"items": ["task"]})), items("task", json!({})));
    assert_eq!(
        source(json!({"items": ["task", {"status": "open"}]})),
        items("task", json!({"status": "open"}))
    );
    assert_eq!(
        source(json!({"items": {"kind": "task", "filter": {"a": 1}}})),
        items("task", json!({"a": 1}))
    );
    let linked = Source::Linked {
        from: key(),
        link: "frames".into(),
    };
    assert_eq!(
        source(json!({"linked": ["game.sprite/hero", "frames"]})),
        linked
    );
    assert_eq!(
        source(json!({"linked": {"from": "game.sprite/hero", "link": "frames"}})),
        linked
    );
    let field = Source::Field {
        item: key(),
        path: "/name".into(),
    };
    assert_eq!(
        source(json!({"field": ["game.sprite/hero", "/name"]})),
        field
    );
    assert_eq!(
        source(json!({"field": {"item": "game.sprite/hero", "path": "/name"}})),
        field
    );
    assert_eq!(
        source(json!({"log": null})),
        Source::Log(LogFilter::default())
    );
    assert_eq!(
        source(json!({"log": {"kind": "task", "actor": "user", "limit": 3, "item": "$s"}})),
        Source::Log(LogFilter {
            item: Some(ItemRef::Selection("s".into())),
            kind: Some("task".into()),
            actor: Some("user".into()),
            limit: Some(3),
        })
    );
    assert_eq!(
        source(json!({"selection": "picked"})),
        Source::Selection("picked".into())
    );
}

#[test]
fn extras_and_round_trips() {
    let binding = parse(json!({
        "item": "$asset",
        "asset": "content",
        "transform": ["tf.ocr", {"tf": "tf.thumbnail", "size": 64}],
        "frame": "selected"
    }))
    .unwrap();
    assert_eq!(binding.asset.as_deref(), Some("content"));
    assert_eq!(binding.transform[1].params["size"], json!(64));
    assert_eq!(binding.props["frame"], json!("selected"));
    assert_eq!(binding.selections(), vec!["asset"]);
    let single = parse(json!({"items": ["t"], "transform": "tf.tabulate"})).unwrap();
    assert_eq!(single.transform, vec![TransformStep::new("tf.tabulate")]);
    for value in [
        json!("named"),
        json!({"item": "$asset", "asset": "content", "transform": ["tf.ocr", {"tf": "tf.thumbnail", "size": 64}], "frame": "selected"}),
        json!({"items": ["task"]}),
        json!({"items": ["task", {"a": 1}]}),
        json!({"linked": ["k/1", "frames"]}),
        json!({"field": ["$s", "/a"]}),
        json!({"log": {"limit": 1}}),
        json!({"selection": "s"}),
    ] {
        let binding = parse(value.clone()).unwrap();
        assert_eq!(binding.to_value(), value);
        assert_eq!(serde_json::to_value(&binding).unwrap(), value);
        assert_eq!(serde_json::from_value::<Binding>(value).unwrap(), binding);
    }
}

#[test]
fn selections_read() {
    let names = |value: Value| -> Vec<String> {
        parse(value)
            .unwrap()
            .selections()
            .into_iter()
            .map(str::to_owned)
            .collect()
    };
    assert_eq!(names(json!({"linked": ["$a", "l"]})), vec!["a"]);
    assert_eq!(names(json!({"field": ["$b", "/x"]})), vec!["b"]);
    assert_eq!(names(json!({"log": {"item": "$c"}})), vec!["c"]);
    assert_eq!(names(json!({"log": {}})), Vec::<String>::new());
    assert_eq!(names(json!({"selection": "d"})), vec!["d"]);
    assert_eq!(names(json!({"items": ["k"]})), Vec::<String>::new());
    assert_eq!(names(json!("n")), Vec::<String>::new());
    // An items filter reads the selections its links must point at, and
    // none for what its fields must be.
    let of_picked = json!({"items": ["frame", {"beat": "$e", "status": "open", "n": 1}]});
    assert_eq!(names(of_picked.clone()), vec!["e"]);
    assert_eq!(parse(of_picked.clone()).unwrap().to_value(), of_picked);
    let through = json!({"items": ["frame", {"beat": "$scene.beat"}]});
    assert_eq!(names(through), vec!["scene"]);
}

#[test]
fn a_filter_value_written_as_a_selection_is_what_a_link_points_at() {
    assert_eq!(
        pointed_at(&json!("$beat")),
        Some(ItemRef::Selection("beat".into()))
    );
    assert_eq!(
        pointed_at(&json!("$scene.beat")),
        Some(ItemRef::parse("$scene.beat"))
    );
    // Any other value is one a field has.
    for value in [json!("open"), json!(3), json!(["$a"]), json!(null)] {
        assert_eq!(pointed_at(&value), None, "{value}");
    }
}

#[test]
fn bad_bindings_say_why() {
    let cases = [
        (
            json!(5),
            "a binding is a map such as { item: \"kind/id\" } or a named binding's name, not a number 5",
        ),
        (
            json!({"asset": "a"}),
            "a binding needs one of item, items, linked, field, log, selection",
        ),
        (
            json!({"item": "a/b", "items": ["k"]}),
            "a binding has one source, not item and items",
        ),
        (
            json!({"item": 3}),
            "item is a \"kind/id\" key or $selection (invalid type: integer `3`, expected a string)",
        ),
        (
            json!({"items": 3}),
            "items is [kind] or [kind, {field: value}]",
        ),
        (
            json!({"items": [1]}),
            "items is [kind] or [kind, {field: value}] (invalid type: integer `1`, expected a string)",
        ),
        (
            json!({"items": ["k", 1]}),
            "items is [kind] or [kind, {field: value}] (invalid type: integer `1`, expected a map)",
        ),
        (json!({"linked": 1}), "linked is [from, link]"),
        (
            json!({"linked": [1, "l"]}),
            "linked's item is a \"kind/id\" key or $selection (invalid type: integer `1`, expected a string)",
        ),
        (
            json!({"linked": ["k/1", 2]}),
            "linked's link is a link name (invalid type: integer `2`, expected a string)",
        ),
        (json!({"field": ["k/1"]}), "field is [item, path]"),
        (
            json!({"field": [1, "/a"]}),
            "field's item is a \"kind/id\" key or $selection (invalid type: integer `1`, expected a string)",
        ),
        (
            json!({"field": ["k/1", 1]}),
            "field's path is a JSON Pointer such as /size/width (invalid type: integer `1`, expected a string)",
        ),
        (
            json!({"log": {"bogus": 1}}),
            "log is a map of item, kind, actor and limit (unknown field `bogus`, expected one of `item`, `kind`, `actor`, `limit`)",
        ),
        (
            json!({"selection": 1}),
            "selection is a declared selection's name (invalid type: integer `1`, expected a string)",
        ),
        (
            json!({"item": "a/b", "asset": 1}),
            "asset is a part slot name, not a number 1",
        ),
        (
            json!({"item": "a/b", "transform": [1]}),
            "a transform step is an id or a map with `tf: <id>`, not a number 1",
        ),
        (
            json!({"item": "a/b", "transform": {"size": 1}}),
            "a transform step needs `tf: <id>`",
        ),
    ];
    for (value, message) in cases {
        assert_eq!(parse(value.clone()).unwrap_err(), message, "{value}");
    }
    let error = serde_json::from_value::<Binding>(json!(5)).unwrap_err();
    assert!(error.to_string().starts_with("a binding is a map"));
}
