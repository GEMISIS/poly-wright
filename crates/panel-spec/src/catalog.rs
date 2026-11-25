//! The catalog: every view component, controller pack and transform a spec
//! may name. Anything it does not list does not exist.
//!
//! [`Catalog::builtin`] lists the native set; a host adds its own with
//! [`Catalog::extend`]. [`Catalog::describe`] (and [`describe_catalog`]
//! for the built-in set) is the compact JSON agents read, in the same
//! shapes validation checks against.

mod builtin;
mod packs;

pub use builtin::{CODE_LANGUAGES, FIELDS_SHOWN, TEXT_FORMATS};

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::shape::Shape;
use crate::slice::MutationKind;
use crate::spec::{PackRef, RegionShape};
use crate::suggest;

/// How a component likes to be laid out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct LayoutHints {
    /// The narrowest it is usable at, in points (0 for no minimum).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub min_width: u32,
    /// The shortest it is usable at, in points (0 for no minimum).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub min_height: u32,
    /// Whether it wants the biggest slot (a canvas, a timeline).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub prefers_main: bool,
}

/// Whether `n` is zero, for serde.
fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// A view component.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComponentSpec {
    /// Its id (`view.table`).
    pub id: String,
    /// One line on what it shows.
    pub summary: String,
    /// The shape its binding must fit. `any` makes the binding optional.
    pub accepts: Shape,
    /// The JSON Schema its props follow.
    #[serde(default = "empty_object_schema")]
    pub props: Value,
    /// The region shapes a selection `of:` it may take, first is default.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub selectors: Vec<RegionShape>,
    /// Layout preferences.
    #[serde(default, skip_serializing_if = "is_default_hints")]
    pub hints: LayoutHints,
}

/// The keyword of a prop's schema that marks it as the path of a file of the
/// project that must exist, such as the page `view.web` shows. It is read on
/// a component's own (top-level) props only.
pub const PROJECT_FILE_KEY: &str = "x-project-file";

impl ComponentSpec {
    /// The props that name a file of the project the component needs (marked
    /// with [`PROJECT_FILE_KEY`] in its props schema), by name.
    pub fn project_files(&self) -> Vec<&str> {
        let props = self.props.get("properties").and_then(Value::as_object);
        props
            .into_iter()
            .flatten()
            .filter(|(_, schema)| schema.get(PROJECT_FILE_KEY) == Some(&Value::Bool(true)))
            .map(|(name, _)| name.as_str())
            .collect()
    }
}

/// Whether `hints` are the defaults, for serde.
fn is_default_hints(hints: &LayoutHints) -> bool {
    *hints == LayoutHints::default()
}

/// The schema of a component or pack that takes nothing.
pub fn empty_object_schema() -> Value {
    json!({"type": "object", "additionalProperties": false})
}

/// Which components a pack applies to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppliesTo {
    /// Every component.
    Any,
    /// Only these component ids.
    Only(Vec<String>),
}

impl AppliesTo {
    /// Whether it applies to component `id`.
    pub fn includes(&self, id: &str) -> bool {
        match self {
            AppliesTo::Any => true,
            AppliesTo::Only(ids) => ids.iter().any(|known| known == id),
        }
    }
}

/// A controller pack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PackSpec {
    /// Its id (`ctl.field_edit`).
    pub id: String,
    /// One line on what it lets a person do.
    pub summary: String,
    /// The components it attaches to.
    pub applies_to: AppliesTo,
    /// Whether it may stand alone in a controller-only entry (a header
    /// button).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub standalone: bool,
    /// The mutations it may emit; the host drops any other.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub emits: Vec<MutationKind>,
    /// Whether the spec declares the whitelist instead, as the `emits`
    /// param (`ctl.web_bridge`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub emits_from_params: bool,
    /// The shape its component's binding must fit, beyond what the
    /// component accepts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires: Option<Shape>,
    /// The JSON Schema its params follow.
    #[serde(default = "empty_object_schema")]
    pub params: Value,
    /// Whether it writes a selection (named by its `into` or `select`
    /// param).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub writes_selection: bool,
    /// Whether the selection it writes is a region (`of:` its component)
    /// rather than items.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub selects_region: bool,
    /// Whether its controls act on what its component shows (zoom, the
    /// drawing tools, play and scrub): withheld when the component has
    /// nothing to show.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub acts_on_view: bool,
    /// Whether it may ask an agent to work (an agent button); the host
    /// drops an agent request from any other.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub may_invoke: bool,
    /// Whether it may ask to run a command (a run button); the host drops
    /// a run request from any other.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub may_run: bool,
}

