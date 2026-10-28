//! Tests for YAML parsing (anchors, merge keys, JSON, located errors) and
//! the canonical formatter.

use serde_json::json;

use super::*;
use crate::binding::{Binding, ItemRef, Source, TransformStep};
use crate::error::ErrorCode;
use crate::fixture_tests::{BRAND_ASSETS, SPRITE_EDITOR};
use crate::spec::{ComponentInstance, Layout, PackRef};

#[test]
fn anchors_aliases_and_merge_keys() {
    let spec = parse_panel(SPRITE_EDITOR).unwrap();
    let canvas = &spec.components[0];
    let bind = canvas.bind.as_ref().unwrap();
    assert_eq!(
        bind.source,
        Source::Item(ItemRef::Key("game.sprite/hero".into()))
    );
    assert_eq!(bind.asset.as_deref(), Some("frames"));
    assert_eq!(bind.props["frame"], json!("selected"));
    assert_eq!(
        spec.components[2].bind,
        Some(spec.bindings["sprite"].clone())
    );
    let list_merge = "panel_id: p\ntitle: T\nlayout: a\nbindings:\n  x: &x { item: \"k/1\" }\ncomponents:\n  - slot: a\n    component: view.web\n    props: { base: &y { asset: a } }\n    bind: { <<: [*x, *y] }\n";
    let spec = parse_panel(list_merge).unwrap();
    let bind = spec.components[0].bind.as_ref().unwrap();
    assert_eq!(bind.asset.as_deref(), Some("a"));
}

#[test]
fn json_is_accepted() {
    let spec = parse_panel(
        r#"  {"panel_id": "p", "title": "T", "layout": "a", "components": [{"slot": "a", "component": "view.web"}]}"#,
    )
    .unwrap();
    assert_eq!(spec.layout, Layout::Single("a".into()));
    let error = parse_panel("{\"panel_id\": ").unwrap_err();
    assert_eq!(error.code, ErrorCode::ParseError);
    assert_eq!((error.at.line, error.at.column), (Some(1), Some(13)));
    let typed = parse_panel("[1]").unwrap_err();
    assert!(
        typed.message.contains("expected struct PanelSpec"),
        "{typed}"
    );
}

#[test]
fn errors_are_located() {
    let syntax = parse_panel("panel_id: p\ntitle: [unclosed\n").unwrap_err();
    assert_eq!(syntax.code, ErrorCode::ParseError);
    assert!(syntax.at.line.is_some());
    let unknown = parse_panel("panel_id: p\ntitle: T\nlayout: a\nbogus: 1\n").unwrap_err();
    assert!(
        unknown.message.contains("unknown field `bogus`"),
        "{unknown}"
    );
    assert_eq!(unknown.at.line, Some(4));
    let merged = parse_panel("base: &b { title: T }\npanel_id: p\n<<: *b\n").unwrap_err();
    assert_eq!(merged.code, ErrorCode::ParseError);
    assert_eq!(merged.at.line, None);
    let scalar_merge = parse_panel("panel_id: p\n<<: 5\n").unwrap_err();
    assert_eq!(scalar_merge.at.line, None);
    let duplicate = parse_panel("panel_id: p\npanel_id: q\n").unwrap_err();
    assert!(duplicate.message.contains("duplicate"), "{duplicate}");
    let binding =
        parse_panel("panel_id: p\ntitle: T\nlayout: a\ncomponents:\n  - bind: 5\n").unwrap_err();
    assert!(binding.message.contains("a binding is a map"), "{binding}");
}

#[test]
fn canonical_yaml_round_trips() {
    for source in [SPRITE_EDITOR, BRAND_ASSETS] {
        let spec = parse_panel(source).unwrap();
        let text = to_canonical_yaml(&spec);
        assert_eq!(parse_panel(&text).unwrap(), spec, "{text}");
        assert_eq!(to_canonical_yaml(&parse_panel(&text).unwrap()), text);
    }
    let mut spec = parse_panel(SPRITE_EDITOR).unwrap();
    spec.title = "no".into();
    spec.description = Some("multi\nline: \"quoted\"".into());
    let mut binding = Binding::new(Source::Item(ItemRef::Selection("on".into())));
    binding.transform = vec![TransformStep::new("tf.ocr")];
    binding.props.insert("n".into(), json!("1.5"));
    binding
        .props
        .insert("list".into(), json!([[1, 2], [], {}, {"a": null}]));
    spec.header.push(ComponentInstance {
        bind: Some(binding),
        controllers: vec![PackRef::new("ctl.invoke")],
        ..ComponentInstance::default()
    });
    let text = to_canonical_yaml(&spec);
    assert!(text.contains("title: \"no\"\n"), "{text}");
    assert!(text.contains("item: $on\n"), "{text}");
    assert!(text.contains("\"n\": \"1.5\"\n"), "{text}");
    assert_eq!(parse_panel(&text).unwrap(), spec, "{text}");
    assert!(text.contains("layout:\n  template: editor\n"), "{text}");
    assert!(
        text.contains("bind:\n      item: game.sprite/hero\n      asset: frames\n"),
        "{text}"
    );
    let mut raw = spec.clone();
    raw.layout = Layout::Single("canvas".into());
    raw.components[2].bind = Some(Binding::new(Source::Named("sprite".into())));
    let text = to_canonical_yaml(&raw);
    assert!(text.contains("layout: canvas\n"), "{text}");
    assert!(text.contains("    bind: sprite\n"), "{text}");
    assert_eq!(parse_panel(&text).unwrap(), raw);
    let json = serde_json::to_value(&spec).unwrap();
    assert_eq!(parse_panel(&json.to_string()).unwrap(), spec);
}

