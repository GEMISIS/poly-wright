//! The element tree checked against the catalog: kinds, ids, props,
//! children, and the web-surface layout rules.

use serde_json::{Map, Value};

use super::structure::Walk;
use crate::catalog::shape::{CAPABILITIES, GRAPH_EDIT, PORTS, SERVE, Ty};
use crate::catalog::{Children, ElementSpec, PropType, Surface};
use crate::diag::{Code, did_you_mean};
use crate::path;
use crate::pointer;

/// Keys every element may have besides its props.
const RESERVED: [&str; 3] = ["kind", "id", "children"];

/// Check the element at `at` and its subtree; `in_scroll` is whether a
/// `scroll` encloses it.
pub(super) fn element(walk: &mut Walk<'_>, value: &Value, at: &str, in_scroll: bool) {
    let Some(map) = walk.object(value, at, "an element") else {
        return;
    };
    let Some(kind) = map.get("kind") else {
        walk.error_hint(
            Code::MissingKey,
            at,
            "the element has no \"kind\"".to_owned(),
            Some(format!(
                "kind is one of {}",
                walk.catalog.kinds().join(", ")
            )),
        );
        return;
    };
    let kind_at = pointer::push(at, "kind");
    let Some(kind) = walk.string(kind, &kind_at, "kind") else {
        return;
    };
    let Some(spec) = walk.catalog.get(kind).copied() else {
        let kinds = walk.catalog.kinds();
        walk.error_hint(
            Code::UnknownKind,
            &kind_at,
            format!("there is no element {kind:?}"),
            did_you_mean(kind, &kinds),
        );
        return;
    };
    if let Some(id) = map.get("id") {
        walk.value(Ty::Id, id, &pointer::push(at, "id"), "id");
    }
    props(walk, &spec, map, at);
    children(walk, &spec, map, at, in_scroll);
    if let Surface::Web(_) = spec.surface {
        web(walk, &spec, map, at, in_scroll);
    } else if spec.kind == "live_view" {
        live_view(walk, &spec, map, at, in_scroll);
    }
}

/// Check every prop, and that required ones are present.
fn props(walk: &mut Walk<'_>, spec: &ElementSpec, map: &Map<String, Value>, at: &str) {
    for (key, value) in map {
        let here = pointer::push(at, key);
        if RESERVED.contains(&key.as_str()) {
            continue;
        }
        if key == "ports" && spec.kind == "webview" {
            if let Some(ports) = walk.object(value, &here, "ports") {
                walk.fields(ports, &here, PORTS, "ports");
            }
            continue;
        }
        match spec.prop(key) {
            Some(prop) => prop_value(walk, spec, prop.name, prop.ty, value, &here),
            None => {
                let mut names: Vec<&str> = spec.props.iter().map(|p| p.name).collect();
                names.extend(RESERVED);
                let takes = spec
                    .props
                    .iter()
                    .map(|p| p.name)
                    .collect::<Vec<_>>()
                    .join(", ");
                let takes = if takes.is_empty() { "none" } else { &takes };
                walk.error_hint(
                    Code::UnknownProp,
                    &here,
                    format!(
                        "a {} doesn't take {key:?}; its props are {takes}",
                        spec.kind
                    ),
                    did_you_mean(key, &names),
                );
            }
        }
    }
    for prop in spec.props.iter().filter(|prop| prop.required) {
        if !map.contains_key(prop.name) {
            walk.error_hint(
                Code::MissingKey,
                at,
                format!("a {} needs {:?}", spec.kind, prop.name),
                Some(format!("{}: {}", prop.name, prop.doc)),
            );
        }
    }
}

