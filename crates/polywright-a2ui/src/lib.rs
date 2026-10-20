//! A small, validated subset of [A2UI v0.9](https://a2ui.org) for PolyWright's
//! generated views.
//!
//! A view is a document `{"components": [...], "data": {...}}`. Components are
//! a flat list, each `{"id": ..., "component": "<Type>", ...props}`, one of
//! which has the id `root`; containers reference children by id. Values are
//! literals, `{"path": "/json/pointer"}` bindings into `data`, or
//! `{"file": "docs/architecture.md"}` bindings to a project file (with an
//! optional `"path"` pointer into the file read as JSON).
//!
//! Supported components: `Text` (`text`, `variant`: `h1`/`h2`/`body`/`caption`),
//! `Button` (`label`, `primary`, `action: {"event": {"name", "context"}}`),
//! `Row`, `Column` and `List` (`children`: a list of ids, or
//! `{"path", "componentId"}` to repeat a template per array item), `Card`
//! (`child`), `Divider`, `CheckBox` (`label`, `value`), `TextField`
//! (`label`, `value`), `Markdown` (`text`), `Diagram` (`source`, a Mermaid
//! flowchart, and `details` per node), `Table` (`columns`, `rows`), `Chart`
//! (`kind`: `bar`/`line`, `labels`, `series`), `Progress` (`value`, `label`),
//! `Badge` (`text`, `tone`), `Tabs` (`tabs`), `Image` (`src`, `alt`,
//! `caption`, `fit`, `height`; see [`media`]), and the web components
//! `WebView` (`src`, `note`, `capabilities`, `height` or `aspect`),
//! `Model3D` (`file`, `height` or `aspect`, `toolbar`, `details`; see
//! [`web`]) and `Video` (`file`, `poster`, `controls`, `muted`, `height` or
//! `aspect`). Anything else is rejected with a message the agent can act on.
//!
//! [`parse`] validates a document into a [`Surface`]; [`render`] resolves it
//! into a [`Node`] tree the UI draws, and [`render_with_files`] does the same
//! with the text of the project files it binds ([`files`] lists them);
//! [`set_value`] writes an edited value back. [`json_schema`] describes the
//! document's shape for tools and structured outputs,
//! [`authoring_guide`] tells an agent how to write one, and [`recipes`]
//! are proven panels to start from.
//!
//! The rules [`parse`] enforces, each failure worded so an agent can fix its
//! document:
//!
//! - The document is an object with a `components` array; `data` is optional
//!   (absent or `null` means `{}`) and otherwise must be an object.
//! - Every component has a unique, non-empty string `id` without `#` (which
//!   [`render`] uses to number template items) and a supported `component`.
//! - Properties are typed per component, and unknown ones are ignored. Every
//!   property is required except Text's `variant` (default `body`), Button's
//!   `primary` (default `false`) and `action`, Diagram's `details`,
//!   Progress's `label`, Badge's `tone` (default `neutral`), Image's
//!   `caption`, `fit` (default `contain`) and `height`, WebView's
//!   `capabilities`, Model3D's `toolbar` (default `true`) and `details`, and
//!   Video's `poster`, `controls` (default `true`) and `muted` (default
//!   `false`). A WebView, Model3D or Video takes `height` (default 360) or
//!   `aspect`, not both.
//! - One component has the id `root`. Every referenced id exists, nothing
//!   references `root`, and each component is placed in one parent only, so
//!   the components form a tree: no cycles, at most [`MAX_COMPONENTS`]
//!   components, at most [`MAX_DEPTH`] levels from `root`.
//! - Paths are JSON Pointers ([RFC 6901](https://www.rfc-editor.org/rfc/rfc6901)):
//!   `~0` is `~`, `~1` is `/`, and any other `~` is an error.
//! - A file binding names a file relative to the project root, with `/`
//!   between its parts, no `.` or `..` parts, no leading `/` and no drive, and
//!   no `.git` part, and not inside `.polywright/worktrees/`. Its `"path"`, if any, is
//!   an absolute JSON Pointer (or `""` for the whole file).
//!
//! [`render`] resolves bindings: an absolute path (`/a/b`) from the data
//! root, a relative one (`b`) from the current template item (or from the
//! data root outside any template), and the empty path `""` is the item
//! itself. A missing binding draws as an empty string or `false` (and a `null`
//! action context value), and a template whose path is not an array draws no
//! children. Template items get stable ids `component#index`, nested ones
//! `component#outer#inner`. A template may also repeat over an array in a
//! project file (`{"file", "path", "componentId"}`): inside it, a relative
//! path reads the file's item, and an absolute one still reads `data`.
//!
//! A file binding resolves to the file's text, or with a `"path"`, to the
//! value at that pointer in the file parsed as JSON; the properties that take
//! an array (Table's `rows`, Chart's `labels` and `values`) always read their
//! file as JSON. A missing file resolves like a missing path, and so does a
//! file that is not valid JSON where JSON is read, except that a Markdown,
//! Diagram, Table or Chart bound to one draws as [`Node::Waiting`], which says
//! which file it waits for and why.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

