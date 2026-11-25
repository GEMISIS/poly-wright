//! Presets: layout templates and component bundles, in layers.
//!
//! A **layout template** is a macro over the raw layout tree: a tree whose
//! leaves are template slots, each filled by a spec with one component
//! slot or several (stacked, side by side, tabbed or in a grid, as the
//! template slot says). Unfilled optional slots drop out of the tree.
//!
//! A **bundle** (the successor of a recipe) is a parameterized spec
//! fragment: layout, selections, bindings, header and components with
//! `${param}` placeholders. A string that is exactly `${name}` becomes the
//! param's value; elsewhere `${name}` is replaced by its text.
//!
//! Both come from YAML files with `templates:` and `bundles:` maps, layered
//! built-in < team < user < project: a later layer's entry replaces an
//! earlier layer's entry with the same id. This crate reads no files; the
//! host passes each layer's text to [`PresetLayers::add_layer`].

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::binding::{Binding, typed};
use crate::error::{ErrorCode, PanelError};
use crate::schema;
use crate::spec::{
    ComponentInstance, Direction, Grid, Layout, PanelSpec, SelectionDecl, SlotFill, Split, Tab,
};
use crate::suggest;

/// The built-in presets.
pub const BUILTIN_YAML: &str = include_str!("presets/builtin.yaml");

/// Where a preset came from, lowest precedence first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layer {
    /// Shipped with the crate.
    Builtin,
    /// Shared by a team.
    Team,
    /// The person's own.
    User,
    /// The project's (`.polywright/presets/`).
    Project,
}

/// How a template slot holds several component slots.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stack {
    /// One above another.
    #[default]
    Vertical,
    /// Side by side.
    Horizontal,
    /// Behind tabs titled by slot.
    Tabs,
    /// In a near-square grid.
    Grid,
}

/// One slot of a layout template.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateSlot {
    /// Whether a spec must fill it.
    #[serde(default)]
    pub required: bool,
    /// How several component slots share it.
    #[serde(default)]
    pub stack: Stack,
}

/// A layout template.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayoutTemplate {
    /// One line on when to use it.
    pub summary: String,
    /// Its slots by name.
    pub slots: BTreeMap<String, TemplateSlot>,
    /// The tree, whose leaves are slot names.
    pub tree: Layout,
}

/// A component bundle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bundle {
    /// One line on what panel it makes.
    pub summary: String,
    /// The JSON Schema its params follow (`properties.*.default` fills
    /// omitted ones).
    #[serde(default = "crate::catalog::empty_object_schema")]
    pub params: Value,
    /// The fragment, with `${param}` placeholders.
    pub spec: Value,
}

/// What a bundle expands into: everything a spec has but its id and
/// title.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundleExpansion {
    /// The layout.
    pub layout: Layout,
    /// Declared selections.
    #[serde(default)]
    pub selections: BTreeMap<String, SelectionDecl>,
    /// Named bindings.
    #[serde(default)]
    pub bindings: BTreeMap<String, Binding>,
    /// Header entries.
    #[serde(default)]
    pub header: Vec<ComponentInstance>,
    /// Components.
    #[serde(default)]
    pub components: Vec<ComponentInstance>,
}

impl BundleExpansion {
    /// A whole spec with this id and title.
    pub fn into_spec(self, panel_id: &str, title: &str) -> PanelSpec {
        PanelSpec {
            panel_id: panel_id.to_owned(),
            title: title.to_owned(),
            description: None,
            arranged: None,
            layout: self.layout,
            selections: self.selections,
            bindings: self.bindings,
            header: self.header,
            components: self.components,
        }
    }
}

/// One preset file: templates and bundles by id.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresetFile {
    /// Layout templates.
    #[serde(default)]
    pub templates: BTreeMap<String, LayoutTemplate>,
    /// Bundles.
    #[serde(default)]
    pub bundles: BTreeMap<String, Bundle>,
}

/// The presets of every layer, the highest layer winning per id.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PresetLayers {
    /// Templates by id, with the layer each came from.
    templates: BTreeMap<String, (Layer, LayoutTemplate)>,
    /// Bundles by id, with the layer each came from.
    bundles: BTreeMap<String, (Layer, Bundle)>,
}

