//! A small, validated subset of [A2UI v0.9](https://a2ui.org) for PolyWright's
//! generated views.
//!
//! A view is a document `{"components": [...], "data": {...}}`. Components are
//! a flat list, each `{"id": ..., "component": "<Type>", ...props}`, one of
//! which has the id `root`; containers reference children by id. Values are
//! either literals or `{"path": "/json/pointer"}` bindings into `data`.
//!
//! Supported components: `Text` (`text`, `variant`: `h1`/`h2`/`body`/`caption`),
//! `Button` (`label`, `primary`, `action: {"event": {"name", "context"}}`),
//! `Row`, `Column` and `List` (`children`: a list of ids, or
//! `{"path", "componentId"}` to repeat a template per array item), `Card`
//! (`child`), `Divider`, `CheckBox` (`label`, `value`) and `TextField`
//! (`label`, `value`). Anything else is rejected with a message the agent can
//! act on.
//!
//! [`parse`] validates a document into a [`Surface`]; [`render`] resolves it
//! into a [`Node`] tree the UI draws; [`set_value`] writes an edited value back.

use std::collections::BTreeMap;

use serde_json::Value;

/// The most components a view may have.
pub const MAX_COMPONENTS: usize = 500;
/// The deepest a view's tree may nest.
pub const MAX_DEPTH: usize = 32;

/// A validated view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Surface {
    /// Every component, by id.
    pub components: BTreeMap<String, Component>,
    /// The data model bindings read from and write to.
    pub data: Value,
}

/// One component.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Component {
    /// Its id.
    pub id: String,
    /// What it is.
    pub kind: ComponentKind,
}

/// A value that is either written in place or bound to the data model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bound {
    /// The value itself.
    Literal(Value),
    /// A JSON Pointer into the data model, absolute (`/a/b`) or relative to
    /// the template item being rendered (`b`).
    Path(String),
}

/// How a container names its children.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Children {
    /// These component ids, in order.
    Explicit(Vec<String>),
    /// The template component rendered once per item of the array at `path`.
    Template {
        /// The array's path.
        path: String,
        /// The template component's id.
        component: String,
    },
}

/// What a button does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    /// The event's name.
    pub name: String,
    /// The event's context, bound values allowed.
    pub context: BTreeMap<String, Bound>,
}

/// Text sizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextVariant {
    /// A title.
    H1,
    /// A section heading.
    H2,
    /// Ordinary text.
    Body,
    /// Small, quiet text.
    Caption,
}

/// The supported components.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComponentKind {
    /// Text.
    Text {
        /// The text.
        text: Bound,
        /// Its size.
        variant: TextVariant,
    },
    /// A button.
    Button {
        /// Its label.
        label: Bound,
        /// Whether it is the primary action.
        primary: bool,
        /// What it does.
        action: Option<Action>,
    },
    /// Children side by side.
    Row {
        /// The children.
        children: Children,
    },
    /// Children stacked.
    Column {
        /// The children.
        children: Children,
    },
    /// Children in a scrolling list.
    List {
        /// The children.
        children: Children,
    },
    /// One child in a framed card.
    Card {
        /// The child's id.
        child: String,
    },
    /// A separator line.
    Divider,
    /// A checkbox.
    CheckBox {
        /// Its label.
        label: Bound,
        /// Whether it is checked.
        value: Bound,
    },
    /// A one-line text input.
    TextField {
        /// Its label.
        label: Bound,
        /// Its text.
        value: Bound,
    },
}

/// A button's action, with its context resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedAction {
    /// The event's name.
    pub name: String,
    /// The event's context, every binding resolved.
    pub context: Value,
}

