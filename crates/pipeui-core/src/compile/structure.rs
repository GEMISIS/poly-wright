//! The structural pass: the raw JSON walked against the shape tables
//! ([`crate::catalog::shape`]) and the catalog, before serde sees it, so
//! every problem has an exact pointer and unknown keys get a did-you-mean.

use std::collections::BTreeSet;

use serde_json::{Map, Value};

use super::ui;
use crate::catalog::Catalog;
use crate::catalog::shape::{self, Field, Key, PORT_DECL, Ty, Variant};
use crate::diag::{Code, Diagnostic, Report, did_you_mean};
use crate::doc::{MARKER, PortRef, VERSION};
use crate::mime::Mime;
use crate::path::{self, is_node_id, is_panel_id};
use crate::pointer;
use crate::schema;

/// Walks one document, collecting errors.
pub(super) struct Walk<'a> {
    /// Where errors go.
    pub report: &'a mut Report,
    /// The elements available.
    pub catalog: &'a Catalog,
    /// The names in the document's `schemas`.
    pub schemas: BTreeSet<String>,
}

impl Walk<'_> {
    /// Record an error.
    pub fn error(&mut self, code: Code, at: &str, message: impl Into<String>) {
        self.report.error(Diagnostic::new(code, at, message));
    }

    /// Record an error with a hint, when there is one.
    pub fn error_hint(&mut self, code: Code, at: &str, message: String, hint: Option<String>) {
        let diagnostic = Diagnostic::new(code, at, message);
        self.report.error(match hint {
            Some(hint) => diagnostic.with_hint(hint),
            None => diagnostic,
        });
    }

    /// Check the whole document.
    pub fn document(&mut self, raw: &Value) {
        let Some(map) = raw.as_object() else {
            self.error(
                Code::WrongType,
                "",
                format!("a panel is a JSON object, not {}", pointer::describe(raw)),
            );
            return;
        };
        if map.get(MARKER).and_then(Value::as_u64) != Some(VERSION) {
            self.report.error(
                Diagnostic::new(Code::Version, "", "the panel has no \"pipeui\": 1 marker")
                    .with_hint("start the document with {\"pipeui\": 1, ...}"),
            );
            return;
        }
        self.schemas = map
            .get("schemas")
            .and_then(Value::as_object)
            .map(|schemas| schemas.keys().cloned().collect())
            .unwrap_or_default();
        self.fields(map, "", shape::DOCUMENT, "the panel");
    }

    /// Check `map`'s keys against `fields`: unknown keys, missing required
    /// ones, and each value.
    pub fn fields(&mut self, map: &Map<String, Value>, at: &str, fields: &[Field], what: &str) {
        let names: Vec<&str> = fields.iter().map(|field| field.name).collect();
        for (key, value) in map {
            let here = pointer::push(at, key);
            match fields.iter().find(|field| field.name == key) {
                Some(field) => self.value(field.ty, value, &here, field.name),
                None => self.error_hint(
                    Code::UnknownKey,
                    &here,
                    format!("{what} doesn't take {key:?}; it takes {}", names.join(", ")),
                    did_you_mean(key, &names),
                ),
            }
        }
        for field in fields.iter().filter(|field| field.required) {
            if !map.contains_key(field.name) {
                self.error_hint(
                    Code::MissingKey,
                    at,
                    format!("{what} needs {:?}", field.name),
                    Some(format!("{}: {}", field.name, field.doc)),
                );
            }
        }
    }

    /// Check one value against `ty`; `name` is what to call it.
    pub fn value(&mut self, ty: Ty, value: &Value, at: &str, name: &str) {
        match ty {
            Ty::Json | Ty::Version => {}
            Ty::Str => {
                self.string(value, at, name);
            }
            Ty::Text => {
                if self.string(value, at, name) == Some("") {
                    self.error(Code::BadValue, at, format!("{name} is empty"));
                }
            }
            Ty::Bool => {
                if !value.is_boolean() {
                    self.wrong(value, at, name, "true or false");
                }
            }
            Ty::UInt { min, max } => self.uint(value, at, name, min, max),
            Ty::Enum(allowed) => self.one_of(value, at, name, allowed),
            Ty::Renamed(allowed, old) => {
                if !value.as_str().is_some_and(|text| old.contains(&text)) {
                    self.one_of(value, at, name, allowed);
                }
            }
            Ty::List(item) => match value.as_array() {
                Some(items) => {
                    for (index, element) in items.iter().enumerate() {
                        self.value(*item, element, &pointer::push(at, &index.to_string()), name);
                    }
                }
                None => self.wrong(value, at, name, "an array"),
            },
            Ty::Map(key, item) => self.map(value, at, name, key, item),
            Ty::Shape(fields) => {
                if let Some(map) = self.object(value, at, name) {
                    self.fields(map, at, fields, name);
                }
            }
            Ty::Tagged(variants) => self.tagged(value, at, name, variants),
            Ty::Source => {
                let variants = self.catalog.source_variants();
                self.tagged(value, at, name, &variants);
            }
            Ty::Sink => {
                let variants = self.catalog.sink_variants();
                self.tagged(value, at, name, &variants);
            }
            Ty::PortDecl => match value {
                Value::String(_) => self.value(Ty::Mime, value, at, name),
                Value::Object(map) => self.fields(map, at, PORT_DECL, name),
                other => self.wrong(other, at, name, "a media type or {\"mime\": ...}"),
            },
            Ty::TestValue => self.test_value(value, at, name),
            Ty::Element => ui::element(self, value, at, false),
            textual => self.textual(textual, value, at, name),
        }
    }

    /// The string checks: ids, paths, globs, types, refs, pointers,
    /// patterns and schemas.
    fn textual(&mut self, ty: Ty, value: &Value, at: &str, name: &str) {
        if ty == Ty::Schema {
            if let Err(problem) = schema::check(value) {
                self.error(
                    Code::BadSchema,
                    &format!("{at}{}", problem.pointer),
                    format!("the schema {name:?} is not usable: {}", problem.message),
                );
            }
            return;
        }
        let Some(text) = self.string(value, at, name) else {
            return;
        };
        let problem = match ty {
            Ty::PanelId => (!is_panel_id(text)).then(|| {
                (
                    Code::BadId,
                    format!("{text:?} is not a panel id: 1-64 lowercase letters, digits and \"-\""),
                )
            }),
            Ty::Id => (!is_node_id(text)).then(|| (Code::BadId, id_rule(text))),
            Ty::Path => path::project_path_error(text).map(|why| (Code::BadPath, why)),
            Ty::Asset => path::check(text).err().map(|why| {
                (
                    Code::BadPath,
                    format!(
                        "{text:?} can't be used: {why}; name a file in the panel's folder, \
                         such as \"transforms/summarize.js\""
                    ),
                )
            }),
            Ty::Glob => path::check(text).err().map(|why| {
                (
                    Code::BadGlob,
                    format!("the glob {text:?} can't be used: {why}; {}", path::RULE),
                )
            }),
            Ty::Mime => Mime::parse(text).err().map(|e| (Code::BadMime, e.0)),
            Ty::PortRef => PortRef::parse(text)
                .err()
                .map(|why| (Code::BadPortRef, why)),
            Ty::Pointer => pointer_problem(text).map(|why| (Code::BadValue, why)),
            _ => schema::compile_pattern(text)
                .err()
                .map(|why| (Code::BadPattern, why)),
        };
        if let Some((code, message)) = problem {
            self.error(code, at, message);
        }
    }

    /// `value` as a string, or a wrong-type error.
    pub fn string<'v>(&mut self, value: &'v Value, at: &str, name: &str) -> Option<&'v str> {
        let text = value.as_str();
        if text.is_none() {
            self.wrong(value, at, name, "a string");
        }
        text
    }

    /// `value` as an object, or a wrong-type error.
    pub fn object<'v>(
        &mut self,
        value: &'v Value,
        at: &str,
        name: &str,
    ) -> Option<&'v Map<String, Value>> {
        let map = value.as_object();
        if map.is_none() {
            self.wrong(value, at, name, "an object");
        }
        map
    }

    /// A wrong-type error: `name` is `want`, not `value`.
    pub fn wrong(&mut self, value: &Value, at: &str, name: &str, want: &str) {
        self.error(
            Code::WrongType,
            at,
            format!("{name} is {want}, not {}", pointer::describe(value)),
        );
    }

    /// A whole number from `min` to `max`.
    fn uint(&mut self, value: &Value, at: &str, name: &str, min: u64, max: u64) {
        match value.as_u64() {
            None => self.wrong(value, at, name, "a whole number"),
            Some(n) if n < min || n > max => self.error(
                if n > max && is_limit(name) {
                    Code::Limit
                } else {
                    Code::BadValue
                },
                at,
                format!("{name} is {n}; it must be from {min} to {max}"),
            ),
            Some(_) => {}
        }
    }

    /// One of `allowed`.
    fn one_of(&mut self, value: &Value, at: &str, name: &str, allowed: &[&str]) {
        if let Some(text) = self.string(value, at, name)
            && !allowed.contains(&text)
        {
            self.error_hint(
                Code::BadValue,
                at,
                format!(
                    "{name} is {text:?}; it must be one of {}",
                    allowed.join(", ")
                ),
                did_you_mean(text, allowed),
            );
        }
    }

    /// An object keyed by `key` with values of `item`.
    fn map(&mut self, value: &Value, at: &str, name: &str, key: Key, item: &Ty) {
        let Some(map) = self.object(value, at, name) else {
            return;
        };
        for (member, inner) in map {
            let here = pointer::push(at, member);
            match key {
                Key::Id if !is_node_id(member) => self.error(Code::BadId, &here, id_rule(member)),
                Key::Env if !is_env_name(member) => self.error(
                    Code::BadValue,
                    &here,
                    format!(
                        "{member:?} is not an environment variable name: letters, digits and \
                         \"_\", not starting with a digit (and never a placeholder)"
                    ),
                ),
                _ => {}
            }
            self.value(*item, inner, &here, member);
        }
    }

    /// An object whose `kind` picks its fields.
    fn tagged(&mut self, value: &Value, at: &str, name: &str, variants: &[Variant]) {
        let Some(map) = self.object(value, at, name) else {
            return;
        };
        let kinds: Vec<&str> = variants.iter().map(|variant| variant.kind).collect();
        let kind_at = pointer::push(at, "kind");
        let Some(kind) = map.get("kind") else {
            self.error_hint(
                Code::MissingKey,
                at,
                format!("{name:?} needs a \"kind\""),
                Some(format!("kind is one of {}", kinds.join(", "))),
            );
            return;
        };
        let Some(kind) = self.string(kind, &kind_at, "kind") else {
            return;
        };
        let Some(variant) = variants.iter().find(|variant| variant.kind == kind) else {
            self.error_hint(
                Code::BadValue,
                &kind_at,
                format!(
                    "{name:?} has the kind {kind:?}; it must be one of {}",
                    kinds.join(", ")
                ),
                did_you_mean(kind, &kinds),
            );
            return;
        };
        let mut rest = map.clone();
        rest.remove("kind");
        self.fields(&rest, at, variant.fields, &format!("a {kind} {name:?}"));
    }

    /// A test literal.
    fn test_value(&mut self, value: &Value, at: &str, name: &str) {
        let Some(map) = self.object(value, at, name) else {
            return;
        };
        let fields = [
            shape_field("json", Ty::Json),
            shape_field("text", Ty::Str),
            shape_field("lines", Ty::List(&Ty::Str)),
        ];
        self.fields(map, at, &fields, name);
        if map.len() != 1 {
            self.error(
                Code::BadValue,
                at,
                format!(
                    "{name} is one literal: {{\"json\": ...}}, {{\"text\": \"...\"}} or \
                     {{\"lines\": [...]}}"
                ),
            );
        }
    }
}

/// A field for a test literal's one key.
const fn shape_field(name: &'static str, ty: Ty) -> Field {
    Field {
        name,
        ty,
        required: false,
        doc: "",
    }
}

/// Whether a field named `name` is a resource limit (over its cap is a
/// [`Code::Limit`]).
fn is_limit(name: &str) -> bool {
    ["fuel", "time_ms", "memory_mb", "output_mb", "timeout_s"].contains(&name)
}

/// Why `id` is not a node id.
pub(super) fn id_rule(id: &str) -> String {
    format!(
        "{id:?} is not an id: 1-64 lowercase letters, digits, \"-\" and \"_\", starting with a \
         letter"
    )
}

/// Whether `name` is an environment variable name.
fn is_env_name(name: &str) -> bool {
    name.bytes()
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Why `text` is not a JSON Pointer, if it isn't.
pub(super) fn pointer_problem(text: &str) -> Option<String> {
    if !text.is_empty() && !text.starts_with('/') {
        return Some(format!(
            "{text:?} is not a JSON Pointer: it is \"\" or starts with \"/\", such as \"/stack\""
        ));
    }
    pointer::check(text)
        .err()
        .map(|why| format!("{text:?} is not a JSON Pointer: {why}"))
}
