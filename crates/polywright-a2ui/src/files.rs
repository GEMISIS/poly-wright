//! File bindings: which project files a view may name, and which ones it
//! does.

use std::collections::BTreeSet;

use crate::{Bound, Children, ComponentKind, LocalAction, Surface};

/// What a project file's path must look like, for messages.
pub(crate) const RULE: &str = "name a file relative to the project root, with \"/\" between its \
     parts and no \".\" or \"..\" parts, with no .git part and outside .polywright/worktrees/, \
     such as \
     \"docs/architecture.md\"";

/// Checks that `path` names a file inside the project that a view may read:
/// relative, `/`-separated, with no `.` or `..` parts, no drive, no `.git`
/// part at any depth, and not inside `.polywright/worktrees/` (in any
/// letter case, since macOS and Windows ignore it). Says what is wrong
/// otherwise.
pub(crate) fn check(path: &str) -> Result<(), &'static str> {
    if path.is_empty() {
        return Err("it is empty");
    }
    if path.starts_with('/') {
        return Err("it starts with \"/\"");
    }
    if path.contains('\\') {
        return Err("it uses \"\\\" between its parts");
    }
    if path.chars().any(char::is_control) {
        return Err("it has a control character");
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts[0].contains(':') {
        return Err("it names a drive or a URL");
    }
    if parts.iter().any(|part| part.is_empty()) {
        return Err("it has an empty part");
    }
    if parts.iter().any(|part| matches!(*part, "." | "..")) {
        return Err("it has a \".\" or \"..\" part");
    }
    if parts.iter().any(|part| part.eq_ignore_ascii_case(".git")) {
        return Err("it points into .git/");
    }
    let lower = |index: usize| parts.get(index).map(|part| part.to_ascii_lowercase());
    if lower(0).as_deref() == Some(".polywright") && lower(1).as_deref() == Some("worktrees") {
        return Err("it points into .polywright/worktrees/, where tasks keep their own copies");
    }
    Ok(())
}

/// Every file `surface` binds; see [`crate::files`]. An Image's own file is
/// not one (it is a picture, not text), but a JSON file its `src` reads a
/// path from is, and so is the file a template repeats over.
pub(crate) fn bound(surface: &Surface) -> BTreeSet<String> {
    let bindings = surface
        .components
        .values()
        .flat_map(|component| bounds(&component.kind))
        .filter_map(|bound| match bound {
            Bound::File { path, .. } => Some(path.clone()),
            Bound::Literal(_) | Bound::Path(_) => None,
        });
    let templates = surface
        .components
        .values()
        .filter_map(|component| match &component.kind {
            ComponentKind::Row { children }
            | ComponentKind::Column { children }
            | ComponentKind::List { children } => match children {
                Children::Template { file, .. } => file.clone(),
                Children::Explicit(_) => None,
            },
            _ => None,
        });
    bindings.chain(templates).collect()
}

/// Every bound value `kind` holds.
fn bounds(kind: &ComponentKind) -> Vec<&Bound> {
    match kind {
        ComponentKind::Text { text, .. }
        | ComponentKind::Markdown { text }
        | ComponentKind::Badge { text, .. } => vec![text],
        ComponentKind::Diagram { source, .. } => vec![source],
        ComponentKind::Button {
            label,
            action,
            local,
            ..
        } => {
            let mut all = vec![label];
            all.extend(action.iter().flat_map(|action| action.context.values()));
            match local {
                Some(LocalAction::Set { target, value }) => all.extend([target, value]),
                Some(LocalAction::Toggle(target)) => all.push(target),
                None => {}
            }
            all
        }
        ComponentKind::Slider {
            value,
            min,
            max,
            label,
            ..
        } => {
            let mut all = vec![value, min, max];
            all.extend(label);
            all
        }
        ComponentKind::Video { bind, .. } => bind.values().collect(),
        ComponentKind::CheckBox { label, value } | ComponentKind::TextField { label, value } => {
            vec![label, value]
        }
        ComponentKind::Table { rows, .. } => vec![rows],
        ComponentKind::Chart { labels, series, .. } => {
            let mut all = vec![labels];
            all.extend(series.iter().map(|series| &series.values));
            all
        }
        ComponentKind::Progress { value, label } => {
            let mut all = vec![value];
            all.extend(label);
            all
        }
        ComponentKind::Image {
            src, alt, caption, ..
        } => {
            let mut all = vec![alt];
            all.extend(caption);
            // The image itself is drawn, not read as text.
            if !matches!(src, Bound::File { pointer: None, .. }) {
                all.push(src);
            }
            all
        }
        ComponentKind::Row { .. }
        | ComponentKind::Column { .. }
        | ComponentKind::List { .. }
        | ComponentKind::Card { .. }
        | ComponentKind::Divider
        | ComponentKind::Tabs { .. }
        | ComponentKind::WebView { .. }
        | ComponentKind::Model3D { .. } => Vec::new(),
    }
}