mod controls;
mod document;
mod draw;
mod files;
mod guide;
pub mod media;
mod pointer;
mod recipes;
mod schema;
mod tree;
mod viz;
pub mod web;

/// The most components a view may have.
pub const MAX_COMPONENTS: usize = 500;
/// The deepest a view's tree may nest.
pub const MAX_DEPTH: usize = 32;
/// The most nodes [`render`] draws once templates repeat, so a view over a
/// large array (or templates nested over the same one) stays drawable.
pub const MAX_RENDERED_NODES: usize = 10_000;
/// The most series a Chart may plot, one color each; more than that stops
/// being readable.
pub const MAX_SERIES: usize = 8;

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

/// A value that is written in place, bound to the data model, or bound to a
/// project file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bound {
    /// The value itself.
    Literal(Value),
    /// A JSON Pointer into the data model, absolute (`/a/b`) or relative to
    /// the template item being rendered (`b`).
    Path(String),
    /// A project file: its text, or the value at `pointer` in it read as
    /// JSON.
    File {
        /// The file, relative to the project root, such as
        /// `docs/architecture.md`.
        path: String,
        /// An absolute JSON Pointer into the file read as JSON, or `""` for
        /// the whole file.
        pointer: Option<String>,
    },
}

/// How a container names its children.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Children {
    /// These component ids, in order.
    Explicit(Vec<String>),
    /// The template component rendered once per item of the array at `path`.
    Template {
        /// The project file the array is in, read as JSON; `None` for the
        /// data model.
        file: Option<String>,
        /// The array's path.
        path: String,
        /// The template component's id.
        component: String,
    },
}

/// Where an edit is written: the panel's data, or a project file read as
/// JSON (in practice the panel's own `state.json`, which the shell writes
/// back to disk).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Target {
    /// An absolute JSON Pointer into the data model.
    Data(String),
    /// An absolute JSON Pointer into a project file read as JSON.
    File {
        /// The file, relative to the project root.
        file: String,
        /// Where in it.
        pointer: String,
    },
}

/// A value a control writes, and where: resolved for drawing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bind {
    /// Where it is written.
    pub target: Target,
    /// What it holds now (`null` when nothing is there yet), or for a
    /// button, what it writes.
    pub value: Value,
}

/// What a button does on its own, with no model call: write the panel's
/// data (or its state file).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalAction {
    /// Write a value: a literal (`{"set": {"path", "value"}}`), or one read
    /// from elsewhere (`{"set": {"path", "from"}}`).
    Set {
        /// Where: a data path or a file binding with a pointer.
        target: Bound,
        /// What.
        value: Bound,
    },
    /// Flip a boolean (`{"toggle": path}`).
    Toggle(Bound),
}

