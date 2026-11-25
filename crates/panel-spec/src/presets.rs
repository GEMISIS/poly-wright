//! Presets: layout templates.
//!
//! A **layout template** is a macro over the raw layout tree: a tree whose
//! leaves are template slots, each filled by a spec with one component
//! slot or several (stacked, side by side, tabbed or in a grid, as the
//! template slot says). Unfilled optional slots drop out of the tree.
//!
//! The templates are built in ([`BUILTIN_YAML`]): panels saved with
//! `template: editor` and the like, and the compiler, name them. The
//! component bundles and the team, user and project layers that once sat
//! beside them had no caller and are gone.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::error::{ErrorCode, PanelError};
use crate::spec::{Direction, Grid, Layout, SlotFill, Split, Tab};
use crate::suggest;

/// The built-in layout templates.
pub const BUILTIN_YAML: &str = include_str!("presets/builtin.yaml");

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

/// One preset file: templates by id.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresetFile {
    /// Layout templates.
    #[serde(default)]
    pub templates: BTreeMap<String, LayoutTemplate>,
}

/// The layout templates a panel may name.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PresetLayers {
    /// Templates by id.
    templates: BTreeMap<String, LayoutTemplate>,
}

impl PresetLayers {
    /// No presets at all.
    pub fn empty() -> Self {
        Self::default()
    }

    /// The built-in templates.
    pub fn builtin() -> Self {
        let mut layers = Self::empty();
        // The built-in file is tested to load; a broken one would show
        // as no presets.
        let _ = layers.load(BUILTIN_YAML);
        layers
    }

    /// The built-in presets, loaded once.
    pub fn builtin_ref() -> &'static PresetLayers {
        static BUILTIN: OnceLock<PresetLayers> = OnceLock::new();
        BUILTIN.get_or_init(PresetLayers::builtin)
    }

    /// Add the templates in `yaml`, each replacing one with the same id. A
    /// bad file adds nothing.
    fn load(&mut self, yaml: &str) -> Result<(), PanelError> {
        let file: PresetFile = crate::yaml::from_yaml(yaml)?;
        for (id, template) in &file.templates {
            check_template(id, template)?;
        }
        self.templates.extend(file.templates);
        Ok(())
    }

    /// The template `id`.
    pub fn template(&self, id: &str) -> Option<&LayoutTemplate> {
        self.templates.get(id)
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

#[cfg(test)]
mod tests;
