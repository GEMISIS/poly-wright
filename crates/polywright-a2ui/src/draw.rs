//! Rendering: resolving a [`Surface`] against its data and the project files
//! it binds into a [`Node`] tree.

use std::borrow::Cow;
use std::cell::OnceCell;
use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::{
    A2uiError, Action, Bound, ChartSeries, Children, Component, ComponentKind, MAX_DEPTH,
    MAX_RENDERED_NODES, Node, ResolvedAction, Series, Surface, TableColumn, pointer, tree,
};

/// Resolves `surface` from its `root` with `files`; see
/// [`crate::render_with_files`].
pub(crate) fn render(
    surface: &Surface,
    files: &BTreeMap<String, String>,
) -> Result<Node, A2uiError> {
    let root = surface
        .components
        .get(tree::ROOT)
        .ok_or_else(tree::no_root)?;
    let files = files
        .iter()
        .map(|(path, text)| (path.as_str(), (text.as_str(), OnceCell::new())))
        .collect();
    Renderer {
        surface,
        files,
        drawn: 0,
    }
    .draw(root, &Scope::default(), 1)
}

/// Which template item a component is drawn for.
#[derive(Default)]
struct Scope {
    /// The absolute pointer of the current template item: empty (the data
    /// root) outside any template.
    item: String,
    /// `#index` for each enclosing template item, outermost first, appended
    /// to drawn ids.
    suffix: String,
}

impl Scope {
    /// The scope of item `index` of the array at the absolute pointer `array`.
    fn enter(&self, array: &str, index: usize) -> Self {
        Self {
            item: format!("{array}/{index}"),
            suffix: format!("{}#{index}", self.suffix),
        }
    }
}

/// A bound file that cannot be used: missing, or not the JSON it is read as.
struct Unavailable {
    /// The file.
    file: String,
    /// Why it cannot be used, or `None` when it is missing.
    problem: Option<String>,
}

/// What a binding resolves to: a value, nothing (a missing path), or a file
/// that cannot be used.
type Resolved<'v> = Result<Option<Cow<'v, Value>>, Unavailable>;

/// How a file binding without a pointer is read.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Read {
    /// As text: Markdown, a Diagram's source, any text.
    Text,
    /// As JSON: the properties that take an array.
    Json,
}

/// A bound file's text, and the file read as JSON once something reads it
/// so.
type File<'a> = (&'a str, OnceCell<Result<Value, String>>);

/// One render pass.
struct Renderer<'a> {
    /// What is being drawn.
    surface: &'a Surface,
    /// Each bound file, by path.
    files: BTreeMap<&'a str, File<'a>>,
    /// How many nodes are drawn so far, held to [`MAX_RENDERED_NODES`].
    drawn: usize,
}