/// The names a Video's `bind` takes, each a two-way data path.
pub const MEDIA_BINDS: [&str; 6] = ["time", "playing", "in", "out", "rate", "muted"];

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

/// One column of a Table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableColumn {
    /// The member of each row object the column shows.
    pub key: String,
    /// The column's heading.
    pub label: String,
}

/// What a Chart draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChartKind {
    /// Bars, grouped by label: amounts across categories.
    Bar,
    /// Lines through the labels: a trend over time.
    Line,
}

/// One series of a Chart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChartSeries {
    /// What the legend and tooltip call it.
    pub name: String,
    /// Its numbers, one per label.
    pub values: Bound,
}

/// One tab of a Tabs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    /// What the tab says.
    pub label: String,
    /// The id of the component it shows.
    pub child: String,
}

/// What a Badge means, which decides its colors.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum BadgeTone {
    /// Nothing to celebrate or worry about.
    #[default]
    Neutral,
    /// Highlighted.
    Accent,
    /// Healthy or done.
    Success,
    /// Needs attention.
    Warning,
    /// Failed.
    Danger,
}

/// How an Image fills its box when the box's shape is not the image's.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ImageFit {
    /// All of the image shows, with room around it.
    #[default]
    Contain,
    /// The image fills the box, cropped to it.
    Cover,
}

/// More about one node of a Diagram, shown when it is selected.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NodeDetail {
    /// A description.
    pub text: Option<String>,
    /// A project file that implements it, relative to the project root.
    pub file: Option<String>,
    /// The id of a panel that shows more.
    pub panel: Option<String>,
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
        /// What it sends the Project Agent.
        action: Option<Action>,
        /// What it writes itself, with no model call.
        local: Option<LocalAction>,
    },
    /// A number picked along a range: a two-way edit.
    Slider {
        /// The number: bound to where it is written.
        value: Bound,
        /// The low end.
        min: Bound,
        /// The high end.
        max: Bound,
        /// The step it snaps to, if any.
        step: Option<serde_json::Number>,
        /// What it sets.
        label: Option<Bound>,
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
    /// A Markdown document.
    Markdown {
        /// The Markdown.
        text: Bound,
    },
    /// A Mermaid flowchart.
    Diagram {
        /// The Mermaid source.
        source: Bound,
        /// More about its nodes, by Mermaid node id.
        details: BTreeMap<String, NodeDetail>,
    },
    /// Rows of objects under column headings.
    Table {
        /// The columns, in order.
        columns: Vec<TableColumn>,
        /// The rows: an array of objects.
        rows: Bound,
    },
    /// A bar or line chart.
    Chart {
        /// Bars or lines.
        kind: ChartKind,
        /// The categories or points in time: an array.
        labels: Bound,
        /// The series, each with one number per label.
        series: Vec<ChartSeries>,
    },
    /// How far along something is.
    Progress {
        /// From 0 to 1; anything outside is clamped.
        value: Bound,
        /// What is progressing.
        label: Option<Bound>,
    },
    /// A small status label.
    Badge {
        /// The label.
        text: Bound,
        /// What it means.
        tone: BadgeTone,
    },
    /// Alternative views of the same thing, one shown at a time.
    Tabs {
        /// The tabs, in order.
        tabs: Vec<Tab>,
    },
    /// A web view: a page in the panel's own folder, shown by the OS
    /// webview, for what nothing native can show yet.
    WebView {
        /// The page, `.polywright/panels/<id>/….html` (or under
        /// `.polywright/local/panels/`).
        src: String,
        /// Why no native component fits, which doubles as a request for one.
        note: String,
        /// What the page may reach beyond its folder.
        capabilities: WebCapabilities,
        /// How tall it is.
        size: ViewSize,
    },
    /// A picture from a project file, drawn natively.
    Image {
        /// The image: a project path (a literal, or a `{"file"}` binding to
        /// the image itself), or a binding that reads a project path (from
        /// data, or from a JSON file with a pointer).
        src: Bound,
        /// What it shows, for people who can't see it.
        alt: Bound,
        /// A line under it.
        caption: Option<Bound>,
        /// How it fills its box.
        fit: ImageFit,
        /// How tall its box is, in logical pixels; `None` for the image's
        /// own shape at the container's width.
        height: Option<u32>,
    },
    /// A video from a project file, played by PolyWright's own player page
    /// until a native player exists.
    Video {
        /// The video, relative to the project root.
        file: String,
        /// An image shown before it plays, relative to the project root.
        poster: Option<String>,
        /// Whether it shows its controls.
        controls: bool,
        /// Whether it starts muted.
        muted: bool,
        /// How tall it is.
        size: ViewSize,
        /// Whether it shows trim handles.
        trim: bool,
        /// Its playback, two ways, by [`MEDIA_BINDS`] name.
        bind: BTreeMap<String, Bound>,
    },
    /// A 3D model from a project file, in PolyWright's own viewer.
    Model3D {
        /// The `.glb`, `.gltf`, `.obj` or `.stl` file, relative to the
        /// project root.
        file: String,
        /// How tall it is.
        size: ViewSize,
        /// Whether it shows its toolbar (Reset view, Wireframe, Background).
        toolbar: bool,
        /// More about its parts, by mesh or node name.
        details: BTreeMap<String, NodeDetail>,
    },
}

