//! The panel spec: components bound to the model, laid out in slots, with
//! controller packs attached and named selections between them.
//!
//! ```yaml
//! panel_id: brand-assets
//! title: "Brand Assets"
//! layout: { template: browser, list: assets, detail: [preview, details] }
//! selections:
//!   asset:  { kind: brand_asset, cardinality: one, default: first }
//!   region: { of: preview, shape: rect }
//! components:
//!   - slot: assets
//!     component: view.table
//!     bind: { items: [brand_asset] }
//!     controllers: [{ pack: ctl.select, into: asset }]
//!   - slot: preview
//!     component: view.image_canvas
//!     bind: { item: $asset, asset: content }
//!     controllers: [ctl.navigate, { pack: ctl.select_region, into: region }]
//! ```

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::binding::{Binding, ItemRef, Source, id_with_params, split_id, typed, via_value};

/// A panel spec, as stored in `panels/<id>.yaml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PanelSpec {
    /// The panel's stable id: 1-64 lowercase letters, digits and dashes.
    pub panel_id: String,
    /// The title shown in the panel's tab.
    pub title: String,
    /// A sentence on what the panel is for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// For a panel compiled from an arrangement, the revision of the
    /// compiler that made it ([`crate::arrange::REVISION`] then): a panel
    /// an older one made can be compiled again when a person asks. None
    /// for a panel written by hand, and for one compiled before revisions
    /// were kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arranged: Option<u32>,
    /// How the components' slots are arranged.
    pub layout: Layout,
    /// Named, panel-scoped selections that packs write and bindings read
    /// as `$name`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub selections: BTreeMap<String, SelectionDecl>,
    /// Named, reusable bindings; a component's `bind: name` uses one.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bindings: BTreeMap<String, Binding>,
    /// Components and controller-only entries above the layout (status,
    /// "New" buttons). They need no slot.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub header: Vec<ComponentInstance>,
    /// The components the layout arranges, each in its slot.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<ComponentInstance>,
}

/// One component on a panel, or a controller-only entry (no component).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComponentInstance {
    /// The layout slot it fills (required in `components`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<String>,
    /// The catalog component id (`view.table`); none for a
    /// controller-only entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component: Option<String>,
    /// What it shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bind: Option<Binding>,
    /// Props, checked against the component's props schema.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub props: Map<String, Value>,
    /// Attached controller packs. None means view-only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub controllers: Vec<PackRef>,
}

impl ComponentInstance {
    /// Whether it shows the selection `name` (its binding reads it) or
    /// picks into it (a pack's `into`, or `item: $name`).
    pub fn shows_selection(&self, name: &str) -> bool {
        let selected = |item: &ItemRef| item.selection() == Some(name);
        let bound = self
            .bind
            .as_ref()
            .is_some_and(|binding| match &binding.source {
                Source::Item(item) | Source::Field { item, .. } => selected(item),
                Source::Linked { from, .. } => selected(from),
                Source::Selection(own) => own == name,
                Source::Items { .. } => binding.selections().contains(&name),
                _ => false,
            });
        let picks = self.controllers.iter().any(|pack| {
            pack.param_str("into") == Some(name) || pack.selection_item() == Some(name)
        });
        bound || picks
    }

    /// The selections its buttons work on: an agent's or a command's
    /// `item: $name`, and the selection a new item goes into (`select`).
    pub fn button_targets(&self) -> Vec<&str> {
        self.controllers
            .iter()
            .flat_map(|pack| [pack.selection_item(), pack.param_str("select")])
            .flatten()
            .collect()
    }
}

/// An attached pack: a bare id (`ctl.navigate`) or `{pack: id, ..params}`
/// (`{pack: ctl.select, into: asset}`).
#[derive(Debug, Clone, PartialEq)]
pub struct PackRef {
    /// The pack id.
    pub id: String,
    /// Its params, checked against the pack's params schema.
    pub params: Map<String, Value>,
}

