//! Rendering: resolving a [`Surface`] against its data into a [`Node`] tree.

use serde_json::{Map, Value};

use crate::{
    A2uiError, Action, Bound, Children, Component, ComponentKind, MAX_DEPTH, MAX_RENDERED_NODES,
    Node, ResolvedAction, Surface, pointer, tree,
};

/// Resolves `surface` from its `root`; see [`crate::render`].
pub(crate) fn render(surface: &Surface) -> Result<Node, A2uiError> {
    let root = surface
        .components
        .get(tree::ROOT)
        .ok_or_else(tree::no_root)?;
    Renderer { surface, drawn: 0 }.draw(root, &Scope::default(), 1)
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

/// One render pass.
struct Renderer<'a> {
    /// What is being drawn.
    surface: &'a Surface,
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
                text: display(self.value(text, scope)),
                variant: *variant,
            },
            ComponentKind::Button {
                label,
                primary,
                action,
            } => Node::Button {
                id: key(component, scope),
                label: display(self.value(label, scope)),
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
                label: display(self.value(label, scope)),
                checked: self
                    .value(value, scope)
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                path: target(value, scope),
            },
            ComponentKind::TextField { label, value } => Node::TextField {
                id: key(component, scope),
                label: display(self.value(label, scope)),
                value: self
                    .value(value, scope)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                path: target(value, scope),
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

    /// What `bound` holds within `scope`, if anything.
    fn value(&self, bound: &'a Bound, scope: &Scope) -> Option<&'a Value> {
        match bound {
            Bound::Literal(value) => Some(value),
            Bound::Path(path) => self
                .surface
                .data
                .pointer(&pointer::absolute(path, &scope.item)),
        }
    }

    /// `action` with its context resolved; a missing binding is `null`.
    fn action(&self, action: &'a Action, scope: &Scope) -> ResolvedAction {
        let mut context = Map::new();
        for (key, bound) in &action.context {
            let value = self.value(bound, scope).cloned().unwrap_or(Value::Null);
            context.insert(key.clone(), value);
        }
        ResolvedAction {
            name: action.name.clone(),
            context: Value::Object(context),
        }
    }
}

/// The id a drawn input or button carries: the component's id plus its
/// template items.
fn key(component: &Component, scope: &Scope) -> String {
    format!("{}{}", component.id, scope.suffix)
}

/// Where an edit of `bound` is written: its absolute pointer, if bound.
fn target(bound: &Bound, scope: &Scope) -> Option<String> {
    match bound {
        Bound::Path(path) => Some(pointer::absolute(path, &scope.item)),
        Bound::Literal(_) => None,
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