/// What a web view may reach beyond its own folder. The host checks every
/// request against it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WebCapabilities {
    /// `https://` origins it may load from, each once the user allows it.
    pub network: Vec<String>,
    /// Project files it may read: paths, or globs such as `models/**/*.glb`.
    pub files: Vec<String>,
}

/// How tall a web view or 3D model is; its width is always its
/// container's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewSize {
    /// This many logical pixels, from [`web::MIN_HEIGHT`] to
    /// [`web::MAX_HEIGHT`].
    Height(u32),
    /// A shape: the height follows the width.
    Aspect(Aspect),
}

impl ViewSize {
    /// The height, in logical pixels, at `width`.
    pub fn height(self, width: f32) -> f32 {
        match self {
            Self::Height(pixels) => pixels as f32,
            Self::Aspect(aspect) => width / aspect.ratio(),
        }
    }
}

/// A web view's or 3D model's shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aspect {
    /// 16:9.
    Wide,
    /// 4:3.
    Standard,
    /// 1:1.
    Square,
}

impl Aspect {
    /// Width over height.
    pub fn ratio(self) -> f32 {
        match self {
            Self::Wide => 16.0 / 9.0,
            Self::Standard => 4.0 / 3.0,
            Self::Square => 1.0,
        }
    }
}

/// A button's action, with its context resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedAction {
    /// The event's name.
    pub name: String,
    /// The event's context, every binding resolved.
    pub context: Value,
}

/// One series of a drawn chart.
#[derive(Debug, Clone, PartialEq)]
pub struct Series {
    /// Its name.
    pub name: String,
    /// One value per label; `None` where the data has no number.
    pub values: Vec<Option<f64>>,
}

