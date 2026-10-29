//! The catalog: every view component, controller pack and transform a spec
//! may name. Anything it does not list does not exist.
//!
//! [`Catalog::builtin`] lists the native set; a host adds its own with
//! [`Catalog::extend`]. [`Catalog::describe`] (and [`describe_catalog`]
//! for the built-in set) is the compact JSON agents read, in the same
//! shapes validation checks against.

mod builtin;
mod packs;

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
    /// props and selectors, every pack's applies_to, emits, requires and
    /// params, and every transform's input and output shapes.
    pub fn describe(&self) -> Value {
        let list = |values: Vec<Value>| Value::Array(values);
        json!({
            "components": list(self.components.values().map(to_json).collect()),
            "packs": list(self.packs.values().map(to_json).collect()),
            "transforms": list(self.transforms.values().map(to_json).collect()),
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
