//! Structural shapes: what a binding resolves to, and what components,
//! packs and transforms accept.
//!
//! Matching is structural. [`matches()`]`(accepts, actual)` succeeds when
//! every value of shape `actual` is one `accepts` can take: a record needs
//! at least the accepted fields (extra fields are fine), a collection's
//! members must match, an asset's mime pattern must be covered (`image/*`
//! takes `image/png`), and an enum's values must be a subset. `any` on
//! either side matches, so an unknown shape never blocks.
//!
//! Shapes serialize compactly: unit shapes as their name (`"text"`), the
//! others as a one-key object (`{"asset": "image/*"}`,
//! `{"collection": {"record": {}}}`).

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::mime::MimePattern;

/// A structural shape.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    /// Anything: matches, and is matched by, every shape.
    Any,
    /// A string.
    Text,
    /// A number.
    Number,
    /// `true` or `false`.
    Bool,
    /// One of these strings.
    Enum(Vec<String>),
    /// A reference to an item, of this kind when known.
    ItemRef(Option<String>),
    /// A file asset whose mime type the pattern covers.
    Asset(MimePattern),
    /// Rows and columns of cells.
    Grid,
    /// A numeric series (points over an axis).
    Series,
    /// Prose or code: a document (plain text is one too).
    Document,
    /// An item record: these fields at least.
    Record(BTreeMap<String, Shape>),
    /// Many of the inner shape.
    Collection(Box<Shape>),
    /// Any one of these shapes (for what a component accepts).
    OneOf(Vec<Shape>),
}

/// Why an actual shape does not fit an accepted one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mismatch {
    /// Where inside the shape, such as `fields.title` or `[]`; empty at
    /// the top.
    pub path: String,
    /// The accepted shape there.
    pub expected: String,
    /// The actual shape there.
    pub actual: String,
}

impl fmt::Display for Mismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.path.is_empty() {
            write!(f, "expected {}, got {}", self.expected, self.actual)
        } else {
            write!(
                f,
                "at {}: expected {}, got {}",
                self.path, self.expected, self.actual
            )
        }
    }
}

impl Shape {
    /// `asset` of `pattern` (`image/*`); [`Shape::Any`] when the pattern
    /// does not parse, for catalog tables written as literals.
    pub fn asset(pattern: &str) -> Shape {
        MimePattern::parse(pattern).map_or(Shape::Any, Shape::Asset)
    }

    /// A record with no required fields: any item.
    pub fn any_record() -> Shape {
        Shape::Record(BTreeMap::new())
    }

    /// A collection of `inner`.
    pub fn collection(inner: Shape) -> Shape {
        Shape::Collection(Box::new(inner))
    }

    /// A record with these fields.
    pub fn record<'a>(fields: impl IntoIterator<Item = (&'a str, Shape)>) -> Shape {
        Shape::Record(
            fields
                .into_iter()
                .map(|(name, shape)| (name.to_owned(), shape))
                .collect(),
        )
    }

    /// The shape of the field at the JSON Pointer `pointer` inside this
    /// record shape (`/size/width`), or `None` when the record has no such
    /// field. `any` answers `any` for every pointer.
    pub fn field(&self, pointer: &str) -> Option<Shape> {
        let mut here = self.clone();
        for token in pointer.split('/').skip(1) {
            let token = token.replace("~1", "/").replace("~0", "~");
            here = match here {
                Shape::Any => Shape::Any,
                Shape::Record(fields) => fields.get(&token)?.clone(),
                Shape::Collection(inner) if token.parse::<usize>().is_ok() => *inner,
                _ => return None,
            };
        }
        Some(here)
    }

    /// The field names of a record shape, for suggestions.
    pub fn field_names(&self) -> Vec<String> {
        match self {
            Shape::Record(fields) => fields.keys().cloned().collect(),
            _ => Vec::new(),
        }
    }
}

