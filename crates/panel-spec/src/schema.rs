//! The JSON Schema (2020-12) subset panels use: checking a schema, checking
//! a value against one, and proving one schema is narrower than another.
//!
//! panel-spec implements the subset itself rather than depending on the
//! `jsonschema` crate: kind fields, component props and pack params need a
//! small, predictable set of keywords, and every keyword here is one an
//! agent can be told about in a line.
//!
//! # Supported keywords
//!
//! - **Assertions:** `type`, `enum`, `const`, `properties`, `required`,
//!   `additionalProperties`, `propertyNames`, `minProperties`,
//!   `maxProperties`, `items`, `prefixItems`, `minItems`, `maxItems`,
//!   `uniqueItems`, `minLength`, `maxLength`, `pattern`, `minimum`,
//!   `maximum`, `exclusiveMinimum`, `exclusiveMaximum`, `allOf`, `anyOf`,
//!   `oneOf`, `not`.
//! - **References:** `$ref` to a JSON Pointer within the same schema
//!   (`#/$defs/item`), with definitions under `$defs`.
//! - **Annotations,** accepted and ignored: [`ANNOTATIONS`]. `x-order` (a
//!   list of property names) is how a form knows the order to list its
//!   fields in, as a parsed object does not keep it; `x-widget: "slider"`
//!   asks a bounded number to be edited with a slider; `x-project-file: true`
//!   marks a string as the path of a file of the project that must exist;
//!   `x-pattern-hint` says beside a `pattern` what to type, for the person
//!   typing ([`plain`]);
//!   `x-unique: "name"` on a list of objects is the one of these a value
//!   is held to ([`UNIQUE_MARK`]): each element named once; `x-spec` and
//!   `x-inherits` say what a field is to a part's spec ([`SPEC_MARK`],
//!   [`INHERITS_MARK`]).
//!
//! Any other keyword is refused by [`check`], so a schema never silently
//! means less than it says. `pattern` uses the `regex` crate's syntax,
//! which agrees with ECMA-262 on everything but lookaround and
//! backreferences, and like ECMA-262 is not anchored.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use regex::Regex;
use serde_json::{Map, Value};

use serde::{Deserialize, Serialize};

use crate::pointer;

/// One way a value (or a schema) breaks the rules, at a JSON Pointer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldError {
    /// A JSON Pointer into the value (or the schema, from [`check`]).
    pub pointer: String,
    /// What is wrong.
    pub message: String,
}

/// Keywords accepted and ignored.
pub const ANNOTATIONS: &[&str] = &[
    "$schema",
    "$id",
    "$anchor",
    "$comment",
    "title",
    "description",
    "default",
    "examples",
    "format",
    "deprecated",
    "readOnly",
    "writeOnly",
    "x-order",
    "x-multiline",
    "x-widget",
    crate::piece::PIECES_MARK,
    UNIQUE_MARK,
    SPEC_MARK,
    INHERITS_MARK,
    plain::PATTERN_HINT,
    crate::catalog::PROJECT_FILE_KEY,
];

/// What marks a field of a kind as one of a part's spec values, by the
/// part's slot (`"x-spec": "sprite"`): an item's own frame size, tile
/// size or width, which the catalog adds to the kind's fields from the
/// part's contract. A panel shows such a field with its part, never as a
/// column of a list.
pub const SPEC_MARK: &str = "x-spec";

/// What marks a column of a list of objects as taking, while a row leaves
/// it empty, the value of the item's field it names (`"x-inherits":
/// "fps"`: a state with no frame rate of its own plays at the sprite's).
/// A form shows that value in the empty cell, dimmed.
pub const INHERITS_MARK: &str = "x-inherits";

/// What marks a list of objects whose elements are each named once: the
/// property that names them (`"x-unique": "name"`). Listed with the
/// annotations, as [`check`] takes it for one, but [`validate`] holds a
/// list to it: an element whose name an earlier one has is a problem at
/// its name. A blank name is no name and repeats nothing.
pub const UNIQUE_MARK: &str = "x-unique";

/// What marks a property of a kind's view schema (the schema hosts hand
/// views, never one [`check`] is given) as one of the kind's links rather
/// than a field: `{"type": "string", "format": "ref:<kind>", "x-link":
/// true}` (an array of those for a link to many). A form shows it as an
/// item picker, and a change to it is a link added or removed.
pub const LINK_MARK: &str = "x-link";

