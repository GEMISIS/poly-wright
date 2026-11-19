//! Bindings: the declarative queries a component reads the model through.
//!
//! A binding is one source plus optional extras, written as a YAML map:
//!
//! | Source | YAML | Resolves to |
//! |---|---|---|
//! | item | `{ item: "game.sprite/hero" }`, `{ item: $asset }` | the item's record |
//! | items | `{ items: [brand_asset] }`, `{ items: [task, { status: open }] }`, `{ items: [frame, { beat: $beat }] }` | a collection of records |
//! | linked | `{ linked: ["game.sprite/hero", frames] }` | the linked records |
//! | field | `{ field: ["game.sprite/hero", /size] }` | one field's value |
//! | log | `{ log: { item: $asset, limit: 50 } }` | mutation log entries |
//! | selection | `{ selection: picked }` | the items a selection holds |
//! | named | `sprite` (a bare string) | the spec's named binding `sprite` |
//!
//! The extras: `asset: <slot>` narrows an item (or each item) to one of its
//! parts; `transform: [tf.ocr, { tf: tf.thumbnail, size: 64 }]` pipes the
//! result through catalogued transforms; any other key is a prop handed to
//! the component as written (`cells_from: grid`, `part: layout`), one the
//! component must declare: validation refuses any other.
//!
//! An item reference is a literal `kind/id` key or `$name`, a declared
//! selection.
//!
//! An `items` filter names fields, each with the value an item must have,
//! and links, each with the selection whose item it must point at
//! (`{ beat: $beat }`: the frames of the picked beat). A value written
//! `$name` is always the second ([`pointed_at`]).

use std::collections::BTreeMap;
use std::fmt;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value, json};

/// The keys that name a binding's source.
pub const SOURCE_KEYS: [&str; 6] = ["item", "items", "linked", "field", "log", "selection"];

/// A reference to one item: a literal key or a selection.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ItemRef {
    /// A literal `kind/id` key.
    Key(String),
    /// `$name`: whatever the selection `name` holds.
    Selection(String),
    /// `$name.link`: the item that the one the selection `name` holds
    /// links to through `link`, the first when it links to several. What
    /// a part beside a list shows of what the picked item owns (a
    /// system's tuning numbers), following the list as `$name` does.
    Linked {
        /// The selection whose item is followed.
        selection: String,
        /// The link (ref slot) name.
        link: String,
    },
}

impl ItemRef {
    /// Parse `text`: `$name` is a selection, `$name.link` what its item
    /// links to, anything else a key.
    pub fn parse(text: &str) -> ItemRef {
        let Some(name) = text.strip_prefix('$') else {
            return ItemRef::Key(text.to_owned());
        };
        match name.split_once('.') {
            Some((selection, link)) => ItemRef::Linked {
                selection: selection.to_owned(),
                link: link.to_owned(),
            },
            None => ItemRef::Selection(name.to_owned()),
        }
    }

    /// The selection it reads, for a `$name` or `$name.link` reference.
    pub fn selection(&self) -> Option<&str> {
        match self {
            ItemRef::Selection(name) => Some(name),
            ItemRef::Linked { selection, .. } => Some(selection),
            ItemRef::Key(_) => None,
        }
    }

    /// The link it follows from its selection's item, for `$name.link`.
    pub fn link(&self) -> Option<&str> {
        match self {
            ItemRef::Linked { link, .. } => Some(link),
            _ => None,
        }
    }
}

impl fmt::Display for ItemRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ItemRef::Key(key) => f.write_str(key),
            ItemRef::Selection(name) => write!(f, "${name}"),
            ItemRef::Linked { selection, link } => write!(f, "${selection}.{link}"),
        }
    }
}

impl Serialize for ItemRef {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for ItemRef {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer).map(|text| ItemRef::parse(&text))
    }
}

/// What a log binding shows. Every part narrows; none shows the whole log.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LogFilter {
    /// Only entries touching this item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<ItemRef>,
    /// Only entries touching items of this kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Only entries by this actor (`user`, an agent id, `external`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor: Option<String>,
    /// At most this many entries, newest first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
}

/// The item an `items` filter's `value` says a link must point at: the
/// `$name` (or `$name.link`) it is written as. `None` for any other value,
/// which is one a field must have.
pub fn pointed_at(value: &Value) -> Option<ItemRef> {
    let text = value.as_str()?;
    text.starts_with('$').then(|| ItemRef::parse(text))
}