/// The `format` a pack's params schema gives a param that names a
/// selection as `$name` (`ctl.invoke`'s `slice`): only such params, and a
/// selecting pack's `into` and `select`, are read as selections, so a
/// `$5` or `$HOME` in a prompt is just text.
pub const SELECTION_FORMAT: &str = "selection";

/// What a prop or param that names something of the bound kind names, as
/// its schema's `format` marks it (on the string, or on an array's
/// `items`): validation resolves every such name against the kind, so a
/// guessed `titel` column or a `position` field the kind lacks is refused
/// with the names there are, never left to show an empty column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Names {
    /// One of the kind's fields (`format: field`), of this sort when
    /// `field:<sort>` says one.
    Field(Option<FieldSort>),
    /// A table column (`format: column`): a field, one of
    /// [`BUILT_IN_COLUMNS`], `part_status:<slot>` or `part_length:<slot>`.
    Column,
    /// One of the kind's part slots (`format: part`).
    Part,
    /// One of the kind's links (`format: link`).
    Link,
}

/// What sort of value a named field must hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldSort {
    /// A number (`field:number`): an axis, an order, a duration.
    Number,
    /// Text or prose (`field:text`).
    Text,
    /// Rows of cells (`field:rows`): a grid held in a field.
    Rows,
}

impl FieldSort {
    /// Its name, as a format writes it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Number => "number",
            Self::Text => "text",
            Self::Rows => "rows",
        }
    }

    /// The shape a field of this sort fits.
    pub fn shape(self) -> Shape {
        match self {
            Self::Number => Shape::Number,
            Self::Text => Shape::Document,
            Self::Rows => Shape::OneOf(vec![Shape::collection(Shape::Any), Shape::Grid]),
        }
    }

    /// The sort `name` names.
    fn from_name(name: &str) -> Option<Self> {
        [Self::Number, Self::Text, Self::Rows]
            .into_iter()
            .find(|sort| sort.name() == name)
    }
}

/// The prop that makes a component a part of an item's area, one of
/// [`SECTIONS`]: an arrangement's `item` area compiles to several
/// components (a form, a picture, a document), and a panel draws the ones
/// so marked as one column that scrolls together, the item named once.
pub const SECTION: &str = "section";

/// What [`SECTION`] may say: the part that starts an item's area under the
/// item's name, the one that starts it with no name over it (its own
/// fields say it), and each part that carries it on.
pub const SECTIONS: [&str; 3] = [SECTION_HEADED, SECTION_FIRST, SECTION_NEXT];

/// The [`SECTION`] of the part that starts an item's area under its name.
pub const SECTION_HEADED: &str = "headed";

/// The [`SECTION`] of the part that starts an item's area unnamed.
pub const SECTION_FIRST: &str = "first";

/// The [`SECTION`] of a part that carries an item's area on.
pub const SECTION_NEXT: &str = "next";

/// The prop naming the field a headed item's area is named by.
pub const SECTION_TITLE: &str = "section_title";

/// The prop saying what a part of an item's area is called.
pub const SECTION_LABEL: &str = "section_label";

/// The components that may be a part of an item's area: the ones whose
/// props take [`SECTION`].
pub const SECTIONED: [&str; 15] = [
    "view.field_grid",
    "view.item_card",
    "view.text_doc",
    "view.diagram",
    "view.image_canvas",
    "view.animation",
    "view.tile_set",
    "view.gallery",
    "view.tile_grid",
    "view.audio",
    "view.video",
    "view.model3d",
    "view.file",
    "view.table_file",
    "view.document",
];

