//! The fields of a kind, as a form edits them: read from the kind's JSON
//! Schema subset (an object of string, enum, number, integer, boolean,
//! array and ref properties), or, for a kind with no schema, guessed from
//! the item's own values so every kind still renders. Pure and unit-tested
//! without a window.
//!
//! A list of objects whose properties are all simple ([`FieldKind::Rows`])
//! is a field too (at the top of the item, not in a nested object), edited
//! as rows: live run 2026-11-10's tile set could
//! not have its tiles entered, its form showed them as an empty line and
//! the agent then refused the set for having none.

use panel_spec::piece::{DataType, Shown};
pub use panel_spec::schema::start::row_noun;
use panel_spec::schema::{LINK_MARK, WHERE_MARK, WHERE_PROBLEM_MARK};
pub use panel_spec::schema::{humanize, plural};
use serde_json::{Map, Value};

/// What a field edits.
#[derive(Debug, Clone, PartialEq)]
pub enum FieldKind {
    /// A string.
    Text,
    /// One of these values.
    Choice(Vec<Value>),
    /// Any number.
    Number,
    /// A whole number.
    Integer,
    /// True or false.
    Bool,
    /// A day, typed as `2026-11-24`; with `time`, a day and a time of day
    /// (a string whose `format` is `date` or `date-time`).
    Date {
        /// Whether it has a time of day.
        time: bool,
    },
    /// A color, as `#3366cc` (a string whose `format` is `color`).
    Color,
    /// A web address (a string whose `format` is `uri`).
    Url,
    /// A list of strings.
    Strings,
    /// Any number of these values, picked as chips (a list whose items are
    /// an `enum`).
    Chips(Vec<Value>),
    /// An item of this kind, picked from the kind's items (a string whose
    /// `format` is `ref:<kind>`), or a list of them when `many`.
    Item {
        /// The kind it links to.
        kind: String,
        /// Whether it is a list of items rather than one.
        many: bool,
        /// Whether it is one of the item's links (marked
        /// [`panel_spec::schema::LINK_MARK`]) rather than a field: its
        /// value is what the link points at.
        link: bool,
        /// Which of the kind's items it takes (its
        /// [`panel_spec::schema::WHERE_MARK`]): field name to a value, or
        /// to a list of them; empty takes every one.
        filter: Map<String, Value>,
        /// What is wrong with its `where`, when it no longer fits the kind
        /// it links to ([`panel_spec::schema::WHERE_PROBLEM_MARK`]).
        problem: Option<String>,
    },
    /// A nested object's fields (one level deep).
    Object(Vec<Field>),
    /// A list of objects, edited as rows: these are its columns, each a
    /// property of an element (its pointer is relative to the element),
    /// and each one of the kinds a cell can edit ([`FieldKind::is_cell`]).
    /// A tile sheet's tiles, each a name, a shape and a look.
    Rows(Vec<Field>),
    /// Something the form can't edit; it is shown as it is.
    Unsupported,
}

impl Field {
    /// What a field holds: `found`, the value its item or row has for it,
    /// else its default, else none. One rule for a form's own fields and a
    /// table's cells.
    pub fn held<'a>(&'a self, found: Option<&'a Value>) -> Option<&'a Value> {
        found.or(self.default.as_ref())
    }
}

impl FieldKind {
    /// Whether a value of this kind is edited in one cell of a row: text,
    /// a date, a color, a web address, a choice, a number, a toggle or a
    /// list of strings or chips, not an item, an object or more rows.
    pub fn is_cell(&self) -> bool {
        matches!(
            self,
            Self::Text
                | Self::Date { .. }
                | Self::Color
                | Self::Url
                | Self::Choice(_)
                | Self::Number
                | Self::Integer
                | Self::Bool
                | Self::Strings
                | Self::Chips(_)
        )
    }
}