/// The selection an `items` filter's `value` reads, when it is written
/// `$name` ([`pointed_at`]).
fn pointed_selection(value: &Value) -> Option<&str> {
    let name = value.as_str()?.strip_prefix('$')?;
    name.split('.').next()
}

/// Where a binding's data comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    /// The spec's named binding (in `bindings:`), referenced by name.
    Named(String),
    /// One item.
    Item(ItemRef),
    /// Every item of a kind whose fields and links match `filter`.
    Items {
        /// The kind.
        kind: String,
        /// Field values every item must have (`{status: open}`), or one of
        /// a list of them (`{status: [open, held]}`; a list field holds
        /// one), matched as a ref's `where` is; and the items its links
        /// must point at, each a selection's (`{beat: $beat}`,
        /// [`pointed_at`]): none are listed while that selection is empty.
        /// Empty for all.
        filter: Map<String, Value>,
    },
    /// The items `from`'s link `link` points at.
    Linked {
        /// The item whose refs are followed.
        from: ItemRef,
        /// The link (ref slot) name.
        link: String,
    },
    /// One field of an item, by JSON Pointer.
    Field {
        /// The item.
        item: ItemRef,
        /// A JSON Pointer into its fields (`/size/width`).
        path: String,
    },
    /// Mutation log entries.
    Log(LogFilter),
    /// The items a declared selection holds.
    Selection(String),
}

/// One transform step: a catalogued transform id plus its params.
#[derive(Debug, Clone, PartialEq)]
pub struct TransformStep {
    /// The transform id (`tf.thumbnail`).
    pub id: String,
    /// Its params, checked against the transform's params schema.
    pub params: Map<String, Value>,
}

impl TransformStep {
    /// The step `id` with no params.
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            params: Map::new(),
        }
    }

    /// The step as YAML writes it: a bare id, or `{tf: id, ..params}`.
    pub fn to_value(&self) -> Value {
        id_with_params("tf", &self.id, &self.params)
    }

    /// Read a step from its YAML form.
    pub fn from_value(value: Value) -> Result<Self, String> {
        let (id, params) = split_id("tf", "a transform step", value)?;
        Ok(Self { id, params })
    }
}

/// A binding: a source, an optional asset slot, transform steps and props.
#[derive(Debug, Clone, PartialEq)]
pub struct Binding {
    /// Where the data comes from.
    pub source: Source,
    /// The part (asset slot) to narrow each item to.
    pub asset: Option<String>,
    /// Transforms applied in order.
    pub transform: Vec<TransformStep>,
    /// Every other key, handed to the component as written.
    pub props: BTreeMap<String, Value>,
}

impl Binding {
    /// A binding to `source` with no extras.
    pub fn new(source: Source) -> Self {
        Self {
            source,
            asset: None,
            transform: Vec::new(),
            props: BTreeMap::new(),
        }
    }

    /// The selections this binding reads (`$name` and `selection: name`),
    /// in order of appearance.
    pub fn selections(&self) -> Vec<&str> {
        let reference = match &self.source {
            Source::Item(item) | Source::Linked { from: item, .. } | Source::Field { item, .. } => {
                item.selection()
            }
            Source::Log(filter) => filter.item.as_ref().and_then(ItemRef::selection),
            Source::Selection(name) => Some(name.as_str()),
            Source::Items { filter, .. } => {
                return filter.values().filter_map(pointed_selection).collect();
            }
            Source::Named(_) => None,
        };
        reference.into_iter().collect()
    }

    /// The binding as YAML writes it.
    pub fn to_value(&self) -> Value {
        let (key, value) = match &self.source {
            Source::Named(name) => return Value::String(name.clone()),
            Source::Item(item) => ("item", json!(item.to_string())),
            Source::Items { kind, filter } if filter.is_empty() => ("items", json!([kind])),
            Source::Items { kind, filter } => ("items", json!([kind, filter])),
            Source::Linked { from, link } => ("linked", json!([from.to_string(), link])),
            Source::Field { item, path } => ("field", json!([item.to_string(), path])),
            Source::Log(filter) => ("log", json!(filter)),
            Source::Selection(name) => ("selection", json!(name)),
        };
        let mut map = Map::new();
        map.insert(key.to_owned(), value);
        if let Some(asset) = &self.asset {
            map.insert("asset".to_owned(), json!(asset));
        }
        if !self.transform.is_empty() {
            let steps: Vec<Value> = self.transform.iter().map(TransformStep::to_value).collect();
            map.insert("transform".to_owned(), Value::Array(steps));
        }
        for (name, value) in &self.props {
            map.insert(name.clone(), value.clone());
        }
        Value::Object(map)
    }