impl PresetLayers {
    /// No presets at all.
    pub fn empty() -> Self {
        Self::default()
    }

    /// The built-in presets alone.
    pub fn builtin() -> Self {
        let mut layers = Self::empty();
        // The built-in file is tested to load; a broken one would show
        // as no presets.
        let _ = layers.add_layer(Layer::Builtin, BUILTIN_YAML);
        layers
    }

    /// The built-in presets, loaded once.
    pub fn builtin_ref() -> &'static PresetLayers {
        static BUILTIN: OnceLock<PresetLayers> = OnceLock::new();
        BUILTIN.get_or_init(PresetLayers::builtin)
    }

    /// Add the presets in `yaml` as `layer`. An entry replaces one with the
    /// same id from the same or a lower layer, never a higher one. A bad
    /// file adds nothing.
    pub fn add_layer(&mut self, layer: Layer, yaml: &str) -> Result<(), PanelError> {
        let file: PresetFile = crate::yaml::from_yaml(yaml)?;
        for (id, template) in &file.templates {
            check_template(id, template)?;
        }
        for (id, template) in file.templates {
            if self
                .templates
                .get(&id)
                .is_none_or(|(have, _)| *have <= layer)
            {
                self.templates.insert(id, (layer, template));
            }
        }
        for (id, bundle) in file.bundles {
            if self.bundles.get(&id).is_none_or(|(have, _)| *have <= layer) {
                self.bundles.insert(id, (layer, bundle));
            }
        }
        Ok(())
    }

    /// The template `id`.
    pub fn template(&self, id: &str) -> Option<&LayoutTemplate> {
        self.templates.get(id).map(|(_, template)| template)
    }

    /// The bundle `id`.
    pub fn bundle(&self, id: &str) -> Option<&Bundle> {
        self.bundles.get(id).map(|(_, bundle)| bundle)
    }

    /// The layer the template `id` came from.
    pub fn template_layer(&self, id: &str) -> Option<Layer> {
        self.templates.get(id).map(|(layer, _)| *layer)
    }

    /// The layer the bundle `id` came from.
    pub fn bundle_layer(&self, id: &str) -> Option<Layer> {
        self.bundles.get(id).map(|(layer, _)| *layer)
    }

    /// Every template and bundle, compactly, for agents.
    pub fn describe(&self) -> Value {
        let templates: Vec<Value> = self
            .templates
            .iter()
            .map(|(id, (_, t))| json!({"id": id, "summary": t.summary, "slots": t.slots}))
            .collect();
        let bundles: Vec<Value> = self
            .bundles
            .iter()
            .map(|(id, (_, b))| json!({"id": id, "summary": b.summary, "params": b.params}))
            .collect();
        json!({"templates": templates, "bundles": bundles})
    }

    /// `layout` as a raw tree: every template in it expanded, at the top
    /// or inside tabs, splits and grids; the rest as it is.
    pub fn expand_layout(&self, layout: &Layout) -> Result<Layout, PanelError> {
        Ok(match layout {
            Layout::Template { template, slots } => self.expand_template(template, slots)?,
            Layout::Single(_) => layout.clone(),
            Layout::Split(split) => Layout::Split(Split {
                direction: split.direction,
                ratio: split.ratio,
                a: Box::new(self.expand_layout(&split.a)?),
                b: Box::new(self.expand_layout(&split.b)?),
            }),
            Layout::Tabs(tabs) => Layout::Tabs(
                tabs.iter()
                    .map(|tab| {
                        Ok(Tab {
                            title: tab.title.clone(),
                            content: self.expand_layout(&tab.content)?,
                        })
                    })
                    .collect::<Result<_, PanelError>>()?,
            ),
            Layout::Grid(grid) => Layout::Grid(Grid {
                cells: grid
                    .cells
                    .iter()
                    .map(|cell| self.expand_layout(cell))
                    .collect::<Result<_, _>>()?,
                ..grid.clone()
            }),
        })
    }

    /// The template `template` with its `slots` filled, as a raw tree.
    fn expand_template(
        &self,
        template: &str,
        slots: &BTreeMap<String, SlotFill>,
    ) -> Result<Layout, PanelError> {
        let known: Vec<&str> = self.templates.keys().map(String::as_str).collect();
        let Some(found) = self.template(template) else {
            return Err(PanelError::new(
                ErrorCode::LayoutSlotMismatch,
                format!("there is no layout template {template:?}"),
            )
            .expected(format!("one of {}", known.join(", ")))
            .actual(template)
            .suggest(suggest::near(template, &known)));
        };
        let names: Vec<&str> = found.slots.keys().map(String::as_str).collect();
        if let Some(extra) = slots.keys().find(|name| !found.slots.contains_key(*name)) {
            return Err(PanelError::new(
                ErrorCode::LayoutSlotMismatch,
                format!("the {template} template has no slot {extra:?}"),
            )
            .expected(format!("its slots: {}", names.join(", ")))
            .actual(extra.clone())
            .suggest(suggest::near(extra, &names)));
        }
        if let Some((name, _)) = found
            .slots
            .iter()
            .find(|(name, slot)| slot.required && !slots.contains_key(*name))
        {
            return Err(PanelError::new(
                ErrorCode::LayoutSlotMismatch,
                format!("the {template} template needs its {name} slot filled"),
            )
            .expected(format!("{name}: <component slot>")));
        }
        fill(&found.tree, &found.slots, slots).ok_or_else(|| {
            PanelError::new(
                ErrorCode::LayoutSlotMismatch,
                format!("the {template} template is empty with these slots"),
            )
        })
    }

    /// The bundle `id` expanded with `params`.
    pub fn expand_bundle(
        &self,
        id: &str,
        params: &Map<String, Value>,
    ) -> Result<BundleExpansion, PanelError> {
        let known: Vec<&str> = self.bundles.keys().map(String::as_str).collect();
        let Some(bundle) = self.bundle(id) else {
            return Err(PanelError::new(
                ErrorCode::SchemaViolation,
                format!("there is no bundle {id:?}"),
            )
            .expected(format!("one of {}", known.join(", ")))
            .suggest(suggest::near(id, &known)));
        };
        let mut values = params.clone();
        for (name, property) in bundle
            .params
            .get("properties")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            if let Some(default) = property.get("default")
                && !values.contains_key(name)
            {
                values.insert(name.clone(), default.clone());
            }
        }
        let problems = schema::validate(&bundle.params, &Value::Object(values.clone()));
        if let Some(problem) = problems.first() {
            return Err(PanelError::new(
                ErrorCode::SchemaViolation,
                format!("bundle {id} params{}: {}", problem.pointer, problem.message),
            ));
        }
        let filled = substitute(&bundle.spec, &values).map_err(|name| {
            PanelError::new(
                ErrorCode::SchemaViolation,
                format!("bundle {id} uses ${{{name}}}, which is not one of its params"),
            )
        })?;
        typed(
            filled,
            &format!("bundle {id} does not expand to a spec fragment"),
        )
        .map_err(|why| PanelError::new(ErrorCode::SchemaViolation, why))
    }
}