/// One form field.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    /// Its property name.
    pub key: String,
    /// Its JSON Pointer in the item's fields.
    pub pointer: String,
    /// What it is called.
    pub label: String,
    /// A line of help under it.
    pub help: Option<String>,
    /// What to put in it, shown while it is empty: its piece's hint in
    /// its kind's schema ([`panel_spec::piece::PIECES_MARK`]).
    pub hint: Option<String>,
    /// What it edits.
    pub kind: FieldKind,
    /// Whether it is prose, edited in a tall, growing box: the schema says
    /// `format: "textarea"` or `x-multiline: true`, or allows more than
    /// [`MULTILINE_OVER`] characters.
    pub multiline: bool,
    /// The least number, or the fewest characters.
    pub min: Option<f64>,
    /// The most.
    pub max: Option<f64>,
    /// What a number counts, from a `format` of `unit:<unit>`.
    pub unit: Option<String>,
    /// Whether a number is shown as a slider: the schema asks for it with
    /// `x-widget: "slider"`, and it has both bounds.
    pub slider: bool,
    /// What it holds while the item holds nothing for it: its schema's
    /// `default`, such as a part's spec value its kind gives every item.
    pub default: Option<Value>,
    /// What one element of it is called, when it is a list: its items'
    /// `title` ("Tile").
    pub each: Option<String>,
    /// Whether its object's schema lists it as `required`: a row added to
    /// a [`FieldKind::Rows`] list starts with it.
    pub required: bool,
    /// Its own schema, when it was read from one: what a value typed
    /// into it is held to, and, for a list of rows
    /// ([`FieldKind::Rows`]), what a row added to it starts by.
    pub schema: Option<Value>,
    /// The item's field whose value it takes while it is left empty, for
    /// a column of a list of rows ([`panel_spec::schema::INHERITS_MARK`]):
    /// a state with no frame rate of its own plays at the sprite's.
    pub inherits: Option<String>,
    /// The component its piece chose, with its options, when the form was
    /// told one it draws ([`choose`]); `None` for a field drawn by what its
    /// schema says alone.
    pub shown: Option<Shown>,
}

/// The components a form draws a field as, by the id a piece chooses: every
/// described component that is a field of its item's form.
pub const FORM_COMPONENTS: [&str; 13] = [
    "text.line",
    "text.area",
    "text.list",
    "choice",
    "tags",
    "number",
    "toggle",
    "date",
    "color",
    "url",
    "link",
    "rows",
    "data",
];

/// Tell `fields` the component each one's piece chose: `shown` is a form's
/// [`panel_spec::catalog::FIELDS_SHOWN`] prop, the choices by field name. A
/// field it leaves out, or whose choice is no component a form draws
/// ([`FORM_COMPONENTS`]), stays as its schema says.
pub fn choose(fields: &mut [Field], shown: Option<&Value>) {
    let Some(shown) = shown.and_then(Value::as_object) else {
        return;
    };
    for field in fields {
        let chosen = shown
            .get(&field.key)
            .and_then(|chosen| serde_json::from_value::<Shown>(chosen.clone()).ok())
            .filter(|chosen| FORM_COMPONENTS.contains(&chosen.component.as_str()));
        if let Some(chosen) = chosen {
            field.choose(chosen);
        }
    }
}

impl Field {
    /// Draw the field as the component `shown`, which its piece chose: text
    /// is a line or a box of several by the component, whatever its schema
    /// would have got, and the component's options are kept for its
    /// control ([`Self::option`]).
    pub fn choose(&mut self, shown: Shown) {
        match (shown.component.as_str(), &self.kind) {
            ("text.line", FieldKind::Text) => self.multiline = false,
            ("text.area", FieldKind::Text) => self.multiline = true,
            _ => {}
        }
        self.shown = Some(shown);
    }

    /// The option `name` of the component the field's piece chose.
    pub fn option(&self, name: &str) -> Option<&Value> {
        self.shown.as_ref()?.options.get(name)
    }
}

/// A text field whose `maxLength` is over this many characters is multiline.
pub const MULTILINE_OVER: f64 = 200.0;

/// The fields of an object `schema`, in the order they are shown.
pub fn from_schema(schema: &Value) -> Vec<Field> {
    object_fields(schema, "", 0)
}

/// The fields of an item with no schema, guessed from its `values`: text,
/// numbers, booleans and lists of strings are shown, anything else as it
/// is.
pub fn from_values(values: &Map<String, Value>) -> Vec<Field> {
    values
        .iter()
        .map(|(key, value)| Field {
            key: key.clone(),
            pointer: format!("/{key}"),
            label: humanize(key),
            help: None,
            hint: None,
            kind: match value {
                Value::String(_) => FieldKind::Text,
                Value::Number(_) => FieldKind::Number,
                Value::Bool(_) => FieldKind::Bool,
                Value::Array(items) if items.iter().all(Value::is_string) => FieldKind::Strings,
                _ => FieldKind::Unsupported,
            },
            multiline: value.as_str().is_some_and(|text| text.contains('\n')),
            min: None,
            max: None,
            unit: None,
            slider: false,
            default: None,
            each: None,
            required: false,
            schema: None,
            inherits: None,
            shown: None,
        })
        .collect()
}

