//! A kind as one ordered list of pieces.
//!
//! A kind keeps what its items hold in three places: its fields (a JSON
//! Schema), its links to other items, and the slots its files go in. A
//! person, a panel and an agent think of one list: a beat has a name, an
//! act, a summary and a screenplay; a frame has a beat, a shot and a
//! picture. A [`Piece`] is one entry of that list, whichever place holds
//! it, with the shape of its data ([`DataType`]) and how it is shown
//! ([`Shown`], once chosen).
//!
//! What a schema cannot say about a piece is kept beside it, in the
//! schema's [`PIECES_MARK`] annotation: a hint for whoever fills it in, and
//! the component chosen to show it. It is keyed by the piece's name, so it
//! holds notes for links and file slots too.
//!
//! Not to be confused with the pieces of a picture (`image@1`'s `pieces`),
//! which are the named cut-outs one image file is made of.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::schema::humanize;

/// The fields schema annotation that holds each piece's [`Note`], by name:
/// `"x-pieces": {"screenplay": {"hint": "Write the scene"}}`.
pub const PIECES_MARK: &str = "x-pieces";

/// A string field longer than this many characters is prose.
const LONG_OVER: f64 = 200.0;

/// Where a kind keeps a piece.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PieceSource {
    /// One of its fields.
    Field,
    /// One of its links to other items.
    Link,
    /// One of the slots its files go in.
    Part,
}

/// The shape of a piece's data: what is stored, never what it is for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DataType {
    /// A line of text.
    ShortText,
    /// Text of any length.
    LongText,
    /// A number; `whole` when it takes no fraction.
    Number {
        /// Whether it is a whole number.
        whole: bool,
    },
    /// True or false.
    Toggle,
    /// One of these values.
    Choice {
        /// The values, each as text.
        values: Vec<String>,
    },
    /// Any number of these values.
    Tags {
        /// The values, each as text.
        values: Vec<String>,
    },
    /// A list of short lines.
    TextList,
    /// Items of another kind.
    Link {
        /// The kind linked to; `None` links to any.
        kind: Option<String>,
        /// Whether it links to any number of items rather than at most one.
        many: bool,
    },
    /// A list of small records, each with the same columns.
    Rows,
    /// Any other structured value.
    Data,
    /// A day, kept as text (`2026-11-24`); with `time`, a day and a time
    /// of day (`2026-11-24T14:30`).
    Date {
        /// Whether it has a time of day.
        time: bool,
    },
    /// A color, kept as text (`#3366cc`).
    Color,
    /// A web address, kept as text.
    Url,
    /// A file.
    File {
        /// The mime patterns the file may have, such as `image/*`.
        accepts: Vec<String>,
        /// Whether it holds any number of files rather than at most one.
        many: bool,
        /// The contract its file holds to, such as `tile_sheet@1`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        contract: Option<String>,
        /// The kind's values of its contract's spec, such as an image's
        /// width and height.
        #[serde(default, skip_serializing_if = "Map::is_empty")]
        spec: Map<String, Value>,
    },
}

impl DataType {
    /// Its name as a person and a model read it: "long text", "image
    /// file", "link".
    pub fn said(&self) -> String {
        match self {
            Self::ShortText => "short text".to_owned(),
            Self::LongText => "long text".to_owned(),
            Self::Number { whole: true } => "whole number".to_owned(),
            Self::Number { whole: false } => "number".to_owned(),
            Self::Toggle => "yes or no".to_owned(),
            Self::Choice { .. } => "choice".to_owned(),
            Self::Tags { .. } => "tags".to_owned(),
            Self::TextList => "list of lines".to_owned(),
            Self::Link { many: true, .. } => "links".to_owned(),
            Self::Link { many: false, .. } => "link".to_owned(),
            Self::Rows => "rows".to_owned(),
            Self::Data => "data".to_owned(),
            Self::Date { time: false } => "date".to_owned(),
            Self::Date { time: true } => "date and time".to_owned(),
            Self::Color => "color".to_owned(),
            Self::Url => "web address".to_owned(),
            Self::File { accepts, many, .. } => {
                let family = file_family(accepts);
                match many {
                    true => format!("{family} files"),
                    false => format!("{family} file"),
                }
            }
        }
    }
}