impl PackRef {
    /// The pack `id` with no params.
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            params: Map::new(),
        }
    }

    /// The string param `name`, when present.
    pub fn param_str(&self, name: &str) -> Option<&str> {
        self.params.get(name).and_then(Value::as_str)
    }

    /// The entries of the map param `name` that are text, each with its
    /// name: a New button's `links` (`{beat: $beat}`).
    pub fn param_map(&self, name: &str) -> Vec<(&str, &str)> {
        let map = self.params.get(name).and_then(Value::as_object);
        map.into_iter()
            .flatten()
            .filter_map(|(name, value)| Some((name.as_str(), value.as_str()?)))
            .collect()
    }

    /// Every text its params hold: each param that is text, and each text
    /// of a param that is a map (`links`), so whatever names a selection
    /// (`$name`) is among them.
    pub fn param_texts(&self) -> Vec<&str> {
        let mut texts = Vec::new();
        for value in self.params.values() {
            let inner = value.as_object().into_iter().flat_map(Map::values);
            texts.extend(inner.chain([value]).filter_map(Value::as_str));
        }
        texts
    }

    /// The agent it starts, when it is an agent button (`ctl.invoke`)
    /// naming one.
    pub fn started_agent(&self) -> Option<&str> {
        match self.id == "ctl.invoke" {
            true => self.param_str("agent"),
            false => None,
        }
    }

    /// The selection its `item` names (`item: $name`), if it names one.
    pub fn selection_item(&self) -> Option<&str> {
        self.param_str("item")?.strip_prefix('$')
    }

    /// The pack as YAML writes it.
    pub fn to_value(&self) -> Value {
        id_with_params("pack", &self.id, &self.params)
    }

    /// Read a pack reference from its YAML form.
    pub fn from_value(value: Value) -> Result<Self, String> {
        let (id, params) = split_id("pack", "a controller", value)?;
        Ok(Self { id, params })
    }
}

via_value!(PackRef, &["pack"]);

/// How many items a selection holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cardinality {
    /// At most one.
    #[default]
    One,
    /// Any number.
    Many,
}

/// What a selection holds before anyone picks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectionDefault {
    /// Nothing: views show their empty state.
    #[default]
    None,
    /// The first item of the selecting component's binding.
    First,
    /// Whatever was selected last session, else nothing.
    LastUsed,
}

/// The shape of a region (sub-item) selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegionShape {
    /// A rectangle on an image.
    Rect,
    /// A painted mask on an image.
    Mask,
    /// A block of grid cells.
    CellRange,
    /// A span of a document.
    TextRange,
    /// A span of a timeline.
    TimeRange,
    /// Some items of a collection.
    Subset,
    /// Some nodes of a graph.
    NodeSet,
}

impl RegionShape {
    /// The shape's name, as written.
    pub fn name(self) -> &'static str {
        match self {
            RegionShape::Rect => "rect",
            RegionShape::Mask => "mask",
            RegionShape::CellRange => "cell_range",
            RegionShape::TextRange => "text_range",
            RegionShape::TimeRange => "time_range",
            RegionShape::Subset => "subset",
            RegionShape::NodeSet => "node_set",
        }
    }
}

/// A declared selection: of items (`kind`) or of a region of another
/// component (`of`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelectionDecl {
    /// The kind of item it holds; none for any kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// For a region selection: the slot of the component it selects in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<String>,
    /// One item or many.
    #[serde(default, skip_serializing_if = "is_default")]
    pub cardinality: Cardinality,
    /// What it holds before anyone picks.
    #[serde(default, skip_serializing_if = "is_default")]
    pub default: SelectionDefault,
    /// For a region selection: its shape; defaults to the component's
    /// first selector.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<RegionShape>,
}

impl SelectionDecl {
    /// Whether it selects a region of a component rather than items.
    pub fn is_region(&self) -> bool {
        self.of.is_some()
    }
}

/// Whether `value` is its type's default, to keep defaults out of output.
fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

/// The direction a split divides in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// Side by side: `a` left, `b` right.
    Horizontal,
    /// Stacked: `a` above, `b` below.
    Vertical,
}

/// Two layouts sharing space.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Split {
    /// Which way it divides.
    pub direction: Direction,
    /// The share `a` gets, strictly between 0 and 1.
    #[serde(default = "half")]
    pub ratio: f64,
    /// The first side.
    pub a: Box<Layout>,
    /// The second side.
    pub b: Box<Layout>,
}

/// The default split ratio.
fn half() -> f64 {
    0.5
}

/// One tab of a tab set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tab {
    /// The tab's label.
    pub title: String,
    /// What the tab shows.
    pub content: Layout,
}

/// Layouts in a grid, filled row by row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grid {
    /// Rows.
    pub rows: u32,
    /// Columns.
    pub cols: u32,
    /// At most `rows * cols` cells.
    pub cells: Vec<Layout>,
}

/// What a template slot is filled with: one component slot or several.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SlotFill {
    /// One component slot.
    One(String),
    /// Several, arranged as the template slot says (stacked by default).
    Many(Vec<String>),
}

impl SlotFill {
    /// The component slots it names.
    pub fn slots(&self) -> Vec<&str> {
        match self {
            SlotFill::One(slot) => vec![slot.as_str()],
            SlotFill::Many(slots) => slots.iter().map(String::as_str).collect(),
        }
    }
}