/// A view resolved against its data, ready to draw.
#[derive(Debug, Clone, PartialEq)]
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
        /// What it sends the Project Agent.
        action: Option<ResolvedAction>,
        /// What it writes itself, and where.
        local: Option<Bind>,
    },
    /// A slider.
    Slider {
        /// The component's id plus the template item, stable across renders.
        id: String,
        /// What it sets.
        label: Option<String>,
        /// Its number, within the range.
        value: f64,
        /// The low end.
        min: f64,
        /// The high end.
        max: f64,
        /// The step it snaps to.
        step: Option<f64>,
        /// Where an edit is written, if it is bound.
        target: Option<Target>,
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
    /// A Markdown document.
    Markdown {
        /// The component's id plus the template item, stable across renders.
        id: String,
        /// The Markdown.
        text: String,
    },
    /// A Mermaid flowchart.
    Diagram {
        /// The component's id plus the template item, stable across renders.
        id: String,
        /// The Mermaid source.
        source: String,
        /// More about its nodes, by Mermaid node id.
        details: BTreeMap<String, NodeDetail>,
    },
    /// A table.
    Table {
        /// The component's id plus the template item, stable across renders.
        id: String,
        /// The column headings.
        columns: Vec<String>,
        /// The rows, one cell per column, as text.
        rows: Vec<Vec<String>>,
    },
    /// A chart.
    Chart {
        /// The component's id plus the template item, stable across renders.
        id: String,
        /// Bars or lines.
        kind: ChartKind,
        /// One label per point; as many as the longest series.
        labels: Vec<String>,
        /// The series, each with one value per label.
        series: Vec<Series>,
    },
    /// How far along something is.
    Progress {
        /// From 0 to 1.
        value: f64,
        /// What is progressing.
        label: Option<String>,
    },
    /// A small status label.
    Badge {
        /// The label.
        text: String,
        /// What it means.
        tone: BadgeTone,
    },
    /// Tabs, each with its label and what it shows.
    Tabs {
        /// The component's id plus the template item, stable across renders.
        id: String,
        /// The tabs, in order.
        tabs: Vec<(String, Node)>,
    },
    /// A web view.
    WebView {
        /// The component's id plus the template item, stable across renders.
        id: String,
        /// The page, relative to the project root.
        src: String,
        /// Why it is a web view.
        note: String,
        /// What the page may reach beyond its folder.
        capabilities: WebCapabilities,
        /// How tall it is.
        size: ViewSize,
    },
    /// A picture.
    Image {
        /// The component's id plus the template item, stable across renders.
        id: String,
        /// The image file, relative to the project root, or `None` when its
        /// binding names no image file.
        src: Option<String>,
        /// What it shows.
        alt: String,
        /// The line under it.
        caption: Option<String>,
        /// How it fills its box.
        fit: ImageFit,
        /// How tall its box is.
        height: Option<u32>,
    },
    /// A video.
    Video {
        /// The component's id plus the template item, stable across renders.
        id: String,
        /// The video file, relative to the project root.
        file: String,
        /// The image shown before it plays.
        poster: Option<String>,
        /// Whether it shows its controls.
        controls: bool,
        /// Whether it starts muted.
        muted: bool,
        /// How tall it is.
        size: ViewSize,
        /// Whether it shows trim handles.
        trim: bool,
        /// Its playback, two ways, by [`MEDIA_BINDS`] name.
        bind: BTreeMap<String, Bind>,
    },
    /// A 3D model.
    Model3D {
        /// The component's id plus the template item, stable across renders.
        id: String,
        /// The 3D file, relative to the project root.
        file: String,
        /// How tall it is.
        size: ViewSize,
        /// Whether it shows its toolbar.
        toolbar: bool,
        /// More about its parts, by mesh or node name.
        details: BTreeMap<String, NodeDetail>,
    },
    /// A Markdown, Diagram, Table or Chart whose bound file is missing, or
    /// is not the JSON it is read as: drawn as a quiet placeholder.
    Waiting {
        /// The component's id plus the template item, stable across renders.
        id: String,
        /// The file, relative to the project root.
        file: String,
        /// Why the file cannot be used, or `None` when it does not exist.
        problem: Option<String>,
    },
}

/// A proven, polished panel layout a panel designer starts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recipe {
    /// Its id, which is also the panel's id: `[a-z0-9-]{1,64}`.
    pub id: &'static str,
    /// The panel's title.
    pub title: &'static str,
    /// When it fits, finishing "use it when ...".
    pub use_when: &'static str,
    /// How to write the files it binds, and who keeps them current.
    pub guide: &'static str,
    /// A complete view document, as JSON text.
    pub example: &'static str,
}