/// What a file slot's patterns hold, in a word: `image` for `image/*` or
/// `image/png`, `any` when they name several families or all of them.
pub fn file_family(accepts: &[String]) -> String {
    let mut families = accepts
        .iter()
        .map(|pattern| pattern.split('/').next().unwrap_or(""));
    let first = families.next().unwrap_or("*");
    match first != "*" && !first.is_empty() && families.all(|family| family == first) {
        true => first.to_owned(),
        false => "any".to_owned(),
    }
}

/// The component chosen to show a piece, with its options.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shown {
    /// The component's id in the catalog, such as `text.doc`.
    pub component: String,
    /// The component's options, such as `{"format": "screenplay"}`.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub options: Map<String, Value>,
}

/// What is kept about a piece beside its schema ([`PIECES_MARK`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    /// What to put in it, shown while it is empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// The component chosen to show it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown: Option<Shown>,
}

impl Note {
    /// Whether it says nothing, so it need not be kept.
    pub fn is_empty(&self) -> bool {
        self.hint.is_none() && self.shown.is_none()
    }
}

/// One piece of a kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    /// Its name, unique within the kind.
    pub name: String,
    /// The name a person sees.
    pub label: String,
    /// What it is.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The shape of its data.
    pub data: DataType,
    /// Where the kind keeps it.
    pub source: PieceSource,
    /// What to put in it, shown while it is empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// The component chosen to show it; `None` until one is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown: Option<Shown>,
    /// The file piece whose spec it sets, when it is one of a part's spec
    /// values ([`crate::schema::SPEC_MARK`]): a character's `frame_size`
    /// tunes its `sprite`. It is shown with that piece.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tunes: Option<String>,
}

impl Piece {
    /// A piece named `name` holding `data`, labelled by its name.
    pub fn new(name: &str, data: DataType, source: PieceSource) -> Self {
        Self {
            name: name.to_owned(),
            label: humanize(name),
            description: String::new(),
            data,
            source,
            hint: None,
            shown: None,
            tunes: None,
        }
    }

    /// The piece with `note`'s hint and component.
    #[must_use]
    pub fn noted(mut self, note: Option<&Note>) -> Self {
        if let Some(note) = note {
            self.hint.clone_from(&note.hint);
            self.shown.clone_from(&note.shown);
        }
        self
    }

    /// The piece described as `description`.
    #[must_use]
    pub fn described(mut self, description: &str) -> Self {
        description.clone_into(&mut self.description);
        self
    }
}