/// The fields of the object `schema` at `pointer`, `depth` levels down.
fn object_fields(schema: &Value, pointer: &str, depth: usize) -> Vec<Field> {
    let empty = Map::new();
    let required = names(schema, "required");
    let notes = panel_spec::piece::notes(Some(schema));
    let properties = schema
        .get("properties")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    ordered(schema, properties)
        .into_iter()
        .map(|(key, property)| {
            let at = format!("{pointer}/{key}");
            let text = |name: &str| {
                property
                    .get(name)
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            };
            let bound = |names: [&str; 2]| {
                names
                    .iter()
                    .find_map(|name| property.get(*name).and_then(Value::as_f64))
            };
            let min = bound(["minimum", "minLength"]);
            let max = bound(["maximum", "maxLength"]);
            let kind = kind(property, &at, depth);
            let numeric = matches!(kind, FieldKind::Number | FieldKind::Integer);
            let slider = numeric
                && slides(
                    property.get("x-widget") == Some(&Value::from("slider")),
                    min,
                    max,
                );
            Field {
                schema: Some(property.clone()),
                key: key.clone(),
                label: text("title").unwrap_or_else(|| humanize(key)),
                help: text("description"),
                hint: notes.get(key).and_then(|note| note.hint.clone()),
                unit: property
                    .get("format")
                    .and_then(Value::as_str)
                    .and_then(|format| format.strip_prefix("unit:"))
                    .map(str::to_owned),
                slider,
                kind,
                multiline: multiline(property),
                min,
                max,
                default: property.get("default").cloned(),
                each: property
                    .pointer("/items/title")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                required: required.contains(&key.as_str()),
                inherits: property
                    .get(panel_spec::schema::INHERITS_MARK)
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                pointer: at,
                shown: None,
            }
        })
        .collect()
}

/// The properties of `schema` in the order its fields are shown: the
/// schema's `x-order` (a list of names) first, then the `required` ones in
/// the order they are listed, then the rest by name.
fn ordered<'a>(schema: &Value, properties: &'a Map<String, Value>) -> Vec<(&'a String, &'a Value)> {
    let mut first: Vec<&str> = names(schema, "x-order");
    first.extend(names(schema, "required"));
    let mut out: Vec<(&String, &Value)> = Vec::new();
    for name in first {
        let seen = out.iter().any(|(key, _)| key.as_str() == name);
        if let Some(entry) = properties.get_key_value(name).filter(|_| !seen) {
            out.push(entry);
        }
    }
    for entry in properties {
        if !out.iter().any(|(key, _)| *key == entry.0) {
            out.push(entry);
        }
    }
    out
}

/// The names `schema` lists under `key` (its `required` or `x-order`).
fn names<'a>(schema: &'a Value, key: &str) -> Vec<&'a str> {
    schema
        .get(key)
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

/// How many `rows` a list labelled `label` holds: "3 tiles" by its row's
/// name ([`row_noun`]), else by the label as it is ("3 Tiles to draw").
pub fn count_rows(rows: usize, label: &str, each: Option<&str>) -> String {
    match row_noun(label, each) {
        Some(noun) => count_of(rows, &noun),
        None => format!("{rows} {label}"),
    }
}

/// How many `rows` a list of `noun`s holds, as "1 tile" or "6 tiles".
pub fn count_of(rows: usize, noun: &str) -> String {
    match rows {
        1 => format!("1 {noun}"),
        _ => format!("{rows} {}", plural(noun)),
    }
}

/// Whether a number is a slider: it asked for one and has a range to slide
/// over.
fn slides(asked: bool, min: Option<f64>, max: Option<f64>) -> bool {
    match (asked, min, max) {
        (true, Some(low), Some(high)) => high > low,
        _ => false,
    }
}

/// The step of a slider over a fractional number from `low` to `high`: a
/// power of ten giving about a hundred stops, so it reads `0.25`, not
/// `0.2500000001`.
pub fn slider_step(low: f64, high: f64) -> f64 {
    let stops = ((high - low) / 100.0).log10() + 1e-9;
    10f64.powf(stops.floor())
}

/// The kind a `format` of `ref:<kind>` names.
fn ref_kind(schema: &Value) -> Option<String> {
    let format = schema.get("format")?.as_str()?;
    format.strip_prefix("ref:").map(str::to_owned)
}

/// Whether a property is one of the item's links ([`LINK_MARK`]).
fn is_link(property: &Value) -> bool {
    property.get(LINK_MARK) == Some(&Value::Bool(true))
}