/// The animation prop saying what of a picture cut into frames is shown,
/// one of [`FRAMES_SHOWN`].
pub const FRAMES_SHOW: &str = "show";

/// What [`FRAMES_SHOW`] may say: the frames played (what an animation told
/// nothing shows), the sheet as it is, or the sheet over the frames played.
pub const FRAMES_SHOWN: [&str; 3] = [FRAMES_PLAY, FRAMES_SHEET, FRAMES_BOTH];

/// The [`FRAMES_SHOW`] of the frames played alone.
pub const FRAMES_PLAY: &str = "play";

/// The [`FRAMES_SHOW`] of the sheet alone.
pub const FRAMES_SHEET: &str = "sheet";

/// The [`FRAMES_SHOW`] of the sheet over the frames played.
pub const FRAMES_BOTH: &str = "both";

/// The copy pack's param that puts Duplicate on each row of the list it
/// is attached to, in the row's own menu, in place of a button.
pub const COPY_ROWS: &str = "rows";

/// The gallery prop saying what a card of a gallery bound to items is.
pub const GALLERY_CARDS: &str = "cards";

/// What [`GALLERY_CARDS`] may say: one card for each item (a list of
/// items), or one for each picture or tile of each item's slot (a
/// palette), which is what a gallery told neither shows.
pub const GALLERY_CARD_WAYS: [&str; 2] = [CARDS_ITEMS, "pictures"];

/// The [`GALLERY_CARDS`] of a list of items: one card each.
pub const CARDS_ITEMS: &str = "items";

/// The table prop naming the column that says which item a row is, when
/// it is none of the built-in ones.
pub const LEAD_COLUMN: &str = "lead";

/// The columns a table shows of every item, whatever its kind's fields.
pub const BUILT_IN_COLUMNS: [&str; 3] = ["key", "kind", "title"];

/// The prefix of a column showing whether a part's file is made.
pub const PART_STATUS_COLUMN: &str = "part_status:";

/// The prefix of a column showing how long a part's sound or clip runs,
/// once its file is measured.
pub const PART_LENGTH_COLUMN: &str = "part_length:";

impl Names {
    /// What the property schema `property` names, when its `format` (or
    /// its items') marks it.
    pub fn of(property: &Value) -> Option<Self> {
        let format = property["format"]
            .as_str()
            .or_else(|| property["items"]["format"].as_str())?;
        match format.split_once(':') {
            Some(("field", sort)) => FieldSort::from_name(sort).map(|sort| Self::Field(Some(sort))),
            Some(_) => None,
            None => match format {
                "field" => Some(Self::Field(None)),
                "column" => Some(Self::Column),
                "part" => Some(Self::Part),
                "link" => Some(Self::Link),
                _ => None,
            },
        }
    }
}

impl PackSpec {
    /// Whether the param `key` names a selection: one the pack writes
    /// (`into`, `select`), or one its params schema marks with
    /// [`SELECTION_FORMAT`].
    pub fn names_selection(&self, key: &str) -> bool {
        let writes = self.writes_selection && (key == "into" || key == "select");
        writes || self.params["properties"][key]["format"].as_str() == Some(SELECTION_FORMAT)
    }

    /// What this attachment may emit: the catalog's list, or the `emits`
    /// param for a pack that takes its whitelist from the spec (unknown
    /// names are left out; params validation reports them).
    pub fn effective_emits(&self, attached: &PackRef) -> Vec<MutationKind> {
        if !self.emits_from_params {
            return self.emits.clone();
        }
        attached
            .params
            .get("emits")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|name| serde_json::from_value(name.clone()).ok())
            .collect()
    }
}

/// A transform: a typed step a binding may pipe through.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransformSpec {
    /// Its id (`tf.ocr`).
    pub id: String,
    /// One line on what it computes.
    pub summary: String,
    /// The shape it takes.
    pub input: Shape,
    /// The shape it produces (a derived item).
    pub output: Shape,
    /// Whether it runs as a background task (with a pending state).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub heavy: bool,
    /// The JSON Schema its params follow.
    #[serde(default = "empty_object_schema")]
    pub params: Value,
}