/// Whether a template's tree names only its slots, and names each
/// required one.
fn check_template(id: &str, template: &LayoutTemplate) -> Result<(), PanelError> {
    let leaves = template.tree.slots();
    let bad = |message: String| Err(PanelError::new(ErrorCode::LayoutSlotMismatch, message));
    if let Some(leaf) = leaves
        .iter()
        .find(|leaf| !template.slots.contains_key(**leaf))
    {
        return bad(format!(
            "template {id}'s tree names {leaf:?}, which is not one of its slots"
        ));
    }
    if let Some(name) = template
        .slots
        .keys()
        .find(|name| !leaves.contains(&name.as_str()))
    {
        return bad(format!("template {id}'s slot {name:?} is not in its tree"));
    }
    Ok(())
}

/// `tree` with each template-slot leaf replaced by its fill; `None` when
/// nothing is left.
fn fill(
    tree: &Layout,
    slots: &BTreeMap<String, TemplateSlot>,
    fills: &BTreeMap<String, SlotFill>,
) -> Option<Layout> {
    match tree {
        Layout::Single(name) => {
            let stack = slots.get(name).copied().unwrap_or_default().stack;
            fills
                .get(name)
                .and_then(|fill| stacked(&fill.slots(), stack))
        }
        Layout::Split(split) => {
            match (fill(&split.a, slots, fills), fill(&split.b, slots, fills)) {
                (Some(a), Some(b)) => Some(Layout::Split(Split {
                    direction: split.direction,
                    ratio: split.ratio,
                    a: Box::new(a),
                    b: Box::new(b),
                })),
                (one, other) => one.or(other),
            }
        }
        Layout::Tabs(tabs) => {
            let kept: Vec<Tab> = tabs
                .iter()
                .filter_map(|tab| {
                    fill(&tab.content, slots, fills).map(|content| Tab {
                        title: tab.title.clone(),
                        content,
                    })
                })
                .collect();
            (!kept.is_empty()).then_some(Layout::Tabs(kept))
        }
        Layout::Grid(grid) => {
            let cells: Vec<Layout> = grid
                .cells
                .iter()
                .filter_map(|cell| fill(cell, slots, fills))
                .collect();
            (!cells.is_empty()).then(|| {
                Layout::Grid(Grid {
                    cells,
                    ..grid.clone()
                })
            })
        }
        Layout::Template { .. } => None,
    }
}