/// Which items a link property takes ([`WHERE_MARK`]); empty for all.
fn where_of(property: &Value) -> Map<String, Value> {
    property
        .get(WHERE_MARK)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

/// What is wrong with a link property's `where` ([`WHERE_PROBLEM_MARK`]).
fn where_problem(property: &Value) -> Option<String> {
    property
        .get(WHERE_PROBLEM_MARK)
        .and_then(Value::as_str)
        .map(str::to_owned)
}

/// Whether a string property is prose.
fn multiline(property: &Value) -> bool {
    property.get("format").and_then(Value::as_str) == Some("textarea")
        || property.get("x-multiline") == Some(&Value::Bool(true))
        || property
            .get("maxLength")
            .and_then(Value::as_f64)
            .is_some_and(|limit| limit > MULTILINE_OVER)
}

/// What a property edits.
fn kind(property: &Value, pointer: &str, depth: usize) -> FieldKind {
    if let Some(options) = property.get("enum").and_then(Value::as_array) {
        return FieldKind::Choice(options.clone());
    }
    let type_name = property.get("type").and_then(Value::as_str);
    if type_name == Some("array")
        && let Some(options) = property.pointer("/items/enum").and_then(Value::as_array)
    {
        return FieldKind::Chips(options.clone());
    }
    if type_name == Some("array")
        && let Some(kind) = property.get("items").and_then(ref_kind)
    {
        return FieldKind::Item {
            kind,
            many: true,
            link: is_link(property),
            filter: where_of(property),
            problem: where_problem(property),
        };
    }
    if type_name == Some("string")
        && let Some(kind) = ref_kind(property)
    {
        return FieldKind::Item {
            kind,
            many: false,
            link: is_link(property),
            filter: where_of(property),
            problem: where_problem(property),
        };
    }
    // Rows only at the top: a table needs a line of the form to itself,
    // which a nested object's column can't give it.
    if depth == 0
        && type_name == Some("array")
        && let Some(columns) = property.get("items").and_then(row_columns)
    {
        return FieldKind::Rows(columns);
    }
    match type_name {
        Some("string") => text_kind(property),
        Some("number") => FieldKind::Number,
        Some("integer") => FieldKind::Integer,
        Some("boolean") => FieldKind::Bool,
        Some("array") if property.pointer("/items/type") == Some(&Value::from("string")) => {
            FieldKind::Strings
        }
        Some("object") if depth == 0 => FieldKind::Object(object_fields(property, pointer, 1)),
        _ => FieldKind::Unsupported,
    }
}

/// What a string property edits: a date, a color or a web address when
/// its `format` says so ([`panel_spec::piece::FORMATS`]), else text.
fn text_kind(property: &Value) -> FieldKind {
    match panel_spec::piece::data_type(property) {
        DataType::Date { time } => FieldKind::Date { time },
        DataType::Color => FieldKind::Color,
        DataType::Url => FieldKind::Url,
        _ => FieldKind::Text,
    }
}

/// The columns of a list whose elements are the object `items`: its
/// properties, when there are some and each is edited in a cell
/// ([`FieldKind::is_cell`]); `None` for anything deeper.
fn row_columns(items: &Value) -> Option<Vec<Field>> {
    if items.get("type")? != "object" {
        return None;
    }
    let columns = object_fields(items, "", 1);
    let cells = !columns.is_empty() && columns.iter().all(|column| column.kind.is_cell());
    cells.then_some(columns)
}

/// A JSON value as the text a person reads: a string as itself, a list of
/// strings one per line, anything else as JSON.
pub fn json_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        Value::Array(items) if !items.is_empty() && items.iter().all(Value::is_string) => items
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", "),
        Value::Array(_) | Value::Object(_) => value.to_string(),
        other => other.to_string(),
    }
}

/// The value at the JSON Pointer `pointer` in an item's `fields`.
pub fn lookup<'a>(fields: &'a Map<String, Value>, pointer: &str) -> Option<&'a Value> {
    let path = pointer.strip_prefix('/')?;
    let (head, rest) = path
        .split_once('/')
        .map_or((path, None), |(head, rest)| (head, Some(rest)));
    let first = fields.get(head)?;
    match rest {
        None => Some(first),
        Some(rest) => rest
            .split('/')
            .try_fold(first, |here, token| here.get(token)),
    }
}

/// A number as JSON, whole numbers as integers.
pub fn number_json(number: f64) -> Value {
    if number.fract() == 0.0 && number.abs() < 9.0e15 {
        Value::from(number as i64)
    } else {
        serde_json::Number::from_f64(number).map_or(Value::Null, Value::Number)
    }
}

#[cfg(test)]
mod tests;