/// What says, beside [`LINK_MARK`], which items a link takes: its ref's
/// `where`, a map of field name to a value or a list of values
/// (`{"role": ["monster", "boss"]}`). A form offers only the items that
/// match, and flags a held one that doesn't.
pub const WHERE_MARK: &str = "x-where";

/// What marks, beside [`WHERE_MARK`], a link whose `where` no longer
/// fits the kind it links to (that kind changed since): what is wrong, in
/// a line its picker shows.
pub const WHERE_PROBLEM_MARK: &str = "x-where-problem";

/// Keywords that constrain a value.
pub const ASSERTIONS: &[&str] = &[
    "type",
    "enum",
    "const",
    "properties",
    "required",
    "additionalProperties",
    "propertyNames",
    "minProperties",
    "maxProperties",
    "items",
    "prefixItems",
    "minItems",
    "maxItems",
    "uniqueItems",
    "minLength",
    "maxLength",
    "pattern",
    "minimum",
    "maximum",
    "exclusiveMinimum",
    "exclusiveMaximum",
    "allOf",
    "anyOf",
    "oneOf",
    "not",
    "$ref",
    "$defs",
];

/// The `type` names.
const TYPES: [&str; 7] = [
    "null", "boolean", "object", "array", "number", "string", "integer",
];

/// How deep `$ref`s may nest before a schema is taken to loop.
const MAX_DEPTH: usize = 64;

/// A problem at `at`.
fn problem(at: &str, message: impl Into<String>) -> FieldError {
    FieldError {
        pointer: at.to_owned(),
        message: message.into(),
    }
}

// ── Checking a schema ────────────────────────────────────────────────────────

/// Whether `schema` is a schema in the supported subset; the first problem
/// otherwise, with a pointer into the schema.
pub fn check(schema: &Value) -> Result<(), FieldError> {
    check_at(schema, schema, "")
}

/// [`check`] for the sub-schema `schema` at `at` within `root`.
fn check_at(root: &Value, schema: &Value, at: &str) -> Result<(), FieldError> {
    let map = match schema {
        Value::Bool(_) => return Ok(()),
        Value::Object(map) => map,
        other => {
            return Err(problem(
                at,
                format!(
                    "a schema is an object or true/false, not {}",
                    pointer::describe(other)
                ),
            ));
        }
    };
    for (key, value) in map {
        let here = pointer::push(at, key);
        if ANNOTATIONS.contains(&key.as_str()) {
            continue;
        }
        check_keyword(root, key, value, &here)?;
    }
    Ok(())
}

/// Check one keyword's value.
fn check_keyword(root: &Value, key: &str, value: &Value, at: &str) -> Result<(), FieldError> {
    match key {
        "type" => check_type(value, at),
        "enum" => value
            .as_array()
            .filter(|items| !items.is_empty())
            .map(|_| ())
            .ok_or_else(|| problem(at, "enum is a non-empty array of the allowed values")),
        "const" => Ok(()),
        "properties" | "$defs" => {
            let members = value
                .as_object()
                .ok_or_else(|| problem(at, format!("{key} is an object of schemas")))?;
            for (name, sub) in members {
                check_at(root, sub, &pointer::push(at, name))?;
            }
            Ok(())
        }
        "required" => strings(value)
            .map(|_| ())
            .ok_or_else(|| problem(at, "required is an array of property names")),
        "additionalProperties" | "propertyNames" | "items" | "not" => check_at(root, value, at),
        "prefixItems" | "allOf" | "anyOf" | "oneOf" => {
            let items = value
                .as_array()
                .filter(|items| !items.is_empty())
                .ok_or_else(|| problem(at, format!("{key} is a non-empty array of schemas")))?;
            for (index, sub) in items.iter().enumerate() {
                check_at(root, sub, &pointer::push(at, &index.to_string()))?;
            }
            Ok(())
        }
        "minProperties" | "maxProperties" | "minItems" | "maxItems" | "minLength" | "maxLength" => {
            value
                .as_u64()
                .map(|_| ())
                .ok_or_else(|| problem(at, format!("{key} is a whole number of at least 0")))
        }
        "uniqueItems" => value
            .as_bool()
            .map(|_| ())
            .ok_or_else(|| problem(at, "uniqueItems is true or false")),
        "minimum" | "maximum" | "exclusiveMinimum" | "exclusiveMaximum" => value
            .as_f64()
            .map(|_| ())
            .ok_or_else(|| problem(at, format!("{key} is a number"))),
        "pattern" => {
            let text = value
                .as_str()
                .ok_or_else(|| problem(at, "pattern is a regular expression string"))?;
            compile_pattern(text)
                .map(|_| ())
                .map_err(|why| problem(at, why))
        }
        "$ref" => {
            let target = value
                .as_str()
                .ok_or_else(|| problem(at, "$ref is a string such as \"#/$defs/item\""))?;
            resolve(root, target)
                .map(|_| ())
                .map_err(|why| problem(at, why))
        }
        other => Err(problem(
            at,
            format!(
                "{other:?} is not a keyword panel-spec supports; use {}",
                ASSERTIONS.join(", ")
            ),
        )),
    }
}