    /// Read a binding from its YAML form; the message says what is wrong.
    pub fn from_value(value: Value) -> Result<Self, String> {
        let mut map = match value {
            Value::String(name) => return Ok(Self::new(Source::Named(name))),
            Value::Object(map) => map,
            other => {
                return Err(format!(
                    "a binding is a map such as {{ item: \"kind/id\" }} or a named binding's \
                     name, not {}",
                    crate::pointer::describe(&other)
                ));
            }
        };
        let present: Vec<&str> = SOURCE_KEYS
            .into_iter()
            .filter(|key| map.contains_key(*key))
            .collect();
        let key = match present.as_slice() {
            [one] => *one,
            [] => {
                return Err(format!("a binding needs one of {}", SOURCE_KEYS.join(", ")));
            }
            many => {
                return Err(format!(
                    "a binding has one source, not {}",
                    many.join(" and ")
                ));
            }
        };
        let raw = map.remove(key).unwrap_or_default();
        let source = source(key, raw)?;
        let asset = match map.remove("asset") {
            None => None,
            Some(Value::String(slot)) => Some(slot),
            Some(other) => {
                return Err(format!(
                    "asset is a part slot name, not {}",
                    crate::pointer::describe(&other)
                ));
            }
        };
        let transform = match map.remove("transform") {
            None => Vec::new(),
            Some(Value::Array(steps)) => steps
                .into_iter()
                .map(TransformStep::from_value)
                .collect::<Result<_, _>>()?,
            Some(one) => vec![TransformStep::from_value(one)?],
        };
        Ok(Self {
            source,
            asset,
            transform,
            props: map.into_iter().collect(),
        })
    }
}

/// The source under `key`, from its YAML value.
fn source(key: &str, raw: Value) -> Result<Source, String> {
    match key {
        "item" => {
            typed::<ItemRef>(raw, "item is a \"kind/id\" key or $selection").map(Source::Item)
        }
        "items" => items(raw),
        "linked" => pair(raw, "linked", "from", "link").and_then(|(from, link)| {
            Ok(Source::Linked {
                from: typed(from, "linked's item is a \"kind/id\" key or $selection")?,
                link: typed(link, "linked's link is a link name")?,
            })
        }),
        "field" => pair(raw, "field", "item", "path").and_then(|(item, path)| {
            Ok(Source::Field {
                item: typed(item, "field's item is a \"kind/id\" key or $selection")?,
                path: typed(path, "field's path is a JSON Pointer such as /size/width")?,
            })
        }),
        "log" => match raw {
            Value::Null => Ok(Source::Log(LogFilter::default())),
            raw => typed(raw, "log is a map of item, kind, actor and limit").map(Source::Log),
        },
        _ => typed(raw, "selection is a declared selection's name").map(Source::Selection),
    }
}

/// `items`: `kind`, `[kind]`, `[kind, filter]` or `{kind, filter}`.
fn items(raw: Value) -> Result<Source, String> {
    let shape = "items is [kind] or [kind, {field: value}]";
    let (kind, filter) = match raw {
        Value::String(kind) => (Value::String(kind), Value::Null),
        Value::Array(mut parts) if (1..=2).contains(&parts.len()) => {
            let filter = if parts.len() == 2 {
                parts.pop().unwrap_or_default()
            } else {
                Value::Null
            };
            (parts.pop().unwrap_or_default(), filter)
        }
        Value::Object(mut map) => (
            map.remove("kind").unwrap_or_default(),
            map.remove("filter").unwrap_or_default(),
        ),
        _ => return Err(shape.to_owned()),
    };
    let filter = match filter {
        Value::Null => Map::new(),
        filter => typed(filter, shape)?,
    };
    Ok(Source::Items {
        kind: typed(kind, shape)?,
        filter,
    })
}