impl<'a> Renderer<'a> {
    /// Draws `component` at `depth` (the root is 1) within `scope`.
    fn draw(
        &mut self,
        component: &'a Component,
        scope: &Scope,
        depth: usize,
    ) -> Result<Node, A2uiError> {
        if depth > MAX_DEPTH {
            return Err(A2uiError::Limits(format!(
                "component {:?} is nested more than {MAX_DEPTH} levels deep; at most \
                 {MAX_DEPTH} are allowed (a cycle also shows up this way)",
                component.id
            )));
        }
        self.drawn += 1;
        if self.drawn > MAX_RENDERED_NODES {
            return Err(A2uiError::Limits(format!(
                "the view draws more than {MAX_RENDERED_NODES} nodes once its templates repeat; \
                 show fewer items, or avoid nesting templates over large arrays"
            )));
        }
        Ok(match &component.kind {
            ComponentKind::Text { text, variant } => Node::Text {
                text: display(self.value(text, scope).as_deref()),
                variant: *variant,
            },
            ComponentKind::Button {
                label,
                primary,
                action,
            } => Node::Button {
                id: key(component, scope),
                label: display(self.value(label, scope).as_deref()),
                primary: *primary,
                action: action.as_ref().map(|action| self.action(action, scope)),
            },
            ComponentKind::Row { children } => {
                Node::Row(self.children(component, children, scope, depth)?)
            }
            ComponentKind::Column { children } => {
                Node::Column(self.children(component, children, scope, depth)?)
            }
            ComponentKind::List { children } => {
                Node::List(self.children(component, children, scope, depth)?)
            }
            ComponentKind::Card { child } => {
                Node::Card(Box::new(self.child(component, child, scope, depth)?))
            }
            ComponentKind::Divider => Node::Divider,
            ComponentKind::CheckBox { label, value } => Node::CheckBox {
                id: key(component, scope),
                label: display(self.value(label, scope).as_deref()),
                checked: self
                    .value(value, scope)
                    .as_deref()
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                path: target(value, scope),
            },
            ComponentKind::TextField { label, value } => Node::TextField {
                id: key(component, scope),
                label: display(self.value(label, scope).as_deref()),
                value: self
                    .value(value, scope)
                    .as_deref()
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                path: target(value, scope),
            },
            ComponentKind::Markdown { text } => match self.resolve(text, scope, Read::Text) {
                Ok(text) => Node::Markdown {
                    id: key(component, scope),
                    text: display(text.as_deref()),
                },
                Err(unavailable) => waiting(component, scope, unavailable),
            },
            ComponentKind::Diagram { source, details } => {
                match self.resolve(source, scope, Read::Text) {
                    Ok(source) => Node::Diagram {
                        id: key(component, scope),
                        source: display(source.as_deref()),
                        details: details.clone(),
                    },
                    Err(unavailable) => waiting(component, scope, unavailable),
                }
            }
            ComponentKind::Table { columns, rows } => match self.table(columns, rows, scope) {
                Ok(rows) => Node::Table {
                    id: key(component, scope),
                    columns: columns.iter().map(|column| column.label.clone()).collect(),
                    rows,
                },
                Err(unavailable) => waiting(component, scope, unavailable),
            },
            ComponentKind::Chart {
                kind,
                labels,
                series,
            } => match self.chart(labels, series, scope) {
                Ok((labels, series)) => Node::Chart {
                    id: key(component, scope),
                    kind: *kind,
                    labels,
                    series,
                },
                Err(unavailable) => waiting(component, scope, unavailable),
            },
            ComponentKind::Progress { value, label } => Node::Progress {
                value: self
                    .value(value, scope)
                    .as_deref()
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0)
                    .clamp(0.0, 1.0),
                label: label
                    .as_ref()
                    .map(|label| display(self.value(label, scope).as_deref())),
            },
            ComponentKind::Badge { text, tone } => Node::Badge {
                text: display(self.value(text, scope).as_deref()),
                tone: *tone,
            },
            ComponentKind::Tabs { tabs } => {
                let mut drawn = Vec::with_capacity(tabs.len());
                for tab in tabs {
                    let child = self.child(component, &tab.child, scope, depth)?;
                    drawn.push((tab.label.clone(), child));
                }
                Node::Tabs {
                    id: key(component, scope),
                    tabs: drawn,
                }
            }
            ComponentKind::WebView {
                src,
                note,
                capabilities,
                size,
            } => Node::WebView {
                id: key(component, scope),
                src: src.clone(),
                note: note.clone(),
                capabilities: capabilities.clone(),
                size: *size,
            },
            ComponentKind::Model3D {
                file,
                size,
                toolbar,
                details,
            } => Node::Model3D {
                id: key(component, scope),
                file: file.clone(),
                size: *size,
                toolbar: *toolbar,
                details: details.clone(),
            },
        })
    }

    /// Draws `parent`'s `children` at `depth + 1`: each listed id, or the
    /// template once per item of its array.
    fn children(
        &mut self,
        parent: &Component,
        children: &'a Children,
        scope: &Scope,
        depth: usize,
    ) -> Result<Vec<Node>, A2uiError> {
        let mut nodes = Vec::new();
        match children {
            Children::Explicit(ids) => {
                for id in ids {
                    nodes.push(self.child(parent, id, scope, depth)?);
                }
            }
            Children::Template { path, component } => {
                let array = pointer::absolute(path, &scope.item);
                let items = self
                    .surface
                    .data
                    .pointer(&array)
                    .and_then(Value::as_array)
                    .map_or(0, Vec::len);
                for index in 0..items {
                    let item = scope.enter(&array, index);
                    nodes.push(self.child(parent, component, &item, depth)?);
                }
            }
        }
        Ok(nodes)
    }

    /// Draws the component `id`, placed in `parent`, at `depth + 1`.
    fn child(
        &mut self,
        parent: &Component,
        id: &str,
        scope: &Scope,
        depth: usize,
    ) -> Result<Node, A2uiError> {
        let component = self
            .surface
            .components
            .get(id)
            .ok_or_else(|| A2uiError::Missing {
                from: parent.id.clone(),
                missing: id.to_owned(),
            })?;
        self.draw(component, scope, depth + 1)
    }

    /// What `bound` holds within `scope`, reading a file without a pointer
    /// as `read` says.
    fn resolve(&self, bound: &'a Bound, scope: &Scope, read: Read) -> Resolved<'_> {
        match bound {
            Bound::Literal(value) => Ok(Some(Cow::Borrowed(value))),
            Bound::Path(path) => Ok(self
                .surface
                .data
                .pointer(&pointer::absolute(path, &scope.item))
                .map(Cow::Borrowed)),
            Bound::File { path, pointer } => {
                let Some((text, json)) = self.files.get(path.as_str()) else {
                    return Err(Unavailable {
                        file: path.clone(),
                        problem: None,
                    });
                };
                if pointer.is_none() && read == Read::Text {
                    return Ok(Some(Cow::Owned(Value::String((*text).to_owned()))));
                }
                let parsed = json
                    .get_or_init(|| serde_json::from_str(text).map_err(|error| error.to_string()));
                match parsed {
                    Ok(document) => Ok(document
                        .pointer(pointer.as_deref().unwrap_or_default())
                        .map(Cow::Borrowed)),
                    Err(why) => Err(Unavailable {
                        file: path.clone(),
                        problem: Some(format!("it isn’t valid JSON ({why})")),
                    }),
                }
            }
        }
    }

    /// What `bound` holds within `scope`, if anything; an unusable file
    /// holds nothing.
    fn value(&self, bound: &'a Bound, scope: &Scope) -> Option<Cow<'_, Value>> {
        self.resolve(bound, scope, Read::Text).ok().flatten()
    }

    /// Each item of the array `bound` holds within `scope`, as `each` makes
    /// it: none when it holds something else or nothing.
    fn array<T>(
        &self,
        bound: &'a Bound,
        scope: &Scope,
        each: impl Fn(&Value) -> T,
    ) -> Result<Vec<T>, Unavailable> {
        let value = self.resolve(bound, scope, Read::Json)?;
        Ok(match value.as_deref() {
            Some(Value::Array(items)) => items.iter().map(each).collect(),
            _ => Vec::new(),
        })
    }

    /// A table's rows, one cell per column. A row that is not an object
    /// shows itself in the first column.
    fn table(
        &self,
        columns: &[TableColumn],
        rows: &'a Bound,
        scope: &Scope,
    ) -> Result<Vec<Vec<String>>, Unavailable> {
        self.array(rows, scope, |row| match row {
            Value::Object(cells) => columns
                .iter()
                .map(|column| cell(cells.get(&column.key)))
                .collect(),
            other => (0..columns.len())
                .map(|index| {
                    if index == 0 {
                        cell(Some(other))
                    } else {
                        String::new()
                    }
                })
                .collect(),
        })
    }

    /// A chart's labels and series, padded to the same length: a missing
    /// label is its position from 1, and a missing value is a gap.
    fn chart(
        &self,
        labels: &'a Bound,
        series: &'a [ChartSeries],
        scope: &Scope,
    ) -> Result<(Vec<String>, Vec<Series>), Unavailable> {
        let mut labels = self.array(labels, scope, |label| cell(Some(label)))?;
        let mut drawn = Vec::with_capacity(series.len());
        for one in series {
            let values = self.array(&one.values, scope, Value::as_f64)?;
            drawn.push(Series {
                name: one.name.clone(),
                values,
            });
        }
        let points = drawn
            .iter()
            .map(|series| series.values.len())
            .fold(labels.len(), usize::max);
        while labels.len() < points {
            labels.push((labels.len() + 1).to_string());
        }
        for series in &mut drawn {
            series.values.resize(points, None);
        }
        Ok((labels, drawn))
    }

    /// `action` with its context resolved; a missing binding is `null`.
    fn action(&self, action: &'a Action, scope: &Scope) -> ResolvedAction {
        let mut context = Map::new();
        for (key, bound) in &action.context {
            let value = self
                .value(bound, scope)
                .map_or(Value::Null, Cow::into_owned);
            context.insert(key.clone(), value);
        }
        ResolvedAction {
            name: action.name.clone(),
            context: Value::Object(context),
        }
    }
}

/// The placeholder drawn for `component`, whose file is `unavailable`.
fn waiting(component: &Component, scope: &Scope, unavailable: Unavailable) -> Node {
    Node::Waiting {
        id: key(component, scope),
        file: unavailable.file,
        problem: unavailable.problem,
    }
}

/// The id a drawn input or button carries: the component's id plus its
/// template items.
fn key(component: &Component, scope: &Scope) -> String {
    format!("{}{}", component.id, scope.suffix)
}

/// Where an edit of `bound` is written: its absolute pointer, if bound to
/// the data model. A literal or a file cannot be edited.
fn target(bound: &Bound, scope: &Scope) -> Option<String> {
    match bound {
        Bound::Path(path) => Some(pointer::absolute(path, &scope.item)),
        Bound::Literal(_) | Bound::File { .. } => None,
    }
}

/// A value as text: strings as they are, numbers and booleans in JSON form,
/// and anything else (or nothing) as empty.
fn display(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Bool(flag)) => flag.to_string(),
        _ => String::new(),
    }
}

/// A value as a table cell or chart label: [`display`], with an array of
/// plain values listed with commas and any other array or object in JSON.
fn cell(value: Option<&Value>) -> String {
    match value {
        Some(Value::Array(items))
            if items
                .iter()
                .all(|item| !item.is_array() && !item.is_object()) =>
        {
            items
                .iter()
                .map(|item| display(Some(item)))
                .collect::<Vec<_>>()
                .join(", ")
        }
        Some(value @ (Value::Array(_) | Value::Object(_))) => value.to_string(),
        other => display(other),
    }
}