/// The notes a fields schema keeps for its kind's pieces, by name. A note
/// that isn't one is left out.
pub fn notes(schema: Option<&Value>) -> BTreeMap<String, Note> {
    schema
        .and_then(|schema| schema.get(PIECES_MARK))
        .and_then(Value::as_object)
        .map(|notes| {
            notes
                .iter()
                .filter_map(|(name, note)| {
                    let note: Note = serde_json::from_value(note.clone()).ok()?;
                    Some((name.clone(), note))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `schema` (a fields schema's own keys) keeping `note` for the piece
/// `name`: an empty note takes the piece's entry out, and the annotation
/// with the last one.
pub fn set_note(schema: &mut Map<String, Value>, name: &str, note: &Note) {
    let mut kept = match schema.remove(PIECES_MARK) {
        Some(Value::Object(notes)) => notes,
        _ => Map::new(),
    };
    kept.remove(name);
    if !note.is_empty() {
        kept.insert(name.to_owned(), serde_json::json!(note));
    }
    if !kept.is_empty() {
        schema.insert(PIECES_MARK.to_owned(), Value::Object(kept));
    }
}

/// The names a fields schema lists first (`x-order`), in order.
pub fn listed_order(schema: Option<&Value>) -> Vec<String> {
    names(schema, "x-order")
}

/// The names `schema` lists under `key`.
fn names(schema: Option<&Value>, key: &str) -> Vec<String> {
    schema
        .and_then(|schema| schema.get(key))
        .and_then(Value::as_array)
        .map(|names| {
            names
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// The pieces a fields schema declares: one per property, the `required`
/// ones first in the order listed, then the rest by name. A property that
/// is one of the kind's links (marked [`crate::schema::LINK_MARK`]) is left
/// to the kind's links.
pub fn field_pieces(schema: Option<&Value>) -> Vec<Piece> {
    let Some(properties) = schema
        .and_then(|schema| schema.get("properties"))
        .and_then(Value::as_object)
    else {
        return Vec::new();
    };
    let notes = notes(schema);
    let mut order = names(schema, "required");
    order.retain(|name| properties.contains_key(name));
    for name in properties.keys() {
        if !order.contains(name) {
            order.push(name.clone());
        }
    }
    order
        .iter()
        .filter_map(|name| properties.get_key_value(name))
        .filter(|(_, property)| property.get(crate::schema::LINK_MARK) != Some(&Value::Bool(true)))
        .map(|(name, property)| {
            let mut piece =
                Piece::new(name, data_type(property), PieceSource::Field).noted(notes.get(name));
            if let Some(title) = property.get("title").and_then(Value::as_str) {
                title.clone_into(&mut piece.label);
            }
            if let Some(description) = property.get("description").and_then(Value::as_str) {
                description.clone_into(&mut piece.description);
            }
            let tunes = property
                .get(crate::schema::SPEC_MARK)
                .and_then(Value::as_str);
            piece.tunes = tunes.map(str::to_owned);
            piece
        })
        .collect()
}

/// The shape of the data a schema property holds.
pub fn data_type(property: &Value) -> DataType {
    if let Some(values) = property.get("enum").and_then(Value::as_array) {
        return DataType::Choice {
            values: as_text(values),
        };
    }
    let type_name = property.get("type").and_then(Value::as_str);
    let items = property.get("items");
    match type_name {
        Some("string") => match (ref_kind(property), formatted(property)) {
            (Some(kind), _) => DataType::Link { kind, many: false },
            (None, Some(data)) => data,
            (None, None) if is_long(property) => DataType::LongText,
            (None, None) => DataType::ShortText,
        },
        Some("number") => DataType::Number { whole: false },
        Some("integer") => DataType::Number { whole: true },
        Some("boolean") => DataType::Toggle,
        Some("array") => {
            if let Some(values) = items
                .and_then(|items| items.get("enum"))
                .and_then(Value::as_array)
            {
                return DataType::Tags {
                    values: as_text(values),
                };
            }
            if let Some(kind) = items.and_then(ref_kind) {
                return DataType::Link { kind, many: true };
            }
            match items
                .and_then(|items| items.get("type"))
                .and_then(Value::as_str)
            {
                Some("string") => DataType::TextList,
                Some("object") => DataType::Rows,
                _ => DataType::Data,
            }
        }
        _ => DataType::Data,
    }
}

/// The `format` a string property has for each shape of data that is kept
/// as text in one set way: a day, a day and a time, a color, a web
/// address. A kind's schema is written with them, and read by them.
pub const FORMATS: [(&str, DataType); 4] = [
    ("date", DataType::Date { time: false }),
    ("date-time", DataType::Date { time: true }),
    ("color", DataType::Color),
    ("uri", DataType::Url),
];

/// The shape of data a string property's `format` says it holds
/// ([`FORMATS`]); `None` for any other format, and for none.
fn formatted(property: &Value) -> Option<DataType> {
    let format = property.get("format").and_then(Value::as_str)?;
    FORMATS
        .iter()
        .find(|(known, _)| *known == format)
        .map(|(_, data)| data.clone())
}

/// The `format` a string property that holds `data` is written with
/// ([`FORMATS`]); `None` for data that is kept another way.
pub fn format_of(data: &DataType) -> Option<&'static str> {
    FORMATS
        .iter()
        .find(|(_, known)| known == data)
        .map(|(format, _)| *format)
}

/// The kind a `format` of `ref:<kind>` names: `Some(None)` for a ref to any
/// kind, `None` when the property is no ref.
fn ref_kind(property: &Value) -> Option<Option<String>> {
    let kind = property
        .get("format")
        .and_then(Value::as_str)?
        .strip_prefix("ref:")?;
    Some((!kind.is_empty()).then(|| kind.to_owned()))
}

/// Whether a string property is prose, by the rule a form uses.
fn is_long(property: &Value) -> bool {
    property.get("format").and_then(Value::as_str) == Some("textarea")
        || property.get("x-multiline") == Some(&Value::Bool(true))
        || property
            .get("maxLength")
            .and_then(Value::as_f64)
            .is_some_and(|limit| limit > LONG_OVER)
}

/// Each value as text: a string as it is, anything else as JSON, a null
/// left out.
fn as_text(values: &[Value]) -> Vec<String> {
    values
        .iter()
        .filter(|value| !value.is_null())
        .map(|value| match value {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        })
        .collect()
}

#[cfg(test)]
mod tests;