/// Check a `type` value: a type name or a non-empty array of them.
fn check_type(value: &Value, at: &str) -> Result<(), FieldError> {
    let names = match value {
        Value::String(name) => vec![name.as_str()],
        other => strings(other)
            .filter(|names| !names.is_empty())
            .ok_or_else(|| problem(at, "type is a type name or a non-empty array of type names"))?,
    };
    match names.iter().find(|name| !TYPES.contains(name)) {
        Some(name) => Err(problem(
            at,
            format!("{name:?} is not a type; use one of {}", TYPES.join(", ")),
        )),
        None => Ok(()),
    }
}

/// `value` as an array of strings.
fn strings(value: &Value) -> Option<Vec<&str>> {
    value.as_array()?.iter().map(Value::as_str).collect()
}

/// A `pattern`, compiled, or why it doesn't compile.
pub fn compile_pattern(text: &str) -> Result<Regex, String> {
    Regex::new(text).map_err(|e| {
        let first = e.to_string();
        let line = first.lines().last().unwrap_or_default().trim().to_owned();
        format!("{text:?} is not a regular expression: {line}")
    })
}

/// The most compiled patterns [`cached_pattern`] keeps per thread.
pub const PATTERN_CACHE: usize = 1024;

thread_local! {
    /// Patterns compiled on this thread, so validating many values against
    /// one schema compiles each pattern once.
    static PATTERNS: RefCell<BTreeMap<String, Result<Regex, String>>> =
        const { RefCell::new(BTreeMap::new()) };
}

/// [`compile_pattern`], remembered per thread (up to [`PATTERN_CACHE`]
/// patterns, then forgotten and started again).
pub fn cached_pattern(text: &str) -> Result<Regex, String> {
    PATTERNS.with_borrow_mut(|cache| {
        if cache.len() >= PATTERN_CACHE && !cache.contains_key(text) {
            cache.clear();
        }
        cache
            .entry(text.to_owned())
            .or_insert_with(|| compile_pattern(text))
            .clone()
    })
}

/// The sub-schema `target` (`#` or `#/json/pointer`) names in `root`.
fn resolve<'a>(root: &'a Value, target: &str) -> Result<&'a Value, String> {
    let path = target
        .strip_prefix('#')
        .ok_or_else(|| format!("{target:?} must point into this schema, starting with \"#\""))?;
    root.pointer(path)
        .ok_or_else(|| format!("{target:?} points at nothing in this schema"))
}

// ── Checking a value ─────────────────────────────────────────────────────────

/// Every way `value` breaks `schema` (which passed [`check`]), each with a
/// pointer into `value`. Empty when it fits.
pub fn validate(schema: &Value, value: &Value) -> Vec<FieldError> {
    let mut out = Vec::new();
    validate_at(schema, schema, value, "", 0, &mut out);
    out
}

