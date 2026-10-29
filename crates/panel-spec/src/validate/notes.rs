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
//! - An agent button that remakes one part of its item (it names a `slot`)
//!   whose prompt asks for changes to files: it may change only that part,
//!   so the files stay as they are ([`Check::fenced_prompt`]).
//! - A frames view (an animation, a sprite sheet) bound to a bare project
//!   file that is an item's part: the file is one picture, while the item
//!   knows its frames ([`Check::bare_frames`]).
//! - A form bound to items whose fields may be edited, with no pack that
//!   edits them: it shows them read-only ([`Check::read_only_form`]).
//! - Two views that show the same thing, bound and set the same
//!   ([`Check::twice_shown`]).

use std::collections::{BTreeMap, BTreeSet};

use super::Check;
use crate::binding::{ItemRef, Source};
use crate::error::{ErrorCode, PanelError, Where};
use crate::open::FILE;
use crate::slice::MutationKind;
use crate::spec::{ComponentInstance, Layout, PackRef};

/// The views that play or cut an item's frames.
pub(crate) const FRAMES_VIEWS: [&str; 2] = ["view.animation", "view.sprite_sheet"];

/// The forms, each with the pack that edits its fields.
const FORMS: [(&str, &str); 1] = [("view.field_grid", "ctl.field_edit")];

/// The files `prompt` names: words with a folder and an extension
/// (`scripts/player.gd`), trimmed of the punctuation around them.
pub(crate) fn named_files(prompt: &str) -> Vec<&str> {
    let edge = |c: char| !(c.is_alphanumeric() || matches!(c, '/' | '.' | '_' | '-'));
    prompt
        .split_whitespace()
        .map(|word| word.trim_matches(edge).trim_end_matches('.'))
        .filter(|word| {
            let file = word.rsplit('/').next().unwrap_or_default();
            let ext = file.rsplit_once('.').map(|(_, ext)| ext);
            word.contains('/')
                && !word.contains("://")
                && ext.is_some_and(|ext| !ext.is_empty() && ext.chars().all(char::is_alphanumeric))
        })
        .collect()
}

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

    /// An agent button that names a `slot` (it remakes that part and
    /// changes nothing else) whose prompt asks for changes to files.
    pub(super) fn fenced_prompt(&mut self, attached: &PackRef, at: &Where) {
        let (Some(slot), Some(prompt)) = (attached.param_str("slot"), attached.param_str("prompt"))
        else {
            return;
        };
        let files = named_files(prompt);
        if files.is_empty() {
            return;
        }
        self.push(
            PanelError::new(
                ErrorCode::OutOfScope,
                format!(
                    "this button remakes only its item's {slot} part, but its prompt asks for \
                     changes to {}, which it may not touch",
                    files.join(", ")
                ),
            )
            .expected("no slot, so the item is what the agent works from and the prompt says what changes")
            .actual(format!("slot: {slot}"))
            .note(),
            at.clone(),
        );
    }

    /// A form bound to items of a kind whose fields may be edited, with
    /// none of the packs that edit them: it shows them read-only. Live run
    /// 12's Sound Effects panel bound a field_grid with no ctl.field_edit,
    /// and no panel edited a sound effect.
    pub(super) fn read_only_form(
        &mut self,
        instance: &ComponentInstance,
        kind: Option<&str>,
        at: &Where,
    ) {
        let Some((component, pack)) = instance
            .component
            .as_deref()
            .and_then(|id| FORMS.iter().find(|(form, _)| *form == id))
        else {
            return;
        };
        if instance
            .controllers
            .iter()
            .any(|attached| attached.id == *pack)
        {
            return;
        }
        let Some(kind) = kind.filter(|kind| {
            self.model
                .kind(kind)
                .is_some_and(|info| info.policy.permits(MutationKind::SetField))
        }) else {
            return;
        };
        let fix = format!("add {pack} to its controllers");
        self.push(
            PanelError::new(
                ErrorCode::SchemaViolation,
                format!(
                    "{component} shows its {kind}'s fields read-only: it carries no {pack}, so \
                     the user can't change them here"
                ),
            )
            .expected(format!("controllers: [{pack}]"))
            .suggest([fix])
            .note(),
            at.clone(),
        );
    }

    /// A frames view bound to a bare project file that is an item's part:
    /// the item's part knows its frames (its index), the file alone is one
    /// picture.
    pub(super) fn bare_frames(&mut self, instance: &ComponentInstance, at: &Where) {
        let Some(component) = instance
            .component
            .as_deref()
            .filter(|id| FRAMES_VIEWS.contains(id))
        else {
            return;
        };
        let Some(Source::Item(ItemRef::Key(key))) = instance.bind.as_ref().map(|b| &b.source)
        else {
            return;
        };
        let Some(path) = key
            .strip_prefix(FILE)
            .and_then(|rest| rest.strip_prefix('/'))
        else {
            return;
        };
        let Some((item, slot)) = self.model.file_part(path) else {
            return;
        };
        let fix = format!("bind: {{item: {item}, asset: {slot}}}");
        self.push(
            PanelError::new(
                ErrorCode::BindingUnresolvable,
                format!(
                    "{component} is bound to the bare file {path}, which shows as one frame: it \
                     is {item}'s {slot} part, whose frames the item knows"
                ),
            )
            .expected(fix.clone())
            .actual(format!("bind: {{item: {key}}}"))
            .suggest([fix])
            .note(),
            at.clone(),
        );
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

    /// Two views that show the same thing: the same component, bound the
    /// same way, with the same props. Live run 7's Tileset panel had a
    /// gallery of the tile sets beside a second one, its "strip", bound
    /// and set the same, so the same six cards showed twice.
    pub(super) fn twice_shown(&mut self) {
        let views: Vec<&ComponentInstance> = self
            .spec
            .components
            .iter()
            .filter(|view| view.component.is_some() && view.bind.is_some())
            .collect();
        for (at, view) in views.iter().enumerate() {
            let same = |other: &&&ComponentInstance| {
                other.component == view.component
                    && other.bind == view.bind
                    && other.props == view.props
            };
            let Some(first) = views[..at].iter().find(same) else {
                continue;
            };
            let (slot, first) = (view.slot.as_deref(), first.slot.as_deref());
            let (slot, first) = (slot.unwrap_or_default(), first.unwrap_or_default());
            let component = view.component.as_deref().unwrap_or_default();
            self.push(
                PanelError::new(
                    ErrorCode::PossibleDuplicate,
                    format!(
                        "{slot} shows exactly what {first} shows ({component}, bound and set \
                         the same): the user sees it twice"
                    ),
                )
                .expected(format!(
                    "{slot} showing something {first} doesn't (the selected item's own \
                     pictures: `bind: {{item: $selection, asset: <part>}}`), or no {slot}"
                ))
                .note(),
                self.here().component(slot),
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