/// Every component, pack and transform, by id.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Catalog {
    /// Components by id.
    #[serde(default)]
    pub components: BTreeMap<String, ComponentSpec>,
    /// Packs by id.
    #[serde(default)]
    pub packs: BTreeMap<String, PackSpec>,
    /// Transforms by id.
    #[serde(default)]
    pub transforms: BTreeMap<String, TransformSpec>,
}

impl Catalog {
    /// The native catalog.
    pub fn builtin() -> Self {
        let mut catalog = Catalog::default();
        catalog.add_components(builtin::components());
        catalog.add_packs(packs::packs());
        catalog.add_transforms(builtin::transforms());
        catalog
    }

    /// Add `components`, replacing any with the same id.
    pub fn add_components(&mut self, components: Vec<ComponentSpec>) {
        for c in components {
            self.components.insert(c.id.clone(), c);
        }
    }

    /// Add `packs`, replacing any with the same id.
    pub fn add_packs(&mut self, packs: Vec<PackSpec>) {
        for p in packs {
            self.packs.insert(p.id.clone(), p);
        }
    }

    /// Add `transforms`, replacing any with the same id.
    pub fn add_transforms(&mut self, transforms: Vec<TransformSpec>) {
        for t in transforms {
            self.transforms.insert(t.id.clone(), t);
        }
    }

    /// Add everything in `other` (a host's additions), replacing entries
    /// with the same id.
    pub fn extend(&mut self, other: Catalog) {
        self.components.extend(other.components);
        self.packs.extend(other.packs);
        self.transforms.extend(other.transforms);
    }

    /// The component `id`.
    pub fn component(&self, id: &str) -> Option<&ComponentSpec> {
        self.components.get(id)
    }

    /// The pack `id`.
    pub fn pack(&self, id: &str) -> Option<&PackSpec> {
        self.packs.get(id)
    }

    /// The transform `id`.
    pub fn transform(&self, id: &str) -> Option<&TransformSpec> {
        self.transforms.get(id)
    }

    /// Component ids near `id`.
    pub fn near_components(&self, id: &str) -> Vec<String> {
        near_keys(id, &self.components)
    }

    /// Pack ids near `id`.
    pub fn near_packs(&self, id: &str) -> Vec<String> {
        near_keys(id, &self.packs)
    }

    /// Transform ids near `id`.
    pub fn near_transforms(&self, id: &str) -> Vec<String> {
        near_keys(id, &self.transforms)
    }

    /// The packs that apply to component `id`.
    pub fn packs_for(&self, id: &str) -> Vec<&PackSpec> {
        self.packs
            .values()
            .filter(|pack| pack.applies_to.includes(id))
            .collect()
    }

    /// The compact description agents read: every component's accepts,
    /// props and selectors, and every pack's applies_to, emits, requires
    /// and params. Transforms are left out: nothing an agent or a person
    /// writes uses one now, though a saved panel's still validates and
    /// renders.
    pub fn describe(&self) -> Value {
        let list = |values: Vec<Value>| Value::Array(values);
        json!({
            "components": list(self.components.values().map(to_json).collect()),
            "packs": list(self.packs.values().map(to_json).collect()),
        })
    }
}

/// `value` as JSON (the catalog types always serialize).
fn to_json<T: Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Object(Map::new()))
}

/// The keys of `map` near `id`.
fn near_keys<V>(id: &str, map: &BTreeMap<String, V>) -> Vec<String> {
    let keys: Vec<&str> = map.keys().map(String::as_str).collect();
    suggest::near(id, &keys)
        .into_iter()
        .map(str::to_owned)
        .collect()
}

/// Why a component takes no such prop, when a panel might well set it
/// (a tile map's `legend` or `tile_size`, say).
pub fn prop_note(component: &str, prop: &str) -> Option<&'static str> {
    builtin::prop_note(component, prop)
}

/// The shape of one mutation log entry, as a log binding resolves it.
pub fn log_entry_shape() -> Shape {
    builtin::log_entry()
}

/// [`Catalog::describe`] for the built-in catalog.
pub fn describe_catalog() -> Value {
    Catalog::builtin().describe()
}

#[cfg(test)]
mod tests;
