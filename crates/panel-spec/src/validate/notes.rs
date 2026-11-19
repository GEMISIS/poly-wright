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
//! - A selection a list picks into that nothing shows or works on
//!   ([`Check::unshown_picks`]).

use std::collections::BTreeMap;

use super::Check;
use crate::binding::{ItemRef, Source};
use crate::error::{ErrorCode, PanelError, Where};
use crate::open::FILE;
use crate::scope::{HeaderScope, header_scopes};
use crate::slice::MutationKind;
use crate::spec::{Cardinality, ComponentInstance, PackRef};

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
        let tree = self.presets.expand_layout(&self.spec.layout).ok();
        let scopes = header_scopes(self.spec, tree.as_ref());
        let mut labels: BTreeMap<&str, Vec<&HeaderScope>> = BTreeMap::new();
        for (entry, scope) in self.spec.header.iter().zip(&scopes) {
            for pack in &entry.controllers {
                if let Some(label) = pack.param_str("label") {
                    labels.entry(label).or_default().push(scope);
                }
            }
        }
        let mut found = Vec::new();
        for (label, shown) in labels {
            let count = shown
                .iter()
                .enumerate()
                .filter(|(at, one)| {
                    shown
                        .iter()
                        .enumerate()
                        .any(|(other, them)| other != *at && one.shows_with(them))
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

    /// What is checked of the panel's picks: one nothing shows
    /// ([`Check::unshown_picks`]), and a create button's `link`
    /// ([`Check::create_links`]).
    pub(super) fn picks(&mut self, written: bool) {
        self.unshown_picks(written);
        self.create_links();
    }

    /// A create button's own `links`, each `link: $selection`: a link of
    /// the kind `makes` it makes, to the kind of a declared selection of
    /// one item. Anything else makes an item that points at nothing.
    fn create_points(&mut self, pack: &PackRef, makes: &str, at: &Where) {
        let links = self.model.kind(makes).map(|info| info.links);
        let links = links.unwrap_or_default();
        for (link, text) in pack.param_map("links") {
            let Some(target) = links.get(link) else {
                let names: Vec<String> = links.keys().cloned().collect();
                let problem = PanelError::new(
                    ErrorCode::BindingUnresolvable,
                    format!(
                        "links: {makes} has no link {link:?}, so the {makes} this button makes \
                         would point at nothing"
                    ),
                )
                .expected(format!("one of its links: {}", names.join(", ")))
                .suggest(crate::suggest::near_owned(link, &names));
                self.push(problem, at.clone());
                continue;
            };
            let picked = match ItemRef::parse(text) {
                ItemRef::Selection(name) => self.spec.selections.get(&name),
                _ => None,
            };
            let held = picked.filter(|decl| decl.cardinality == Cardinality::One);
            let Some(held) = held.and_then(|decl| decl.kind.as_deref()) else {
                let problem = PanelError::new(
                    ErrorCode::UnknownSelection,
                    format!("links: {link}: {text:?} names no selection of one item of a kind"),
                )
                .expected("$selection, as the list it sits on is bound");
                self.push(problem, at.clone());
                continue;
            };
            if target
                .target
                .as_deref()
                .is_some_and(|wanted| wanted != held)
            {
                let wanted = target.target.clone().unwrap_or_default();
                let problem = PanelError::new(
                    ErrorCode::ShapeMismatch,
                    format!(
                        "links: {makes}'s link {link:?} points at a {wanted}, and {text} is a \
                         {held}"
                    ),
                )
                .expected(format!("a selection of kind {wanted}"))
                .actual(held.to_owned());
                self.push(problem, at.clone());
            }
        }
    }

    /// A create button's `link`: `$selection.link` of a declared selection
    /// whose kind has that link, pointing at the kind the button makes.
    /// Anything else makes an item the picked one never shows. Its own
    /// `links` are [`Check::create_points`]'s.
    fn create_links(&mut self) {
        let spec = self.spec;
        for (label, instance) in spec.instances() {
            let creates = instance
                .controllers
                .iter()
                .filter(|pack| pack.id == "ctl.create");
            for pack in creates {
                let Some(makes) = pack.param_str("kind") else {
                    continue;
                };
                let at = self.here().component(&label).pack(&pack.id);
                self.create_points(pack, makes, &at);
                let Some(text) = pack.param_str("link") else {
                    continue;
                };
                let ItemRef::Linked { selection, link } = ItemRef::parse(text) else {
                    let problem = PanelError::new(
                        ErrorCode::UnknownSelection,
                        format!("link: {text:?} names no link of a picked item"),
                    )
                    .expected("$selection.link, as the part it sits on is bound");
                    self.push(problem, at);
                    continue;
                };
                let from = spec
                    .selections
                    .get(&selection)
                    .and_then(|decl| decl.kind.clone());
                let links = from.as_deref().and_then(|kind| self.model.kind(kind));
                let links = links.map(|info| info.links).unwrap_or_default();
                let target = links.get(&link).map(|to| to.target.as_deref());
                if target == Some(Some(makes)) {
                    continue;
                }
                let from = from.unwrap_or_else(|| format!("${selection}"));
                let names: Vec<String> = links.keys().cloned().collect();
                let problem = PanelError::new(
                    ErrorCode::BindingUnresolvable,
                    format!(
                        "link: {from} has no link {link:?} to a {makes}, so the {makes} this \
                         button makes would be linked from nothing"
                    ),
                )
                .expected(format!("one of its links: {}", names.join(", ")))
                .suggest(crate::suggest::near_owned(&link, &names));
                self.push(problem, at);
            }
        }
    }

    /// A selection a person can pick (a pack writes `into:` it) that
    /// nothing on the panel reads: no part is bound to it, no button
    /// works on it. Picking in its list changes nothing they can see. The
    /// first proposal built for a real project had a list of levels beside
    /// its list of systems, picking into a selection no part showed. An
    /// error while the panel is `written`, when its writer can still bind
    /// the pick or take the list out; a note on a panel that is saved,
    /// which is never refused for it.
    pub(super) fn unshown_picks(&mut self, written: bool) {
        let reads = |text: &str, name: &str| ItemRef::parse(text).selection() == Some(name);
        let read_by = |instance: &ComponentInstance, name: &str| {
            let bound = instance
                .bind
                .iter()
                .chain(self.spec.bindings.values())
                .any(|binding| binding.selections().contains(&name));
            let mut params = instance
                .controllers
                .iter()
                .flat_map(|pack| pack.param_texts());
            bound || params.any(|text| reads(text, name))
        };
        let instances = self.spec.instances();
        let unshown: Vec<(String, String)> = self
            .spec
            .selections
            .iter()
            .filter(|(name, decl)| decl.of.is_none() && self.picked(name))
            .filter(|(name, _)| !instances.iter().any(|(_, part)| read_by(part, name)))
            .map(|(name, decl)| (name.clone(), decl.kind.clone().unwrap_or_default()))
            .collect();
        for (name, kind) in unshown {
            let at = self.here().binding(format!("selections.{name}"));
            let problem = PanelError::new(
                ErrorCode::UnknownSelection,
                format!(
                    "a person can pick the {name} selection, and nothing on this panel \
                         shows or works on what they picked: no part is bound to ${name} and \
                         no button names it"
                ),
            )
            .expected(format!(
                "a part that shows the picked {kind}: bind: {{ item: ${name} }}"
            ))
            .suggest([format!(
                "bind the part that should follow it to ${name} (or ${name}.<link> for \
                     what it links to), or take out the list that picks it and the selection"
            )]);
            let problem = match written {
                true => problem,
                false => problem.note(),
            };
            self.push(problem, at);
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
}

#[cfg(test)]
mod tests;