/// [`validate`] for the sub-schema `schema` (within `root`) and the part of
/// the value at `at`.
fn validate_at(
    root: &Value,
    schema: &Value,
    value: &Value,
    at: &str,
    depth: usize,
    out: &mut Vec<FieldError>,
) {
    let map = match schema {
        Value::Object(map) => map,
        Value::Bool(true) => return,
        _ => {
            out.push(problem(at, "no value is allowed here"));
            return;
        }
    };
    if let Some(target) = map.get("$ref").and_then(Value::as_str) {
        match resolve(root, target) {
            Ok(_) if depth >= MAX_DEPTH => {
                out.push(problem(at, format!("{target:?} nests too deeply")));
            }
            Ok(sub) => validate_at(root, sub, value, at, depth + 1, out),
            Err(why) => out.push(problem(at, why)),
        }
    }
    if let Some(types) = map.get("type") {
        let fits = type_names(types).iter().any(|name| is_type(value, name));
        if !fits {
            out.push(problem(
                at,
                format!(
                    "{} is not of type {}",
                    pointer::describe(value),
                    type_names(types).join(" or ")
                ),
            ));
            return;
        }
    }
    if let Some(allowed) = map.get("enum").and_then(Value::as_array)
        && !allowed.contains(value)
    {
        out.push(problem(
            at,
            format!(
                "{} is not one of {}",
                pointer::describe(value),
                Value::Array(allowed.clone())
            ),
        ));
    }
    if let Some(expected) = map.get("const")
        && expected != value
    {
        out.push(problem(at, format!("it must be {expected}")));
    }
    match value {
        Value::Object(members) => object(root, map, members, at, depth, out),
        Value::Array(items) => array(root, map, items, at, depth, out),
        Value::String(text) => string(map, text, at, out),
        Value::Number(_) => number(map, value.as_f64().unwrap_or_default(), at, out),
        Value::Null | Value::Bool(_) => {}
    }
    combinators(root, map, value, at, depth, out);
}

/// The type names a `type` keyword lists.
fn type_names(types: &Value) -> Vec<&str> {
    match types {
        Value::String(name) => vec![name.as_str()],
        other => strings(other).unwrap_or_default(),
    }
}

/// Whether `value` is of the JSON Schema type `name`.
fn is_type(value: &Value, name: &str) -> bool {
    match (name, value) {
        ("null", Value::Null)
        | ("boolean", Value::Bool(_))
        | ("object", Value::Object(_))
        | ("array", Value::Array(_))
        | ("number", Value::Number(_))
        | ("string", Value::String(_)) => true,
        ("integer", Value::Number(n)) => {
            n.is_i64() || n.is_u64() || n.as_f64().is_some_and(|f| f.fract() == 0.0)
        }
        _ => false,
    }
}

/// The object keywords.
fn object(
    root: &Value,
    map: &Map<String, Value>,
    members: &Map<String, Value>,
    at: &str,
    depth: usize,
    out: &mut Vec<FieldError>,
) {
    for name in map.get("required").and_then(strings).unwrap_or_default() {
        if !members.contains_key(name) {
            out.push(problem(at, format!("it needs the property {name:?}")));
        }
    }
    let properties = map.get("properties").and_then(Value::as_object);
    for (name, member) in members {
        let here = pointer::push(at, name);
        match properties.and_then(|p| p.get(name)) {
            Some(sub) => validate_at(root, sub, member, &here, depth, out),
            None => {
                if let Some(extra) = map.get("additionalProperties") {
                    if extra == &Value::Bool(false) {
                        let known: Vec<&str> = properties
                            .map(|p| p.keys().map(String::as_str).collect())
                            .unwrap_or_default();
                        // A near name is the likely fix; else what it takes,
                        // so the next try needn't guess.
                        let hint = match crate::suggest::did_you_mean(name, &known) {
                            Some(near) => format!("; {near}"),
                            None if known.is_empty() => String::new(),
                            None => format!("; it takes {}", known.join(", ")),
                        };
                        out.push(problem(
                            &here,
                            format!("the property {name:?} is not allowed{hint}"),
                        ));
                    } else {
                        validate_at(root, extra, member, &here, depth, out);
                    }
                }
            }
        }
        if let Some(names) = map.get("propertyNames") {
            validate_at(root, names, &Value::String(name.clone()), &here, depth, out);
        }
    }
    let count = members.len() as u64;
    if let Some(min) = map.get("minProperties").and_then(Value::as_u64)
        && count < min
    {
        out.push(problem(at, format!("it needs at least {min} properties")));
    }
    if let Some(max) = map.get("maxProperties").and_then(Value::as_u64)
        && count > max
    {
        out.push(problem(at, format!("it may have at most {max} properties")));
    }
}

