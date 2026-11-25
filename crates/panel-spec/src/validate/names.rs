//! Names a prop or param gives of the bound kind (a table's columns, a
//! chart's axes, the field a pack writes, a part slot, a link), each
//! resolved against the kind: a name the kind lacks, or a field of the
//! wrong sort, is an error with the nearest names of the right sort.
//!
//! What names what is the schema's: a property whose `format` (or whose
//! items' `format`) is one [`Names::of`] reads. The bound kind's fields
//! are its record shape, which holds the spec fields its parts' contracts
//! add too (an item's own `tile_size`), so those are names like any other.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::Check;
use super::resolve::Resolved;
use crate::catalog::{BUILT_IN_COLUMNS, FieldSort, Names, PART_LENGTH_COLUMN, PART_STATUS_COLUMN};
use crate::error::{ErrorCode, PanelError, Where};
use crate::model::KindInfo;
use crate::shape::{self, Shape};
use crate::suggest;

impl Check<'_> {
    /// Every name `values` gives under `schema` (a component's props, a
    /// pack's or transform's params), against the kind `resolved` binds;
    /// `what` (`props`, `params`) prefixes where each is.
    pub(super) fn names(
        &mut self,
        schema: &Value,
        values: &Map<String, Value>,
        resolved: Option<&Resolved>,
        what: &str,
        at: &Where,
    ) {
        let Some((kind, info, fields)) = resolved.and_then(|resolved| self.bound_kind(resolved))
        else {
            return;
        };
        let bound = Bound {
            kind: &kind,
            info: &info,
            fields: &fields,
        };
        for (key, value) in values {
            let Some(names) = Names::of(&schema["properties"][key]) else {
                continue;
            };
            let given: Vec<(String, &str)> = match value {
                Value::String(name) => vec![(format!("{what}.{key}"), name.as_str())],
                Value::Array(list) => list
                    .iter()
                    .enumerate()
                    .filter_map(|(index, name)| {
                        Some((format!("{what}.{key}[{index}]"), name.as_str()?))
                    })
                    .collect(),
                _ => Vec::new(),
            };
            for (place, name) in given {
                if let Some(error) = bound.check(names, name, &place) {
                    self.push(error, at.clone());
                }
            }
        }
    }

    /// The kind whose items `resolved` binds, when it binds items (one or
    /// many) of a kind the model has: a grid, a series or a transform's
    /// output names its own columns. With the items' fields, as their
    /// record shape has them.
    fn bound_kind(&self, resolved: &Resolved) -> Option<(String, KindInfo, Fields)> {
        let fields = match &resolved.shape {
            Shape::Record(fields) => fields,
            Shape::Collection(inner) => match &**inner {
                Shape::Record(fields) => fields,
                _ => return None,
            },
            _ => return None,
        };
        let kind = resolved.kind.clone()?;
        let info = self.model.kind(&kind)?;
        Some((kind, info, fields.clone()))
    }
}

/// A record's fields, by name.
type Fields = BTreeMap<String, Shape>;

/// The kind names are resolved against.
struct Bound<'a> {
    /// Its id.
    kind: &'a str,
    /// What it has.
    info: &'a KindInfo,
    /// Its items' fields.
    fields: &'a Fields,
}

impl Bound<'_> {
    /// What is wrong with `name` as `names` of the kind, if anything, at
    /// `place` (`props.columns[1]`).
    fn check(&self, names: Names, name: &str, place: &str) -> Option<PanelError> {
        match names {
            Names::Field(sort) => self.field(sort, name, place),
            Names::Column => {
                let of_part = [PART_STATUS_COLUMN, PART_LENGTH_COLUMN]
                    .into_iter()
                    .find_map(|prefix| Some((name.strip_prefix(prefix)?, prefix)));
                match of_part {
                    Some((slot, prefix)) => self.part(slot, place, prefix),
                    None if BUILT_IN_COLUMNS.contains(&name) => None,
                    None => self.field(None, name, place),
                }
            }
            Names::Part => self.part(name, place, ""),
            Names::Link => {
                let links: Vec<&str> = self.info.links.keys().map(String::as_str).collect();
                (!links.contains(&name)).then(|| {
                    self.missing(ErrorCode::BindingUnresolvable, "link", &links, name, place)
                        .suggest(suggest::near(name, &links))
                })
            }
        }
    }

    /// What is wrong with `name` as a field of `sort`: none there, or one
    /// of another sort; either way, with the nearest fields of the sort. A
    /// link of the kind is a field of no sort: named among a field grid's
    /// fields, it is a picker.
    fn field(&self, sort: Option<FieldSort>, name: &str, place: &str) -> Option<PanelError> {
        let fields = self.fields;
        // A kind that declares no fields says nothing of its items' fields.
        if fields.is_empty() {
            return None;
        }
        if sort.is_none() && self.info.links.contains_key(name) {
            return None;
        }
        let fits =
            |shape: &Shape| sort.is_none_or(|sort| shape::matches(&sort.shape(), shape).is_ok());
        let fitting: Vec<&str> = fields
            .iter()
            .filter(|(_, shape)| fits(shape))
            .map(|(name, _)| name.as_str())
            .collect();
        let what = sort.map_or("field", FieldSort::name);
        let kind = self.kind;
        match fields.get(name) {
            None => {
                let all: Vec<&str> = fields.keys().map(String::as_str).collect();
                let mut near = suggest::near(name, &fitting);
                if near.is_empty() {
                    near = suggest::near(name, &all);
                }
                Some(
                    self.missing(
                        ErrorCode::BindingUnresolvable,
                        "field",
                        &fitting,
                        name,
                        place,
                    )
                    .suggest(near),
                )
            }
            Some(shape) if !fits(shape) => {
                let mut near = suggest::near(name, &fitting);
                if near.is_empty() {
                    near = fitting
                        .iter()
                        .copied()
                        .take(suggest::MAX_SUGGESTIONS)
                        .collect();
                }
                Some(
                    PanelError::new(
                        ErrorCode::ShapeMismatch,
                        format!("{place}: {kind}'s field {name:?} is {shape}, not {what}"),
                    )
                    .expected(expected(kind, what, &fitting))
                    .actual(shape.to_string())
                    .suggest(near),
                )
            }
            Some(_) => None,
        }
    }

    /// What is wrong with `slot` as one of the kind's parts; suggestions
    /// are written with `prefix` (`part_status:`).
    fn part(&self, slot: &str, place: &str, prefix: &str) -> Option<PanelError> {
        let slots: Vec<&str> = self.info.parts.keys().map(String::as_str).collect();
        (!slots.contains(&slot)).then(|| {
            self.missing(ErrorCode::AssetUnavailable, "part", &slots, slot, place)
                .suggest(
                    suggest::near(slot, &slots)
                        .into_iter()
                        .map(|slot| format!("{prefix}{slot}")),
                )
        })
    }

    /// `name` refused as a `what` the kind lacks; `known` are those it has.
    fn missing(
        &self,
        code: ErrorCode,
        what: &str,
        known: &[&str],
        name: &str,
        place: &str,
    ) -> PanelError {
        PanelError::new(
            code,
            format!("{place}: {} has no {what} {name:?}", self.kind),
        )
        .expected(expected(self.kind, what, known))
        .actual(name.to_owned())
    }
}

/// What a name of `kind` of `what` sort may be: one of `known`.
fn expected(kind: &str, what: &str, known: &[&str]) -> String {
    match known.is_empty() {
        true => format!("{kind} has no {what} to name here"),
        false => format!("one of {kind}'s: {}", known.join(", ")),
    }
}

#[cfg(test)]
mod tests;