impl fmt::Display for Shape {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Shape::Any => f.write_str("any"),
            Shape::Text => f.write_str("text"),
            Shape::Number => f.write_str("number"),
            Shape::Bool => f.write_str("bool"),
            Shape::Enum(values) => write!(f, "enum({})", values.join(", ")),
            Shape::ItemRef(None) => f.write_str("item_ref"),
            Shape::ItemRef(Some(kind)) => write!(f, "item_ref({kind})"),
            Shape::Asset(pattern) => write!(f, "asset({pattern})"),
            Shape::Grid => f.write_str("grid"),
            Shape::Series => f.write_str("series"),
            Shape::Document => f.write_str("document"),
            Shape::Record(fields) => {
                let inner: Vec<String> = fields
                    .iter()
                    .map(|(name, shape)| format!("{name}: {shape}"))
                    .collect();
                write!(f, "record{{{}}}", inner.join(", "))
            }
            Shape::Collection(inner) => write!(f, "collection({inner})"),
            Shape::OneOf(shapes) => {
                let inner: Vec<String> = shapes.iter().map(Shape::to_string).collect();
                write!(f, "one_of({})", inner.join(" | "))
            }
        }
    }
}

/// Whether a value of shape `actual` fits where `accepts` is accepted; the
/// first place it does not otherwise.
pub fn matches(accepts: &Shape, actual: &Shape) -> Result<(), Mismatch> {
    fits(accepts, actual, "")
}

/// [`matches`] at `path`.
fn fits(accepts: &Shape, actual: &Shape, path: &str) -> Result<(), Mismatch> {
    let miss = || Mismatch {
        path: path.to_owned(),
        expected: accepts.to_string(),
        actual: actual.to_string(),
    };
    match (accepts, actual) {
        (Shape::Any, _) | (_, Shape::Any) => Ok(()),
        (_, Shape::OneOf(options)) => options
            .iter()
            .try_for_each(|option| fits(accepts, option, path)),
        (Shape::OneOf(options), _) => {
            let results: Vec<Result<(), Mismatch>> = options
                .iter()
                .map(|option| fits(option, actual, path))
                .collect();
            if results.iter().any(Result::is_ok) {
                Ok(())
            } else {
                Err(miss())
            }
        }
        (Shape::Text, Shape::Text | Shape::Enum(_))
        | (Shape::Number, Shape::Number)
        | (Shape::Bool, Shape::Bool)
        | (Shape::Grid, Shape::Grid)
        | (Shape::Series, Shape::Series)
        | (Shape::Document, Shape::Document | Shape::Text | Shape::Enum(_)) => Ok(()),
        (Shape::Enum(allowed), Shape::Enum(values)) => {
            if values.iter().all(|value| allowed.contains(value)) {
                Ok(())
            } else {
                Err(miss())
            }
        }
        (Shape::ItemRef(want), Shape::ItemRef(have)) => match (want, have) {
            (None, _) => Ok(()),
            (Some(want), Some(have)) if want == have => Ok(()),
            _ => Err(miss()),
        },
        // A file of any type might be the one wanted: it is checked when
        // it is shown, not refused here.
        (Shape::Asset(want), Shape::Asset(have)) => {
            if want.covers(have) || *have == MimePattern::Any {
                Ok(())
            } else {
                Err(miss())
            }
        }
        (Shape::Record(want), Shape::Record(have)) => {
            for (name, shape) in want {
                let here = join(path, &format!("fields.{name}"));
                match have.get(name) {
                    Some(actual) => fits(shape, actual, &here)?,
                    None => {
                        return Err(Mismatch {
                            path: here,
                            expected: shape.to_string(),
                            actual: "no such field".to_owned(),
                        });
                    }
                }
            }
            Ok(())
        }
        (Shape::Collection(want), Shape::Collection(have)) => fits(want, have, &join(path, "[]")),
        _ => Err(miss()),
    }
}

/// `path` then `step`, dot-separated.
fn join(path: &str, step: &str) -> String {
    if path.is_empty() {
        step.to_owned()
    } else {
        format!("{path}.{step}")
    }
}

#[cfg(test)]
mod tests;