/// The array keywords.
fn array(
    root: &Value,
    map: &Map<String, Value>,
    items: &[Value],
    at: &str,
    depth: usize,
    out: &mut Vec<FieldError>,
) {
    let prefix = map
        .get("prefixItems")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    for (index, item) in items.iter().enumerate() {
        let here = pointer::push(at, &index.to_string());
        if let Some(sub) = prefix.get(index) {
            validate_at(root, sub, item, &here, depth, out);
        } else if let Some(sub) = map.get("items") {
            validate_at(root, sub, item, &here, depth, out);
        }
    }
    let count = items.len() as u64;
    if let Some(min) = map.get("minItems").and_then(Value::as_u64)
        && count < min
    {
        out.push(problem(at, format!("it needs at least {min} items")));
    }
    if let Some(max) = map.get("maxItems").and_then(Value::as_u64)
        && count > max
    {
        out.push(problem(at, format!("it may have at most {max} items")));
    }
    if map.get("uniqueItems") == Some(&Value::Bool(true)) {
        let mut seen = BTreeSet::new();
        if !items.iter().all(|item| seen.insert(item.to_string())) {
            out.push(problem(at, "its items must all differ"));
        }
    }
    if let Some(key) = map.get(UNIQUE_MARK).and_then(Value::as_str) {
        let named = |item: &Value| {
            let name = item.get(key).and_then(Value::as_str);
            name.filter(|name| !name.is_empty()).map(str::to_owned)
        };
        let mut seen = BTreeSet::new();
        for (index, item) in items.iter().enumerate() {
            if let Some(name) = named(item)
                && !seen.insert(name.clone())
            {
                let here = pointer::push(&pointer::push(at, &index.to_string()), key);
                out.push(problem(
                    &here,
                    format!("{name:?} is used again: each needs its own {key}"),
                ));
            }
        }
    }
}

/// The string keywords.
fn string(map: &Map<String, Value>, text: &str, at: &str, out: &mut Vec<FieldError>) {
    let length = text.chars().count() as u64;
    if let Some(min) = map.get("minLength").and_then(Value::as_u64)
        && length < min
    {
        out.push(problem(at, format!("it needs at least {min} characters")));
    }
    if let Some(max) = map.get("maxLength").and_then(Value::as_u64)
        && length > max
    {
        out.push(problem(at, format!("it may have at most {max} characters")));
    }
    if let Some(pattern) = map.get("pattern").and_then(Value::as_str) {
        match cached_pattern(pattern) {
            Ok(regex) if regex.is_match(text) => {}
            Ok(_) => out.push(problem(at, format!("{text:?} does not match {pattern:?}"))),
            Err(why) => out.push(problem(at, why)),
        }
    }
}

/// A numeric bound: its keyword, whether a number passes it, and how to
/// say it.
type Bound = (&'static str, fn(f64, f64) -> bool, &'static str);

/// The number keywords.
fn number(map: &Map<String, Value>, n: f64, at: &str, out: &mut Vec<FieldError>) {
    let bound = |key: &str| map.get(key).and_then(Value::as_f64);
    let checks: [Bound; 4] = [
        ("minimum", |n, b| n >= b, "at least"),
        ("maximum", |n, b| n <= b, "at most"),
        ("exclusiveMinimum", |n, b| n > b, "more than"),
        ("exclusiveMaximum", |n, b| n < b, "less than"),
    ];
    for (key, fits, words) in checks {
        if let Some(b) = bound(key)
            && !fits(n, b)
        {
            out.push(problem(at, format!("{n} must be {words} {b}")));
        }
    }
}

/// One branch of an `anyOf`/`oneOf`: its problems, and whether a pinned
/// property ruled it out before a full walk.
type Branch = (bool, Vec<FieldError>);