/// A two-part source: `[a, b]` or `{first: a, second: b}`.
fn pair(raw: Value, key: &str, first: &str, second: &str) -> Result<(Value, Value), String> {
    match raw {
        Value::Array(parts) if parts.len() == 2 => {
            let mut parts = parts.into_iter();
            Ok((
                parts.next().unwrap_or_default(),
                parts.next().unwrap_or_default(),
            ))
        }
        Value::Object(mut map) => Ok((
            map.remove(first).unwrap_or_default(),
            map.remove(second).unwrap_or_default(),
        )),
        _ => Err(format!("{key} is [{first}, {second}]")),
    }
}

/// `raw` as a `T`, or `message` with serde's reason.
pub(crate) fn typed<T: DeserializeOwned>(raw: Value, message: &str) -> Result<T, String> {
    serde_json::from_value(raw).map_err(|why| format!("{message} ({why})"))
}

/// `id` alone when `params` is empty, else `{key: id, ..params}`.
pub(crate) fn id_with_params(key: &str, id: &str, params: &Map<String, Value>) -> Value {
    if params.is_empty() {
        return Value::String(id.to_owned());
    }
    let mut map = Map::new();
    map.insert(key.to_owned(), Value::String(id.to_owned()));
    map.extend(params.clone());
    Value::Object(map)
}

/// The id and params of a bare id or `{key: id, ..params}`.
pub(crate) fn split_id(
    key: &str,
    what: &str,
    value: Value,
) -> Result<(String, Map<String, Value>), String> {
    match value {
        Value::String(id) => Ok((id, Map::new())),
        Value::Object(mut map) => match map.remove(key) {
            Some(Value::String(id)) => Ok((id, map)),
            _ => Err(format!("{what} needs `{key}: <id>`")),
        },
        other => Err(format!(
            "{what} is an id or a map with `{key}: <id>`, not {}",
            crate::pointer::describe(&other)
        )),
    }
}

/// A JSON value that serializes with the keys in `first` leading, in that
/// order, then the rest in map order: what keeps `template:` first in a
/// layout and the source first in a binding, in formats that keep order.
pub(crate) struct Ordered<'a> {
    /// The value.
    pub value: Value,
    /// The keys that lead.
    pub first: &'a [&'a str],
}

impl Serialize for Ordered<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let Value::Object(map) = &self.value else {
            return self.value.serialize(serializer);
        };
        let leading = self.first.iter().filter_map(|key| map.get_key_value(*key));
        let rest = map
            .iter()
            .filter(|(key, _)| !self.first.contains(&key.as_str()));
        let entries: Vec<(&String, &Value)> = leading.chain(rest).collect();
        serializer
            .serialize_map(Some(entries.len()))
            .and_then(|mut out| {
                let written = entries
                    .iter()
                    .try_for_each(|(key, value)| out.serialize_entry(*key, *value));
                written.and_then(|()| out.end())
            })
    }
}

/// Serialize and deserialize through the JSON value `to_value` builds and
/// `from_value` reads, with the `first` keys leading.
macro_rules! via_value {
    ($ty:ty, $first:expr) => {
        impl ::serde::Serialize for $ty {
            fn serialize<S: ::serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                let ordered = $crate::binding::Ordered {
                    value: self.to_value(),
                    first: $first,
                };
                ::serde::Serialize::serialize(&ordered, serializer)
            }
        }

        impl<'de> ::serde::Deserialize<'de> for $ty {
            fn deserialize<D: ::serde::Deserializer<'de>>(
                deserializer: D,
            ) -> Result<Self, D::Error> {
                <::serde_json::Value as ::serde::Deserialize>::deserialize(deserializer).and_then(
                    |value| {
                        <$ty>::from_value(value).map_err(<D::Error as ::serde::de::Error>::custom)
                    },
                )
            }
        }
    };
}

pub(crate) use via_value;

/// The keys a binding writes first: its source, then its extras.
const BINDING_ORDER: &[&str] = &[
    "item",
    "items",
    "linked",
    "field",
    "log",
    "selection",
    "asset",
    "transform",
];

via_value!(Binding, BINDING_ORDER);
via_value!(TransformStep, &["tf"]);

#[cfg(test)]
mod tests;