#[test]
fn quoting_follows_yaml_1_1() {
    for word in [
        "no",
        "No",
        "YES",
        "on",
        "OFF",
        "y",
        "N",
        "true",
        "Null",
        "~",
        "",
        "1",
        "0x1A",
        "1e3",
        ".inf",
        "- a",
        "a: b",
        "a #b",
        "trailing ",
        "tab\there",
        "<<",
        "*x",
        "&x",
        "'q'",
        "-1",
        "@a",
    ] {
        assert!(needs_quotes(word), "{word:?}");
        assert_eq!(
            serde_norway::from_str::<String>(&string(word)).unwrap(),
            word
        );
    }
    for word in [
        "norway",
        "view.table",
        "$asset",
        "/size/w",
        "_x",
        "a b",
        "game.sprite/hero",
        "f(x), y",
    ] {
        assert!(!needs_quotes(word), "{word:?}");
        assert_eq!(string(word), word);
    }
}

#[test]
fn emitting_any_value() {
    let tagged: Value = serde_norway::from_str("!wow { a: !t 1, b: [!u x] }").unwrap();
    assert_eq!(emit(&tagged), "a: 1\nb:\n  - x\n");
    assert_eq!(emit(&Value::Null), "null\n");
    assert_eq!(emit(&Value::Sequence(vec![])), "[]\n");
    let seq: Value = serde_norway::from_str("[true, 2.5, [], {}]").unwrap();
    assert_eq!(emit(&seq), "- true\n- 2.5\n- []\n- {}\n");
    let keys: Value = serde_norway::from_str("{1: a, yes: b}").unwrap();
    assert_eq!(emit(&keys), "1: a\n\"yes\": b\n");
    assert_eq!(to_yaml(&json!({"k": ["v"]})), "k:\n  - v\n");
}

#[test]
fn every_character_round_trips_through_the_formatter() {
    for text in [
        "del\u{7F}",
        "c1\u{80}\u{9F}",
        "next\u{85}line",
        "line\u{2028}sep",
        "para\u{2029}sep",
        "\u{FEFF}bom",
        "bell\u{7}",
        "\u{FFFE}\u{FFFF}",
        "café \u{1F600} \u{E000}",
        "a\r\nb\t\"c\"\\",
    ] {
        let quoted = string(text);
        assert_eq!(
            serde_norway::from_str::<String>(&quoted).unwrap(),
            text,
            "{quoted}"
        );
        let doc = to_yaml(&json!({ "title": text }));
        let back: serde_json::Value = from_yaml(&doc).unwrap();
        assert_eq!(back["title"], text, "{doc}");
    }
    assert_eq!(string("x\u{85}"), "\"x\\x85\"");
    assert_eq!(string("x\u{2028}"), "\"x\\u2028\"");
}

#[test]
fn a_scalar_means_the_same_with_or_without_merge_keys_or_json() {
    let plain = parse_panel("panel_id: p\ntitle: 2024\nlayout: a\n").unwrap();
    assert_eq!(plain.title, "2024");
    let bindings = "panel_id: p\ntitle: 2024\nlayout: a\nbindings:\n  x: &x { item: \"k/1\" }\n  y: { <<: *x }\n";
    assert_eq!(parse_panel(bindings).unwrap().title, "2024");
    let json = parse_panel(r#"{"panel_id": "p", "title": 2024, "layout": "a"}"#).unwrap();
    assert_eq!(json.title, "2024");
    // The merged path's errors name no position of the rewritten text.
    let merged = "base: &b { layout: a }\npanel_id: p\ntitle: true\n<<: *b\n";
    let error = parse_panel(merged).unwrap_err();
    assert!(error.message.contains("unknown field `base`"), "{error}");
    assert!(!error.message.contains(" at line "), "{error}");
    assert_eq!(error.at.line, None);
}

#[test]
fn a_flow_mapping_that_is_not_json_is_read_as_yaml() {
    let spec = parse_panel("{panel_id: p, title: T, layout: a}").unwrap();
    assert_eq!(spec.title, "T");
    let error = parse_panel("{panel_id: p, title: [}").unwrap_err();
    assert_eq!(error.code, ErrorCode::ParseError);
    assert_eq!(error.at.line, Some(1), "the JSON error, located");
}