/// A view resolved against its data, ready to draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    /// Text.
    Text {
        /// The text.
        text: String,
        /// Its size.
        variant: TextVariant,
    },
    /// A button.
    Button {
        /// The component's id, stable across renders.
        id: String,
        /// Its label.
        label: String,
        /// Whether it is the primary action.
        primary: bool,
        /// What it does.
        action: Option<ResolvedAction>,
    },
    /// Children side by side.
    Row(Vec<Node>),
    /// Children stacked.
    Column(Vec<Node>),
    /// Children in a scrolling list.
    List(Vec<Node>),
    /// A framed card.
    Card(Box<Node>),
    /// A separator.
    Divider,
    /// A checkbox.
    CheckBox {
        /// The component's id plus the template item, stable across renders.
        id: String,
        /// Its label.
        label: String,
        /// Whether it is checked.
        checked: bool,
        /// Where an edit is written, if it is bound.
        path: Option<String>,
    },
    /// A one-line text input.
    TextField {
        /// The component's id plus the template item, stable across renders.
        id: String,
        /// Its label.
        label: String,
        /// Its text.
        value: String,
        /// Where an edit is written, if it is bound.
        path: Option<String>,
    },
}

/// Why a document is not a valid view.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum A2uiError {
    /// The document is not shaped like a view.
    #[error("invalid view: {0}")]
    Invalid(String),
    /// A component names a type this subset does not support.
    #[error(
        "component {id} uses unsupported type {kind}; supported: Text, Button, Row, Column, List, Card, Divider, CheckBox, TextField"
    )]
    Unsupported {
        /// The component.
        id: String,
        /// The type it named.
        kind: String,
    },
    /// A component references an id that does not exist.
    #[error("component {from} references missing component {missing}")]
    Missing {
        /// The referencing component.
        from: String,
        /// The missing id.
        missing: String,
    },
    /// The tree is too large, too deep, or has a cycle.
    #[error("view too large or cyclic: {0}")]
    Limits(String),
    /// A path is not a valid JSON Pointer, or cannot be written.
    #[error("bad path {0}")]
    Path(String),
}

/// Validate `document` into a [`Surface`].
pub fn parse(document: &Value) -> Result<Surface, A2uiError> {
    let _ = document;
    unimplemented!("work package G implements A2UI")
}

/// Resolve `surface` from its `root` component into a tree to draw.
pub fn render(surface: &Surface) -> Result<Node, A2uiError> {
    let _ = surface;
    unimplemented!("work package G implements A2UI")
}

/// Write `value` at the absolute JSON Pointer `path` in `data`, creating
/// objects along the way.
pub fn set_value(data: &mut Value, path: &str, value: Value) -> Result<(), A2uiError> {
    let _ = (data, path, value);
    unimplemented!("work package G implements A2UI")
}

/// A compact description of the subset, with one example, for an agent's
/// instructions.
pub fn authoring_guide() -> &'static str {
    AUTHORING_GUIDE
}

const AUTHORING_GUIDE: &str = r#"Views are A2UI v0.9 documents limited to a small catalog:
{"components": [...], "data": {...}}.
- components is a flat list. Each item is {"id": "...", "component": "<Type>", ...properties}.
  Exactly one component has the id "root". Containers name their children by id.
- Types and properties:
  Text      text, variant ("h1" | "h2" | "body" | "caption"; default "body")
  Button    label, primary (bool), action {"event": {"name": "...", "context": {...}}}
  Row, Column, List   children: ["id", ...] or {"path": "/array", "componentId": "template-id"}
  Card      child: "id"
  Divider   (no properties)
  CheckBox  label, value (bool)
  TextField label, value (string)
- Any value may be a literal, or {"path": "/json/pointer"} into data. Inside a
  template, a path without a leading slash is relative to the current item.
- Limits: at most 500 components, nested at most 32 deep, no cycles.
Example:
{"components": [
  {"id": "root", "component": "Column", "children": ["title", "items"]},
  {"id": "title", "component": "Text", "text": "Open todos", "variant": "h2"},
  {"id": "items", "component": "List", "children": {"path": "/todos", "componentId": "todo"}},
  {"id": "todo", "component": "CheckBox", "label": {"path": "title"}, "value": {"path": "done"}}
 ],
 "data": {"todos": [{"title": "Write tests", "done": false}]}}"#;