/// `allOf`, `anyOf`, `oneOf` and `not`.
fn combinators(
    root: &Value,
    map: &Map<String, Value>,
    value: &Value,
    at: &str,
    depth: usize,
    out: &mut Vec<FieldError>,
) {
    let branches = |key: &str| -> Vec<Branch> {
        map.get(key)
            .and_then(Value::as_array)
            .map(|subs| {
                subs.iter()
                    .map(|sub| match pinned_mismatch(root, sub, value, at) {
                        Some(error) => (true, vec![error]),
                        None => {
                            let mut errs = Vec::new();
                            validate_at(root, sub, value, at, depth, &mut errs);
                            (false, errs)
                        }
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    for (_, errs) in branches("allOf") {
        out.extend(errs);
    }
    let any = branches("anyOf");
    if !any.is_empty() && !any.iter().any(|(_, errs)| errs.is_empty()) {
        out.push(closest(at, &any));
    }
    let one = branches("oneOf");
    let passing = one.iter().filter(|(_, errs)| errs.is_empty()).count();
    if !one.is_empty() && passing == 0 {
        out.push(closest(at, &one));
    } else if passing > 1 {
        out.push(problem(
            at,
            format!("it matches {passing} of the oneOf shapes; it must match exactly one"),
        ));
    }
    if let Some(sub) = map.get("not") {
        let mut errs = Vec::new();
        validate_at(root, sub, value, at, depth, &mut errs);
        if errs.is_empty() {
            out.push(problem(at, "it matches a shape it must not"));
        }
    }
}

/// The problem when `sub` (a `$ref` followed once) pins a property with
/// `const` and `value` has another value there: the branch fails without a
/// full walk, which keeps a `oneOf` over tagged objects (elements by
/// `kind`) linear rather than exponential in the tree's depth.
fn pinned_mismatch(root: &Value, sub: &Value, value: &Value, at: &str) -> Option<FieldError> {
    let members = value.as_object()?;
    let properties = deref(root, sub).get("properties")?.as_object()?;
    properties.iter().find_map(|(name, property)| {
        let want = property.get("const")?;
        let have = members.get(name)?;
        (want != have).then(|| problem(&pointer::push(at, name), format!("it must be {want}")))
    })
}

/// One problem for a failed `anyOf`/`oneOf`: the first problem of the
/// nearest branch, preferring branches no pinned property ruled out.
fn closest(at: &str, branches: &[Branch]) -> FieldError {
    let walked = branches.iter().any(|(rejected, _)| !rejected);
    let nearest = branches
        .iter()
        .filter(|(rejected, _)| !walked || !rejected)
        .min_by_key(|(_, errs)| errs.len())
        .and_then(|(_, errs)| errs.first());
    let detail = nearest
        .map(|e| format!(" (nearest: {}: {})", display_pointer(&e.pointer), e.message))
        .unwrap_or_default();
    problem(
        at,
        format!(
            "it matches none of the {} allowed shapes{detail}",
            branches.len()
        ),
    )
}

/// `pointer`, or `(value)` for the root.
fn display_pointer(pointer: &str) -> &str {
    if pointer.is_empty() {
        "(value)"
    } else {
        pointer
    }
}

// ── Subsets ──────────────────────────────────────────────────────────────────

/// Whether every value `narrow` allows, `wide` allows too: the load-time
/// check when a producer and a consumer both name a schema. Conservative:
/// it may refuse a pair that does fit, and says which part it couldn't
/// prove, with a pointer into `wide`.
pub fn subset(narrow: &Value, wide: &Value) -> Result<(), FieldError> {
    Sides {
        narrow_root: narrow,
        wide_root: wide,
    }
    .fits(narrow, wide, "", 0)
}

/// The two schemas being compared, for resolving `$ref`s.
struct Sides<'a> {
    /// The producer's whole schema.
    narrow_root: &'a Value,
    /// The consumer's whole schema.
    wide_root: &'a Value,
}

impl Sides<'_> {
    /// Whether `narrow` fits `wide` (sub-schemas at `at` in `wide`).
    fn fits(&self, narrow: &Value, wide: &Value, at: &str, depth: usize) -> Result<(), FieldError> {
        if depth > MAX_DEPTH {
            return Err(problem(at, "the schemas nest too deeply to compare"));
        }
        let narrow = deref(self.narrow_root, narrow);
        let wide = deref(self.wide_root, wide);
        let empty = Map::new();
        let (n, w) = match (narrow, wide) {
            (Value::Bool(false), _) | (_, Value::Bool(true)) => return Ok(()),
            (_, Value::Bool(false)) => {
                return Err(problem(at, "the consumer allows no value here"));
            }
            (Value::Bool(true), Value::Object(w)) => (&empty, w),
            (Value::Object(n), Value::Object(w)) => (n, w),
            _ => return Ok(()),
        };
        self.types(n, w, at)?;
        enums(n, w, at)?;
        bounds(n, w, at)?;
        self.objects(n, w, at, depth)?;
        self.arrays(n, w, at, depth)?;
        self.logic(narrow, n, w, at, depth)
    }

    /// `type`.
    fn types(
        &self,
        n: &Map<String, Value>,
        w: &Map<String, Value>,
        at: &str,
    ) -> Result<(), FieldError> {
        let Some(wide) = w.get("type") else {
            return Ok(());
        };
        let wide = type_names(wide);
        let narrow: Vec<&str> = match n.get("type") {
            Some(types) => type_names(types),
            None => {
                return Err(problem(
                    at,
                    format!(
                        "the consumer needs {}; the producer's schema allows any type",
                        wide.join(" or ")
                    ),
                ));
            }
        };
        for name in narrow {
            let fits = wide.contains(&name) || (name == "integer" && wide.contains(&"number"));
            if !fits {
                return Err(problem(
                    at,
                    format!(
                        "the producer may send {name}; the consumer needs {}",
                        wide.join(" or ")
                    ),
                ));
            }
        }
        Ok(())
    }

    /// The object keywords.
    fn objects(
        &self,
        n: &Map<String, Value>,
        w: &Map<String, Value>,
        at: &str,
        depth: usize,
    ) -> Result<(), FieldError> {
        let narrow_required = n.get("required").and_then(strings).unwrap_or_default();
        for name in w.get("required").and_then(strings).unwrap_or_default() {
            if !narrow_required.contains(&name) {
                return Err(problem(
                    at,
                    format!("the consumer requires {name:?}; the producer's schema doesn't"),
                ));
            }
        }
        let empty = Map::new();
        let narrow_props = n
            .get("properties")
            .and_then(Value::as_object)
            .unwrap_or(&empty);
        let wide_props = w
            .get("properties")
            .and_then(Value::as_object)
            .unwrap_or(&empty);
        let closed = n.get("additionalProperties") == Some(&Value::Bool(false));
        for (name, wide_sub) in wide_props {
            let here = pointer::push(&pointer::push(at, "properties"), name);
            match narrow_props.get(name) {
                Some(narrow_sub) => self.fits(narrow_sub, wide_sub, &here, depth + 1)?,
                None if closed => {}
                None => self.fits(&Value::Bool(true), wide_sub, &here, depth + 1)?,
            }
        }
        if let Some(extra) = w.get("additionalProperties") {
            let here = pointer::push(at, "additionalProperties");
            for (name, narrow_sub) in narrow_props {
                if !wide_props.contains_key(name) {
                    self.fits(narrow_sub, extra, &pointer::push(&here, name), depth + 1)?;
                }
            }
            if !closed {
                self.fits(
                    n.get("additionalProperties").unwrap_or(&Value::Bool(true)),
                    extra,
                    &here,
                    depth + 1,
                )?;
            }
        }
        Ok(())
    }

    /// `items`.
    fn arrays(
        &self,
        n: &Map<String, Value>,
        w: &Map<String, Value>,
        at: &str,
        depth: usize,
    ) -> Result<(), FieldError> {
        match w.get("items") {
            Some(wide_items) => self.fits(
                n.get("items").unwrap_or(&Value::Bool(true)),
                wide_items,
                &pointer::push(at, "items"),
                depth + 1,
            ),
            None => Ok(()),
        }
    }

    /// `allOf`, `anyOf`, `oneOf`, `not` and keywords this check can't
    /// compare.
    fn logic(
        &self,
        narrow: &Value,
        n: &Map<String, Value>,
        w: &Map<String, Value>,
        at: &str,
        depth: usize,
    ) -> Result<(), FieldError> {
        for (index, sub) in w
            .get("allOf")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
        {
            let here = pointer::push(&pointer::push(at, "allOf"), &index.to_string());
            self.fits(narrow, sub, &here, depth + 1)?;
        }
        for key in ["anyOf", "oneOf"] {
            if let Some(subs) = w.get(key).and_then(Value::as_array)
                && !subs
                    .iter()
                    .any(|sub| self.fits(narrow, sub, at, depth + 1).is_ok())
            {
                return Err(problem(
                    &pointer::push(at, key),
                    format!("the producer's schema doesn't fit any of the consumer's {key} shapes"),
                ));
            }
        }
        for key in [
            "prefixItems",
            "propertyNames",
            "not",
            "uniqueItems",
            "minProperties",
            "maxProperties",
        ] {
            if let Some(want) = w.get(key)
                && n.get(key) != Some(want)
            {
                return Err(problem(
                    &pointer::push(at, key),
                    format!("the consumer's {key} can't be proven from the producer's schema"),
                ));
            }
        }
        Ok(())
    }
}

/// `schema` with `$ref` followed (once per call; nested refs are followed
/// as `fits` recurses), when its target exists.
fn deref<'a>(root: &'a Value, schema: &'a Value) -> &'a Value {
    schema
        .get("$ref")
        .and_then(Value::as_str)
        .and_then(|target| resolve(root, target).ok())
        .unwrap_or(schema)
}

/// `enum` and `const`.
fn enums(n: &Map<String, Value>, w: &Map<String, Value>, at: &str) -> Result<(), FieldError> {
    let allowed: Vec<&Value> = match (w.get("enum").and_then(Value::as_array), w.get("const")) {
        (Some(items), _) => items.iter().collect(),
        (None, Some(one)) => vec![one],
        (None, None) => return Ok(()),
    };
    let produced: Option<Vec<&Value>> =
        match (n.get("enum").and_then(Value::as_array), n.get("const")) {
            (_, Some(one)) => Some(vec![one]),
            (Some(items), None) => Some(items.iter().collect()),
            (None, None) => None,
        };
    match produced {
        Some(values) if values.iter().all(|v| allowed.contains(v)) => Ok(()),
        _ => Err(problem(
            at,
            "the consumer allows only certain values; the producer's schema may send others",
        )),
    }
}

/// The numeric and length bounds, and `pattern`.
fn bounds(n: &Map<String, Value>, w: &Map<String, Value>, at: &str) -> Result<(), FieldError> {
    let lower = ["minimum", "exclusiveMinimum", "minLength", "minItems"];
    let upper = ["maximum", "exclusiveMaximum", "maxLength", "maxItems"];
    for key in lower.iter().chain(upper.iter()) {
        let Some(want) = w.get(*key).and_then(Value::as_f64) else {
            continue;
        };
        let have = n.get(*key).and_then(Value::as_f64);
        let tight = have.is_some_and(|have| {
            if lower.contains(key) {
                have >= want
            } else {
                have <= want
            }
        });
        if !tight {
            return Err(problem(
                &pointer::push(at, key),
                format!(
                    "the consumer needs {key} {want}; the producer's schema doesn't promise it"
                ),
            ));
        }
    }
    if let Some(pattern) = w.get("pattern")
        && n.get("pattern") != Some(pattern)
    {
        return Err(problem(
            &pointer::push(at, "pattern"),
            format!(
                "the consumer needs the pattern {pattern}; the producer's schema doesn't promise it"
            ),
        ));
    }
    Ok(())
}

/// A property name as a label: `movement_speed` and `movementSpeed` as
/// "Movement speed".
pub fn humanize(key: &str) -> String {
    let mut words = String::new();
    let mut before = ' ';
    for letter in key.chars() {
        match letter {
            '_' | '-' | ' ' => words.push(' '),
            upper if upper.is_uppercase() && before.is_lowercase() => {
                words.push(' ');
                words.extend(upper.to_lowercase());
            }
            other => words.push(other),
        }
        before = letter;
    }
    let words = words.trim();
    let mut chars = words.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => key.to_owned(),
    }
}

/// The plural of a noun phrase, for "No brand assets yet": its last word
/// takes "es" after s, x, z, ch or sh, "ies" for a consonant then y, and
/// "s" otherwise.
pub fn plural(words: &str) -> String {
    let lower = words.to_lowercase();
    let ends = |tail: &str| lower.ends_with(tail);
    if ["s", "x", "z", "ch", "sh"].iter().any(|tail| ends(tail)) {
        return format!("{words}es");
    }
    let mut back = lower.chars().rev();
    if let (Some('y'), Some(before)) = (back.next(), back.next())
        && !"aeiou".contains(before)
    {
        let stem = words.strip_suffix(['y', 'Y']).unwrap_or(words);
        return format!("{stem}ies");
    }
    format!("{words}s")
}

pub mod plain;
pub mod start;

#[cfg(test)]
mod tests;
