//! Whether a change to a panel reworks it or only tweaks it.
//!
//! A panel is agreed with its user before it is built, as a proposal, and
//! so is a change that reworks what it shows; a small change is made in
//! place. Which a change is must not rest on a model's judgement, so it is
//! read off the two specs ([`reworks`]): a change that takes a part away,
//! shows something else in one, binds one to another kind, adds more than
//! one part, or adds a part that wants the panel's main area, reworks the
//! panel. Anything else is a tweak: its title and description, a
//! component's props (a table's columns), its controllers and their
//! settings (a button's label, its prompt, a button added or removed),
//! the header's entries, the layout's ratios and arrangement of the same
//! slots, and one small part added.

use std::collections::BTreeMap;

use crate::binding::{ItemRef, Source};
use crate::catalog::Catalog;
use crate::spec::{ComponentInstance, PanelSpec};

/// What `spec`'s components are, by slot: each one's catalog component and
/// what kind it is bound to, as far as its binding says.
fn parts(spec: &PanelSpec) -> BTreeMap<&str, (Option<&str>, Option<String>)> {
    spec.components
        .iter()
        .filter_map(|part| Some((part.slot.as_deref()?, part)))
        .map(|(slot, part)| (slot, (part.component.as_deref(), bound_kind(spec, part))))
        .collect()
}

/// The kind `part` of `spec` is bound to: its binding's own, the kind of
/// the item its key names, or of the selection it follows, when one says.
fn bound_kind(spec: &PanelSpec, part: &ComponentInstance) -> Option<String> {
    let of = |item: &ItemRef| match item {
        ItemRef::Key(key) => key.split_once('/').map(|(kind, _)| kind.to_owned()),
        ItemRef::Selection(name) => spec.selections.get(name)?.kind.clone(),
        // What a link points at is the model's to say: a part that
        // follows one is told apart by the link it follows.
        ItemRef::Linked { selection, link } => Some(format!("${selection}.{link}")),
    };
    match &part.bind.as_ref()?.source {
        Source::Items { kind, .. } => Some(kind.clone()),
        Source::Item(item) | Source::Field { item, .. } => of(item),
        Source::Linked { from, .. } => of(from),
        _ => None,
    }
}

/// Why the change from `before` to `after` reworks the panel, in words;
/// `None` when it only tweaks it.
pub fn reworks(before: &PanelSpec, after: &PanelSpec, catalog: &Catalog) -> Option<String> {
    let (was, now) = (parts(before), parts(after));
    for (slot, (component, kind)) in &was {
        let Some((new_component, new_kind)) = now.get(slot) else {
            return Some(format!("it takes the {slot} part away"));
        };
        if new_component != component {
            let said = |component: &Option<&str>| component.unwrap_or("nothing").to_owned();
            return Some(format!(
                "its {slot} part shows {} in place of {}",
                said(new_component),
                said(component)
            ));
        }
        if new_kind != kind {
            return Some(format!("its {slot} part is bound to another kind"));
        }
    }
    let added: Vec<(&str, Option<&str>)> = now
        .iter()
        .filter(|(slot, _)| !was.contains_key(*slot))
        .map(|(slot, (component, _))| (*slot, *component))
        .collect();
    if added.len() > 1 {
        return Some(format!("it adds {} parts", added.len()));
    }
    let (slot, component) = added.first()?;
    let known = catalog.components.get((*component)?)?;
    let main = known.hints.prefers_main;
    main.then(|| format!("its new {slot} part wants the panel's main area"))
}

#[cfg(test)]
mod tests;
