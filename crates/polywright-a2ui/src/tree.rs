//! The structural rules: one `root`, every reference resolves, and the
//! components form a tree no deeper than [`MAX_DEPTH`].
//!
//! Each component sits in one parent only (and `root` in none), which keeps
//! every drawn node's id unique and makes the parent links a forest: walking
//! up from any component either reaches the top of its tree or loops.

use std::collections::{BTreeMap, BTreeSet};

use crate::{A2uiError, Children, Component, ComponentKind, MAX_DEPTH};

/// The id of the component a view is drawn from.
pub(crate) const ROOT: &str = "root";

/// The error for a view without a `root` component.
pub(crate) fn no_root() -> A2uiError {
    A2uiError::Invalid(
        "no component has the id \"root\"; give the top-level component (usually a Column) \
         the id \"root\""
            .to_owned(),
    )
}

/// Checks the rules over `components`, in document order, so the first
/// offending component is the one reported.
pub(crate) fn check(components: &[Component]) -> Result<(), A2uiError> {
    if !components.iter().any(|component| component.id == ROOT) {
        return Err(no_root());
    }
    let ids: BTreeSet<&str> = components
        .iter()
        .map(|component| component.id.as_str())
        .collect();
    let mut parents = BTreeMap::new();
    for component in components {
        for child in references(&component.kind) {
            if !ids.contains(child) {
                return Err(A2uiError::Missing {
                    from: component.id.clone(),
                    missing: child.to_owned(),
                });
            }
            if child == ROOT {
                return Err(A2uiError::Limits(format!(
                    "component {:?} places \"root\" inside itself; \"root\" is the top of the \
                     view and cannot be a child",
                    component.id
                )));
            }
            if let Some(first) = parents.insert(child, component.id.as_str()) {
                return Err(A2uiError::Invalid(format!(
                    "component {child:?} is placed twice (in {first:?} and in {:?}); a component \
                     sits in one parent only, so give the second copy its own id",
                    component.id
                )));
            }
        }
    }
    for component in components {
        ancestry(&component.id, &parents)?;
    }
    Ok(())
}

/// The ids `kind` places inside itself, in order; a template counts once.
fn references(kind: &ComponentKind) -> Vec<&str> {
    match kind {
        ComponentKind::Row { children }
        | ComponentKind::Column { children }
        | ComponentKind::List { children } => match children {
            Children::Explicit(ids) => ids.iter().map(String::as_str).collect(),
            Children::Template { component, .. } => vec![component.as_str()],
        },
        ComponentKind::Card { child } => vec![child.as_str()],
        ComponentKind::Tabs { tabs } => tabs.iter().map(|tab| tab.child.as_str()).collect(),
        ComponentKind::Text { .. }
        | ComponentKind::Button { .. }
        | ComponentKind::Divider
        | ComponentKind::CheckBox { .. }
        | ComponentKind::TextField { .. }
        | ComponentKind::Markdown { .. }
        | ComponentKind::Diagram { .. }
        | ComponentKind::Table { .. }
        | ComponentKind::Chart { .. }
        | ComponentKind::Progress { .. }
        | ComponentKind::Badge { .. }
        | ComponentKind::Image { .. }
        | ComponentKind::Slider { .. }
        | ComponentKind::WebView { .. }
        | ComponentKind::Model3D { .. }
        | ComponentKind::Video { .. } => Vec::new(),
    }
}

/// Walks up from `id` through `parents` (child to parent), failing on a loop,
/// or when `id` sits more than [`MAX_DEPTH`] levels down from `root` (which is
/// level 1).
fn ancestry(id: &str, parents: &BTreeMap<&str, &str>) -> Result<(), A2uiError> {
    let mut chain = vec![id];
    let mut seen = BTreeSet::from([id]);
    let mut current = id;
    while let Some(&parent) = parents.get(current) {
        if !seen.insert(parent) {
            // `chain` runs child to parent and `parent` is already on it: the
            // links from there on are the loop. Report it parent to child.
            let start = chain.iter().position(|link| *link == parent).unwrap_or(0);
            let mut cycle = vec![parent];
            cycle.extend(chain.split_off(start).into_iter().rev());
            return Err(A2uiError::Limits(format!(
                "component {parent:?} contains itself ({}); a view must be a tree, so break \
                 the loop",
                cycle.join(" -> ")
            )));
        }
        chain.push(parent);
        current = parent;
    }
    if current == ROOT && chain.len() > MAX_DEPTH {
        return Err(A2uiError::Limits(format!(
            "component {id:?} is nested {} levels deep under \"root\"; at most {MAX_DEPTH} are \
             allowed, so flatten some Rows, Columns or Cards",
            chain.len()
        )));
    }
    Ok(())
}