/// Why a document is not a valid view.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum A2uiError {
    /// The document is not shaped like a view.
    #[error("invalid view: {0}")]
    Invalid(String),
    /// A component names a type this subset does not support.
    #[error("component {id} uses unsupported type {kind}; supported: {supported}", supported = SUPPORTED)]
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

/// Every supported component type, for messages.
pub(crate) const SUPPORTED: &str = "Text, Button, Row, Column, List, Card, Divider, CheckBox, \
    TextField, Slider, Markdown, Diagram, Table, Chart, Progress, Badge, Tabs, Image, WebView, \
    Model3D, Video";

/// Validate `document` into a [`Surface`].
///
/// # Errors
///
/// [`A2uiError::Invalid`] for a malformed document, component or property
/// (a file binding outside the project included),
/// [`A2uiError::Unsupported`] for an unknown component type,
/// [`A2uiError::Missing`] for a reference to an id that does not exist,
/// [`A2uiError::Limits`] for too many components, too deep a tree or a
/// cycle, and [`A2uiError::Path`] for a binding that is not a JSON Pointer.
pub fn parse(document: &Value) -> Result<Surface, A2uiError> {
    document::parse(document)
}

/// Resolve `surface` from its `root` component into a tree to draw, with no
/// project files: every file binding resolves as missing.
///
/// # Errors
///
/// A surface from [`parse`] fails only with [`A2uiError::Limits`] when its
/// templates would draw more than [`MAX_RENDERED_NODES`] nodes. One built by
/// hand can also fail with [`A2uiError::Invalid`] (no `root`),
/// [`A2uiError::Missing`] (a dangling reference) or [`A2uiError::Limits`]
/// (deeper than [`MAX_DEPTH`], which is how a cycle shows up).
pub fn render(surface: &Surface) -> Result<Node, A2uiError> {
    render_with_files(surface, &BTreeMap::new())
}

/// Every project file `surface` binds with `{"file": ...}`, so the caller
/// knows what to read and watch. Paths are relative to the project root.
pub fn files(surface: &Surface) -> BTreeSet<String> {
    files::bound(surface)
}

/// [`render`], with the text of the files `surface` binds (keyed by the paths
/// [`files`] returns). A bound file that is missing from `files` resolves the
/// way a missing data path does, and a Markdown, Diagram, Table or Chart
/// bound to it draws as [`Node::Waiting`].
///
/// # Errors
///
/// As [`render`].
pub fn render_with_files(
    surface: &Surface,
    files: &BTreeMap<String, String>,
) -> Result<Node, A2uiError> {
    draw::render(surface, files)
}

/// A JSON Schema (draft 2020-12) for a whole view document, for tools and
/// structured outputs that want the shape checked before [`parse`] checks the
/// rest (the tree rules a schema cannot express).
///
/// It describes every component with its required properties and each form
/// a bound value takes, and is self-contained: no `$ref`, so it can be
/// embedded in a larger schema. An embedder drops the top-level `$schema`,
/// which belongs only at a document's root.
pub fn json_schema() -> Value {
    schema::document()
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

/// A compact description of the subset, with examples, for an agent's
/// instructions.
pub fn authoring_guide() -> &'static str {
    guide::GUIDE
}

/// Every panel recipe, each general enough for any kind of project:
/// `pipeline`, `calendar`, `assets`, `checklist`, `metrics`, `roadmap`,
/// `decisions`, `overview` and `model-viewer`. Each example binds its files
/// and parses and renders with them. A project that needs something more
/// particular composes it from the components.
pub fn recipes() -> &'static [Recipe] {
    &recipes::RECIPES
}

/// The recipes as a compact list for an agent: each one's id, title, when to
/// use it and how to build it, one per line.
pub fn recipe_brief() -> String {
    recipes::brief()
}