/// Several component slots arranged by `stack`; one slot alone; `None`
/// for none.
fn stacked(names: &[&str], stack: Stack) -> Option<Layout> {
    let leaves: Vec<Layout> = names
        .iter()
        .map(|name| Layout::Single((*name).to_owned()))
        .collect();
    match (leaves.len(), stack) {
        (0, _) => None,
        (1, _) => leaves.into_iter().next(),
        (_, Stack::Vertical) => chain(leaves, Direction::Vertical),
        (_, Stack::Horizontal) => chain(leaves, Direction::Horizontal),
        (_, Stack::Tabs) => Some(Layout::Tabs(
            names
                .iter()
                .zip(leaves)
                .map(|(name, content)| Tab {
                    title: (*name).to_owned(),
                    content,
                })
                .collect(),
        )),
        (n, Stack::Grid) => {
            let cols = (1..=n).find(|c| c * c >= n).unwrap_or(n);
            let rows = n.div_ceil(cols);
            Some(Layout::Grid(Grid {
                rows: u32::try_from(rows).unwrap_or(u32::MAX),
                cols: u32::try_from(cols).unwrap_or(u32::MAX),
                cells: leaves,
            }))
        }
    }
}

/// Layouts as nested splits sharing space equally; `None` for none.
fn chain(leaves: Vec<Layout>, direction: Direction) -> Option<Layout> {
    leaves
        .into_iter()
        .rev()
        .zip(1u32..)
        .reduce(|(tail, _), (head, count)| {
            let split = Layout::Split(Split {
                direction,
                ratio: 1.0 / f64::from(count),
                a: Box::new(head),
                b: Box::new(tail),
            });
            (split, count)
        })
        .map(|(layout, _)| layout)
}

/// `value` with every `${name}` replaced from `params`; the first unknown
/// name otherwise.
fn substitute(value: &Value, params: &Map<String, Value>) -> Result<Value, String> {
    match value {
        Value::String(text) => {
            if let Some(name) = text
                .strip_prefix("${")
                .and_then(|rest| rest.strip_suffix('}'))
                && !name.contains("${")
            {
                return params.get(name).cloned().ok_or_else(|| name.to_owned());
            }
            interpolate(text, params).map(Value::String)
        }
        Value::Array(items) => items
            .iter()
            .map(|item| substitute(item, params))
            .collect::<Result<_, _>>()
            .map(Value::Array),
        Value::Object(map) => map
            .iter()
            .map(|(key, item)| substitute(item, params).map(|item| (key.clone(), item)))
            .collect::<Result<_, _>>()
            .map(Value::Object),
        other => Ok(other.clone()),
    }
}

/// `text` with each `${name}` replaced by the param's text.
fn interpolate(text: &str, params: &Map<String, Value>) -> Result<String, String> {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("${") {
        out.push_str(before);
        let Some((name, tail)) = after.split_once('}') else {
            out.push_str("${");
            rest = after;
            continue;
        };
        let value = params.get(name).ok_or_else(|| name.to_owned())?;
        match value {
            Value::String(s) => out.push_str(s),
            other => out.push_str(&other.to_string()),
        }
        rest = tail;
    }
    out.push_str(rest);
    Ok(out)
}

#[cfg(test)]
mod tests;