/// Check one prop's value.
fn prop_value(
    walk: &mut Walk<'_>,
    spec: &ElementSpec,
    name: &str,
    ty: PropType,
    value: &Value,
    at: &str,
) {
    let bad = |want: &str| {
        format!(
            "{}'s {name} is {want}, not {}",
            spec.kind,
            pointer::describe(value)
        )
    };
    let problem = match ty {
        PropType::String => (!value.is_string()).then(|| bad("a string")),
        PropType::Bool => (!value.is_boolean()).then(|| bad("true or false")),
        PropType::Number => (!value.is_number()).then(|| bad("a number")),
        PropType::Integer { min, max } => match value.as_i64() {
            Some(n) if (min..=max).contains(&n) => None,
            _ => Some(bad(&format!("a whole number from {min} to {max}"))),
        },
        PropType::Enum(allowed) => match value.as_str() {
            Some(text) if allowed.contains(&text) => None,
            Some(text) => {
                walk.error_hint(
                    Code::BadProp,
                    at,
                    bad(&format!("one of {}", allowed.join(", "))),
                    did_you_mean(text, allowed),
                );
                return;
            }
            None => Some(bad(&format!("one of {}", allowed.join(", ")))),
        },
        PropType::Path => match value.as_str() {
            Some(text) => {
                if let Err(why) = path::check(text) {
                    walk.error(
                        Code::BadPath,
                        at,
                        format!("{text:?} can't be used: {why}; {}", path::RULE),
                    );
                }
                None
            }
            None => Some(bad("a path")),
        },
        PropType::Globs => {
            walk.value(Ty::List(&Ty::Glob), value, at, name);
            None
        }
        PropType::Strings => match value.as_array() {
            Some(items) if items.iter().all(Value::is_string) => None,
            _ => Some(bad("a list of strings")),
        },
        PropType::Schema => match value.as_str() {
            Some(text) if walk.schemas.contains(text) => None,
            Some(text) => {
                let names: Vec<&str> = walk.schemas.iter().map(String::as_str).collect();
                let hint = did_you_mean(text, &names)
                    .or_else(|| Some("add it to the panel's \"schemas\"".to_owned()));
                walk.error_hint(
                    Code::UnknownSchema,
                    at,
                    format!("there is no schema {text:?} in schemas"),
                    hint,
                );
                None
            }
            None => Some(bad("the name of a schema in schemas")),
        },
        PropType::Json => {
            json_prop(walk, spec, name, value, at);
            None
        }
    };
    if let Some(message) = problem {
        walk.error(Code::BadProp, at, message);
    }
}

/// The JSON props with a known shape.
fn json_prop(walk: &mut Walk<'_>, spec: &ElementSpec, name: &str, value: &Value, at: &str) {
    match (spec.kind, name) {
        ("webview", "serve") => walk.value(Ty::Shape(SERVE), value, at, "serve"),
        ("webview", "capabilities") => {
            walk.value(Ty::Shape(CAPABILITIES), value, at, "capabilities");
        }
        ("graph", "edit") => walk.value(Ty::Shape(GRAPH_EDIT), value, at, "edit"),
        _ => {}
    }
}

/// Check the children against the kind's rule, recursing.
fn children(
    walk: &mut Walk<'_>,
    spec: &ElementSpec,
    map: &Map<String, Value>,
    at: &str,
    in_scroll: bool,
) {
    let here = pointer::push(at, "children");
    let items: &[Value] = match map.get("children") {
        None => &[],
        Some(Value::Array(items)) => items,
        Some(other) => {
            walk.wrong(other, &here, "children", "an array of elements");
            return;
        }
    };
    let count = items.len();
    let problem = match spec.children {
        Children::None if count > 0 => Some(format!("a {} takes no children", spec.kind)),
        Children::Exactly(n) if count != n => Some(format!(
            "a {} takes exactly {n} children; it has {count}",
            spec.kind
        )),
        _ => None,
    };
    if let Some(message) = problem {
        walk.error(Code::BadChildren, &here, message);
    }
    if spec.kind == "tabs"
        && let Some(labels) = map.get("labels").and_then(Value::as_array)
        && labels.len() != count
    {
        walk.error(
            Code::BadChildren,
            &here,
            format!(
                "tabs has {} labels and {count} children; give one label per child",
                labels.len()
            ),
        );
    }
    let scrolled = in_scroll || spec.kind == "scroll";
    for (index, child) in items.iter().enumerate() {
        element(
            walk,
            child,
            &pointer::push(&here, &index.to_string()),
            scrolled,
        );
    }
}

