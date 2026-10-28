//! Notes on a working panel's buttons ([`crate::error::Severity::Note`]):
//! never blocking, each saying how the panel would work better.
//!
//! - An agent button with no item to give an agent that reads some kind:
//!   it starts on nothing ([`Check::agent_fit`]).
//! - An agent button on an item of a kind its agent neither reads nor
//!   makes.
//! - Header buttons that say the same thing and show together
//!   ([`Check::header_notes`]). A header button that works on a selection
//!   only some tabs show is drawn only while one of them is open, so
//!   buttons on different tabs' selections never show together.

use std::collections::{BTreeMap, BTreeSet};

use super::Check;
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

    /// The header's buttons: two that say the same thing and show
    /// together.
    pub(super) fn header_notes(&mut self) {
        let tabs = self
            .presets
            .expand_layout(&self.spec.layout)
            .map(|tree| tabs_of(&tree))
            .unwrap_or_default();
        let mut labels: BTreeMap<&str, Vec<Option<BTreeSet<String>>>> = BTreeMap::new();
        for entry in &self.spec.header {
            let shown = self.tabs_showing(entry, &tabs);
            for pack in &entry.controllers {
                if let Some(label) = pack.param_str("label") {
                    labels.entry(label).or_default().push(shown.clone());
                }
            }
        }
        let together =
            |one: &Option<BTreeSet<String>>, other: &Option<BTreeSet<String>>| match (one, other) {
                (Some(one), Some(other)) => !one.is_disjoint(other),
                _ => true,
            };
        let mut found = Vec::new();
        for (label, shown) in labels {
            let count = shown
                .iter()
                .enumerate()
                .filter(|(at, one)| {
                    shown
                        .iter()
                        .enumerate()
                        .any(|(other, them)| other != *at && together(one, them))
                })
                .count();
            if count > 1 {
                found.push((label.to_owned(), count));
            }
        }
        for (label, count) in found {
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
    }

    /// The titles of the tabs `entry`'s buttons show with: the tabs whose
    /// views show the selections they work on, when only tabs do; `None`
    /// when they show whatever tab is open.
    fn tabs_showing(
        &self,
        entry: &ComponentInstance,
        tabs: &[(String, Vec<String>)],
    ) -> Option<BTreeSet<String>> {
        let targets = entry.button_targets();
        let slots: BTreeSet<&str> = self
            .spec
            .components
            .iter()
            .filter(|component| targets.iter().any(|name| component.shows_selection(name)))
            .filter_map(|component| component.slot.as_deref())
            .collect();
        let in_tab = |slot: &str| tabs.iter().any(|(_, held)| held.iter().any(|s| s == slot));
        if slots.is_empty() || !slots.iter().all(|slot| in_tab(slot)) {
            return None;
        }
        let titles = tabs
            .iter()
            .filter(|(_, held)| held.iter().any(|slot| slots.contains(slot.as_str())))
            .map(|(title, _)| title.clone());
        Some(titles.collect())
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
