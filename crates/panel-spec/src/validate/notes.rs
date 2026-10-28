//! Notes on a working panel's buttons ([`crate::error::Severity::Note`]):
//! never blocking, each saying how the panel would work better.
//!
//! - An agent button with no item to give an agent that reads some kind:
//!   it starts on nothing ([`Check::agent_fit`]).
//! - An agent button on an item of a kind its agent neither reads nor
//!   makes.
//! - Header buttons that say the same thing ([`Check::header_notes`]).
//! - A header button that works on a selection only one tab shows: it
//!   belongs in that tab.

use std::collections::BTreeMap;

use super::Check;
use crate::binding::{Binding, ItemRef, Source};
use crate::error::{ErrorCode, PanelError, Where};
use crate::spec::{ComponentInstance, Layout, PackRef};

impl Check<'_> {
    /// How an agent button fits its agent, when the model knows what the
    /// agent reads and makes: `kind` is the kind of the item it works on,
    /// when known; `subjectless` when it has no item, no binding and no
    /// selection to work on.
    pub(super) fn agent_fit(
        &mut self,
        attached: &PackRef,
        kind: Option<&str>,
        subjectless: bool,
        at: &Where,
    ) {
        let Some(agent) = attached.param_str("agent") else {
            return;
        };
        let Some(kinds) = self.model.agent_kinds(agent) else {
            return;
        };
        if subjectless && !kinds.consumes.is_empty() {
            self.push(
                PanelError::new(
                    ErrorCode::BindingUnresolvable,
                    format!(
                        "{agent} reads {} items, but this button gives it none, so it starts \
                         on nothing",
                        kinds.consumes.join(", ")
                    ),
                )
                .expected("item: a $selection of a kind it reads, or the button on a view of one")
                .note(),
                at.clone(),
            );
        }
        let declared = !kinds.consumes.is_empty() || !kinds.produces.is_empty();
        if let Some(kind) = kind.filter(|kind| declared && !kinds.handles(kind)) {
            let mut handled = kinds.consumes.clone();
            handled.extend(kinds.produces.iter().cloned());
            handled.dedup();
            self.push(
                PanelError::new(
                    ErrorCode::PackNotApplicable,
                    format!(
                        "{agent} neither reads nor makes a {kind}, the item this button gives it"
                    ),
                )
                .expected(format!(
                    "an agent that works on {kind} items, or an item of {}",
                    handled.join(", ")
                ))
                .actual(kind.to_owned())
                .note(),
                at.clone(),
            );
        }
    }

    /// The header's buttons: two that say the same thing, and one that
    /// works on a selection only one tab's views show.
    pub(super) fn header_notes(&mut self) {
        let mut labels: BTreeMap<&str, usize> = BTreeMap::new();
        for pack in self.spec.header.iter().flat_map(|entry| &entry.controllers) {
            if let Some(label) = pack.param_str("label") {
                *labels.entry(label).or_default() += 1;
            }
        }
        for (label, count) in labels.into_iter().filter(|(_, count)| *count > 1) {
            self.push(
                PanelError::new(
                    ErrorCode::PossibleDuplicate,
                    format!("{count} header buttons say {label:?}: the user can't tell them apart"),
                )
                .expected("a label each that says what it works on")
                .note(),
                self.here().component("header"),
            );
        }
        let Ok(tree) = self.presets.expand_layout(&self.spec.layout) else {
            return;
        };
        let tabs = tabs_of(&tree);
        for (index, entry) in self.spec.header.iter().enumerate() {
            for pack in &entry.controllers {
                let Some(name) = pack
                    .param_str("item")
                    .and_then(|item| item.strip_prefix('$'))
                else {
                    continue;
                };
                let shown: Vec<&(String, Vec<String>)> = tabs
                    .iter()
                    .filter(|(_, slots)| slots.iter().any(|slot| self.shows(slot, name)))
                    .collect();
                let [(title, slots)] = shown.as_slice() else {
                    continue;
                };
                let onto = slots.iter().find(|slot| self.shows(slot, name));
                let label = pack.param_str("label").unwrap_or(&pack.id);
                self.push(
                    PanelError::new(
                        ErrorCode::PackNotApplicable,
                        format!(
                            "the header button {label:?} works on ${name}, which only the \
                             {title:?} tab shows: it belongs in that tab"
                        ),
                    )
                    .expected(format!(
                        "the button on a view in the {title:?} tab{}",
                        onto.map(|slot| format!(", such as {slot}"))
                            .unwrap_or_default()
                    ))
                    .note(),
                    self.here().component(format!("header[{index}]")),
                );
            }
        }
    }

    /// Whether the component in `slot` shows or picks the selection
    /// `name`.
    fn shows(&self, slot: &str, name: &str) -> bool {
        self.spec
            .components
            .iter()
            .filter(|component| component.slot.as_deref() == Some(slot))
            .any(|component| uses(component, name))
    }
}

/// Whether `component` is bound to the selection `name`, or picks into it.
fn uses(component: &ComponentInstance, name: &str) -> bool {
    let bound = component
        .bind
        .as_ref()
        .is_some_and(|binding| on_selection(binding, name));
    let picks = component.controllers.iter().any(|pack| {
        pack.param_str("into") == Some(name)
            || pack
                .param_str("item")
                .and_then(|item| item.strip_prefix('$'))
                == Some(name)
    });
    bound || picks
}

/// Whether `binding` reads the selection `name`.
fn on_selection(binding: &Binding, name: &str) -> bool {
    let selected = |item: &ItemRef| matches!(item, ItemRef::Selection(own) if own == name);
    match &binding.source {
        Source::Item(item) | Source::Field { item, .. } => selected(item),
        Source::Linked { from, .. } => selected(from),
        Source::Selection(own) => own == name,
        _ => false,
    }
}

/// Each tab anywhere in `tree`: its title and the slots it holds.
fn tabs_of(tree: &Layout) -> Vec<(String, Vec<String>)> {
    match tree {
        Layout::Tabs(tabs) => tabs
            .iter()
            .flat_map(|tab| {
                let slots = tab.content.slots().into_iter().map(str::to_owned).collect();
                std::iter::once((tab.title.clone(), slots)).chain(tabs_of(&tab.content))
            })
            .collect(),
        Layout::Split(split) => [tabs_of(&split.a), tabs_of(&split.b)].concat(),
        Layout::Grid(grid) => grid.cells.iter().flat_map(tabs_of).collect(),
        Layout::Single(_) | Layout::Template { .. } => Vec::new(),
    }
}

#[cfg(test)]
mod tests;