/// The layout rules of a surface the host places over the panel (`what`):
/// not in `scroll`, and `height` or `fill`.
fn placed(
    walk: &mut Walk<'_>,
    spec: &ElementSpec,
    map: &Map<String, Value>,
    (at, what): (&str, &str),
    in_scroll: bool,
) {
    if in_scroll {
        walk.error_hint(
            Code::WebLayout,
            at,
            format!("a {} is a {what} and can't sit inside a scroll", spec.kind),
            Some("move it out of the scroll and give it a height or fill".to_owned()),
        );
    }
    let fill = map.get("fill") == Some(&Value::Bool(true));
    if !fill && !map.contains_key("height") {
        walk.error_hint(
            Code::WebLayout,
            at,
            format!("a {} needs a height or fill", spec.kind),
            Some("add \"height\": 360, or \"fill\": true to take the rest of the panel".to_owned()),
        );
    }
}

/// A `live_view`'s rules: placed like a web surface, a `resolution` of
/// `auto` or `WxH`, and an id when its `src` names a command.
fn live_view(
    walk: &mut Walk<'_>,
    spec: &ElementSpec,
    map: &Map<String, Value>,
    at: &str,
    in_scroll: bool,
) {
    placed(walk, spec, map, (at, "live picture"), in_scroll);
    if let Some(text) = map.get("resolution").and_then(Value::as_str)
        && text != "auto"
        && resolution(text).is_none()
    {
        walk.error_hint(
            Code::BadProp,
            &pointer::push(at, "resolution"),
            format!("live_view's resolution is {text:?}; it is \"auto\" or \"WxH\""),
            Some("such as \"1280x720\", from 1 to 8192 pixels each way".to_owned()),
        );
    }
    if map.contains_key("src") && !map.contains_key("id") {
        walk.error_hint(
            Code::MissingKey,
            at,
            "a live_view whose src names a command needs an id".to_owned(),
            Some("add \"id\": \"view\"; src pipes the command's surface to it".to_owned()),
        );
    }
}

/// The width and height of a `"WxH"` resolution, each 1 to 8192.
fn resolution(text: &str) -> Option<(u32, u32)> {
    let (width, height) = text.split_once('x')?;
    let side = |part: &str| {
        part.parse::<u32>()
            .ok()
            .filter(|n| (1..=8192).contains(n) && !part.starts_with('+'))
    };
    Some((side(width)?, side(height)?))
}

/// The web-surface rules: [`placed`], and a webview's
/// `src`/`serve`/`note`.
fn web(
    walk: &mut Walk<'_>,
    spec: &ElementSpec,
    map: &Map<String, Value>,
    at: &str,
    in_scroll: bool,
) {
    placed(walk, spec, map, (at, "web surface"), in_scroll);
    if spec.kind != "webview" {
        return;
    }
    match (map.contains_key("src"), map.contains_key("serve")) {
        (false, false) => walk.error_hint(
            Code::MissingKey,
            at,
            "a webview needs src (its own page) or serve (a project site)".to_owned(),
            Some("to preview a site use \"serve\": {\"dir\": \"site\", \"live\": true}".to_owned()),
        ),
        (true, true) => walk.error(Code::BadProp, at, "a webview takes src or serve, not both"),
        (true, false) if !map.contains_key("note") => walk.error_hint(
            Code::WebNote,
            at,
            "a webview with its own page needs a note saying why no catalog element fits"
                .to_owned(),
            Some(
                "say why in \"note\", such as \"a sprite editor's canvas\"; use a webview only \
                 when no element fits"
                    .to_owned(),
            ),
        ),
        _ => {}
    }
}
