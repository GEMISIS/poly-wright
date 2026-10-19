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
//!
//! The rules [`parse`] enforces, each failure worded so an agent can fix its
//! document:
//!
//! - The document is an object with a `components` array; `data` is optional
//!   (absent or `null` means `{}`) and otherwise must be an object.
//! - Every component has a unique, non-empty string `id` without `#` (which
//!   [`render`] uses to number template items) and a supported `component`.
//! - Properties are typed per component, and unknown ones are ignored. Every
//!   property is required except Text's `variant` (default `body`) and
//!   Button's `primary` (default `false`) and `action`.
//! - One component has the id `root`. Every referenced id exists, nothing
//!   references `root`, and each component is placed in one parent only, so
//!   the components form a tree: no cycles, at most [`MAX_COMPONENTS`]
//!   components, at most [`MAX_DEPTH`] levels from `root`.
//! - Paths are JSON Pointers ([RFC 6901](https://www.rfc-editor.org/rfc/rfc6901)):
//!   `~0` is `~`, `~1` is `/`, and any other `~` is an error.
//!
//! [`render`] resolves bindings: an absolute path (`/a/b`) from the data
//! root, a relative one (`b`) from the current template item (or from the
//! data root outside any template), and the empty path `""` is the item
//! itself. A missing binding draws as an empty string or `false` (and a `null`
//! action context value), and a template whose path is not an array draws no
//! children. Template items get stable ids `component#index`, nested ones
//! `component#outer#inner`.

use std::collections::BTreeMap;

use serde_json::Value;

mod document;
mod draw;
mod pointer;
mod tree;

/// The most components a view may have.
pub const MAX_COMPONENTS: usize = 500;
/// The deepest a view's tree may nest.
pub const MAX_DEPTH: usize = 32;
/// The most nodes [`render`] draws once templates repeat, so a view over a
/// large array (or templates nested over the same one) stays drawable.
pub const MAX_RENDERED_NODES: usize = 10_000;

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
///
/// # Errors
///
/// [`A2uiError::Invalid`] for a malformed document, component or property,
/// [`A2uiError::Unsupported`] for an unknown component type,
/// [`A2uiError::Missing`] for a reference to an id that does not exist,
/// [`A2uiError::Limits`] for too many components, too deep a tree or a
/// cycle, and [`A2uiError::Path`] for a binding that is not a JSON Pointer.
pub fn parse(document: &Value) -> Result<Surface, A2uiError> {
    document::parse(document)
}

/// Resolve `surface` from its `root` component into a tree to draw.
///
/// # Errors
///
/// A surface from [`parse`] fails only with [`A2uiError::Limits`] when its
/// templates would draw more than [`MAX_RENDERED_NODES`] nodes. One built by
/// hand can also fail with [`A2uiError::Invalid`] (no `root`),
/// [`A2uiError::Missing`] (a dangling reference) or [`A2uiError::Limits`]
/// (deeper than [`MAX_DEPTH`], which is how a cycle shows up).
pub fn render(surface: &Surface) -> Result<Node, A2uiError> {
    draw::render(surface)
}

/// Every project file `surface` binds with `{"file": ...}`, so the caller
/// knows what to read and watch. Paths are relative to the project root.
///
/// Contract §16.2; filled in by the components work package.
pub fn files(surface: &Surface) -> std::collections::BTreeSet<String> {
    let _ = surface;
    std::collections::BTreeSet::new()
}

/// [`render`], with the text of the files `surface` binds (keyed by the paths
/// [`files`] returns). A bound file that is missing from `files` resolves the
/// way a missing data path does.
///
/// # Errors
///
/// As [`render`].
pub fn render_with_files(
    surface: &Surface,
    files: &BTreeMap<String, String>,
) -> Result<Node, A2uiError> {
    let _ = files;
    draw::render(surface)
}

/// A JSON Schema (draft 2020-12) for a whole view document, for tools and
/// structured outputs that want the shape checked before [`parse`] checks the
/// rest (the tree rules a schema cannot express).
pub fn json_schema() -> Value {
    serde_json::json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "type": "object",
        "required": ["components"],
        "properties": {
            "components": {"type": "array", "items": {"type": "object"}},
            "data": {"type": ["object", "null"]}
        }
    })
}

/// Write `value` at the absolute JSON Pointer `path` in `data`, creating
/// objects along the way.
///
/// A missing or `null` member becomes an object when the path goes through
/// it. Array elements are replaced, never appended: the index must exist.
///
/// # Errors
///
/// [`A2uiError::Path`] when `path` does not start with `/`, has a `~` not
/// followed by `0` or `1`, indexes past the end of an array (or with
/// something that is not an index), or goes through a string, number or
/// boolean. `data` is unchanged on error.
pub fn set_value(data: &mut Value, path: &str, value: Value) -> Result<(), A2uiError> {
    pointer::set_value(data, path, value)
}

/// A compact description of the subset, with one example, for an agent's
/// instructions.
pub fn authoring_guide() -> &'static str {
    AUTHORING_GUIDE
}

const AUTHORING_GUIDE: &str = r##"Views are A2UI v0.9 documents limited to a small catalog:
{"components": [...], "data": {...}}.
- components is a flat list. Each item is {"id": "...", "component": "<Type>", ...properties}.
  Ids are unique and contain no "#". Exactly one component has the id "root".
  Containers name their children by id; each component sits in one parent only
  (root in none), so a second copy needs its own id.
- Types and properties (all required except variant, primary and action):
  Text      text, variant ("h1" | "h2" | "body" | "caption"; default "body")
  Button    label, primary (bool; default false), action {"event": {"name": "...", "context": {...}}}
  Row, Column, List   children: ["id", ...] or {"path": "/array", "componentId": "template-id"}
  Card      child: "id"
  Divider   (no properties)
  CheckBox  label, value (bool)
  TextField label, value (string)
- text, label, value and context values may be literals, or {"path": "/json/pointer"}
  into data (RFC 6901: "~1" is "/", "~0" is "~"). Inside a template, a path without
  a leading slash is relative to the current item, and "" is the item itself.
- Limits: at most 500 components, nested at most 32 deep, no cycles, and at most
  10000 nodes drawn once templates repeat.
Example:
{"components": [
  {"id": "root", "component": "Column", "children": ["title", "items"]},
  {"id": "title", "component": "Text", "text": "Open todos", "variant": "h2"},
  {"id": "items", "component": "List", "children": {"path": "/todos", "componentId": "todo"}},
  {"id": "todo", "component": "CheckBox", "label": {"path": "title"}, "value": {"path": "done"}}
 ],
 "data": {"todos": [{"title": "Write tests", "done": false}]}}"##;