/// How a panel's slots are arranged: a named template, or a raw tree.
///
/// Written `{template: editor, main: canvas, side: frames}`, or as a tree:
/// a bare slot name, `{split: {direction, ratio, a, b}}`,
/// `{tabs: [{title, content}]}` or `{grid: {rows, cols, cells}}`.
#[derive(Debug, Clone, PartialEq)]
pub enum Layout {
    /// A template from the presets, its slots filled with component slots.
    Template {
        /// The template name (`editor`, `browser`, `dashboard`).
        template: String,
        /// Template slot → the component slots that fill it.
        slots: BTreeMap<String, SlotFill>,
    },
    /// One component slot.
    Single(String),
    /// Two layouts sharing space.
    Split(Split),
    /// Layouts behind tabs.
    Tabs(Vec<Tab>),
    /// Layouts in a grid.
    Grid(Grid),
}

impl Layout {
    /// Every component slot the layout names, in order (template fills in
    /// template-slot order).
    pub fn slots(&self) -> Vec<&str> {
        let mut out = Vec::new();
        self.collect(&mut out);
        out
    }

    /// Push the slots this layout names onto `out`.
    fn collect<'a>(&'a self, out: &mut Vec<&'a str>) {
        match self {
            Layout::Template { slots, .. } => {
                out.extend(slots.values().flat_map(SlotFill::slots));
            }
            Layout::Single(slot) => out.push(slot),
            Layout::Split(split) => {
                split.a.collect(out);
                split.b.collect(out);
            }
            Layout::Tabs(tabs) => tabs.iter().for_each(|tab| tab.content.collect(out)),
            Layout::Grid(grid) => grid.cells.iter().for_each(|cell| cell.collect(out)),
        }
    }

    /// The layout as YAML writes it.
    pub fn to_value(&self) -> Value {
        let tagged = |key: &str, value: Value| {
            let mut map = Map::new();
            map.insert(key.to_owned(), value);
            Value::Object(map)
        };
        match self {
            Layout::Template { template, slots } => {
                let mut map = Map::new();
                map.insert("template".to_owned(), Value::String(template.clone()));
                for (name, fill) in slots {
                    map.insert(name.clone(), serde_json::to_value(fill).unwrap_or_default());
                }
                Value::Object(map)
            }
            Layout::Single(slot) => Value::String(slot.clone()),
            Layout::Split(split) => {
                tagged("split", serde_json::to_value(split).unwrap_or_default())
            }
            Layout::Tabs(tabs) => tagged("tabs", serde_json::to_value(tabs).unwrap_or_default()),
            Layout::Grid(grid) => tagged("grid", serde_json::to_value(grid).unwrap_or_default()),
        }
    }

    /// Read a layout from its YAML form.
    pub fn from_value(value: Value) -> Result<Self, String> {
        let mut map = match value {
            Value::String(slot) => return Ok(Layout::Single(slot)),
            Value::Object(map) => map,
            other => {
                return Err(format!(
                    "a layout is a slot name or a map, not {}",
                    crate::pointer::describe(&other)
                ));
            }
        };
        if let Some(template) = map.remove("template") {
            let template: String = typed(template, "template is a template name")?;
            let slots = map
                .into_iter()
                .map(|(name, fill)| {
                    typed::<SlotFill>(
                        fill,
                        &format!("template slot {name} is a slot or a list of slots"),
                    )
                    .map(|fill| (name, fill))
                })
                .collect::<Result<_, _>>()?;
            return Ok(Layout::Template { template, slots });
        }
        let only = "a layout map has one key: template, single, split, tabs or grid";
        if map.len() != 1 {
            return Err(only.to_owned());
        }
        let (key, inner) = map.into_iter().next().unwrap_or_default();
        match key.as_str() {
            "single" => typed(inner, "single is a slot name").map(Layout::Single),
            "split" => typed(inner, "split is {direction, ratio, a, b}").map(Layout::Split),
            "tabs" => typed(inner, "tabs is a list of {title, content}").map(Layout::Tabs),
            "grid" => typed(inner, "grid is {rows, cols, cells}").map(Layout::Grid),
            _ => Err(only.to_owned()),
        }
    }
}

via_value!(Layout, &["template"]);

impl PanelSpec {
    /// Every component instance with its location label: `header[i]` /
    /// its slot (or `components[i]` when it has none).
    pub fn instances(&self) -> Vec<(String, &ComponentInstance)> {
        let header = self
            .header
            .iter()
            .enumerate()
            .map(|(i, c)| (c.slot.clone().unwrap_or_else(|| format!("header[{i}]")), c));
        let body = self.components.iter().enumerate().map(|(i, c)| {
            (
                c.slot.clone().unwrap_or_else(|| format!("components[{i}]")),
                c,
            )
        });
        header.chain(body).collect()
    }

    /// The component instance in `slot`, among `components`.
    pub fn component_in(&self, slot: &str) -> Option<&ComponentInstance> {
        self.components
            .iter()
            .find(|c| c.slot.as_deref() == Some(slot))
    }
}

#[cfg(test)]
mod tests;
