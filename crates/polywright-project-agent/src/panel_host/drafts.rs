//! A proposal's draft, as the panel host serves it
//! ([`polywright_core::panel_proposal`]).
//!
//! A draft is drawn in its proposal's window as a panel is, with the
//! project's real items, under an id no panel can have
//! ([`polywright_core::panel_proposal::draft_panel`]). The host resolves
//! its bindings and loads its pictures as it does a panel's, and does
//! nothing else for it: a draft is only looked at, so a request under its
//! id that would change the project or start work is dropped here
//! ([`acting`]), whatever the window sent. What a draft binds that the
//! proposal says is made first is not there yet: an item the proposal
//! sketches is shown with the values it will be made with, and anything
//! else says it is added when the panel is built
//! ([`Service::draft_placeholder`]).

use std::collections::BTreeMap;

use panel_spec::slice::{ModelSlice, SliceItem, ViewState};
use panel_spec::{Binding, EditPolicy, ItemRef, Source};
use polywright_core::panel_proposal::{NeedFirst, PanelProposal, proposal_of_draft};
use polywright_core::worker::{PanelCommand, SliceRequest};

use crate::service::Service;

/// What a draft says where it binds something the proposal makes first.
pub(crate) const ADDED_WHEN_BUILT: &str = "Not there yet: it is added when the panel is built";

/// The panel `command` would act for, when it changes the project or
/// starts work there: `None` for one that only reads (resolving, loading
/// a picture or a sound) and for one that names no panel.
pub(crate) fn acting(command: &PanelCommand) -> Option<&str> {
    match command {
        PanelCommand::Refresh { panel, .. }
        | PanelCommand::Submit { panel, .. }
        | PanelCommand::Invoke { panel, .. }
        | PanelCommand::Run { panel, .. }
        | PanelCommand::Stop { panel, .. }
        | PanelCommand::AskFix { panel, .. }
        | PanelCommand::EditPrompt { panel, .. }
        | PanelCommand::Recompile { panel }
        | PanelCommand::SaveViewState { panel, .. }
        | PanelCommand::Preview { panel, .. } => Some(panel),
        _ => None,
    }
}

/// Whether `command` is one a draft's window may not send: it would act
/// for a draft, which is only looked at.
pub(crate) fn refused_for_draft(command: &PanelCommand) -> bool {
    acting(command).is_some_and(|panel| proposal_of_draft(panel).is_some())
}

/// Whether `binding` is to something `needs` make: a kind one of them
/// adds, or an item one of them makes.
fn needed(binding: &Binding, needs: &[NeedFirst]) -> bool {
    let kinds = |kind: &str| {
        needs
            .iter()
            .any(|need| matches!(need, NeedFirst::Kind { id, .. } if id == kind))
    };
    let items = |key: &str| {
        needs.iter().any(|need| match need {
            NeedFirst::Items { kind, items, .. } => items
                .iter()
                .any(|item| format!("{kind}/{}", item.id) == key),
            NeedFirst::Command { id, .. } => crate::proposals::command_key(id) == key,
            _ => false,
        })
    };
    match &binding.source {
        Source::Items { kind, .. } => kinds(kind),
        Source::Item(ItemRef::Key(key)) => {
            items(key) || key.split_once('/').is_some_and(|(kind, _)| kinds(kind))
        }
        _ => false,
    }
}

/// The key `item` names with the selections in `state`: its own, or the
/// first the selection it reads holds.
fn named_key(item: &ItemRef, state: &ViewState) -> Option<String> {
    match item {
        ItemRef::Key(key) => Some(key.clone()),
        ItemRef::Selection(name)
        | ItemRef::Linked {
            selection: name, ..
        } => state.selections.get(name)?.keys().first().cloned(),
    }
}

impl Service {
    /// The items `needs` sketch, as a draft shows them: each with its name
    /// and the values and links it will be made with, and not to be
    /// edited.
    fn sketched_items(&self, needs: &[NeedFirst]) -> Vec<SliceItem> {
        let sketched = needs.iter().filter_map(|need| match need {
            NeedFirst::Items { kind, items, .. } => Some((kind, items)),
            _ => None,
        });
        // A kind the proposal sketches is not kept yet: its name goes in
        // the field every sketched kind has.
        let named = |kind: &str, name: &str| {
            let fields = self.named_fields(kind, name);
            let sketch = needs.iter().find_map(|need| match need {
                NeedFirst::Kind { id, fields, .. } if id == kind => Some(fields),
                _ => None,
            });
            match sketch {
                Some(sketch) => {
                    let names = crate::proposals::NAMES;
                    let field = names
                        .into_iter()
                        .find(|field| sketch.iter().any(|known| known.name == *field))
                        .unwrap_or(names[0]);
                    serde_json::Map::from_iter([(field.to_owned(), name.into())])
                }
                None => fields,
            }
        };
        sketched
            .flat_map(|(kind, items)| {
                items.iter().map(|sketch| {
                    let mut item = SliceItem::new(kind, &sketch.id);
                    item.fields = named(kind, &sketch.name);
                    item.fields.extend(sketch.fields.clone());
                    for links in crate::proposals::linked(sketch) {
                        item.refs.insert(links.name, links.items);
                    }
                    item.policy = EditPolicy::Locked;
                    item
                })
            })
            .collect()
    }

    /// What the draft shows for `binding`, which resolved to `slice` in
    /// the project, from the items its proposal sketches: `None` when it
    /// binds none of them.
    fn sketched_slice(
        &self,
        needs: &[NeedFirst],
        request: &SliceRequest,
        slice: &ModelSlice,
    ) -> Option<ModelSlice> {
        let binding = &request.binding;
        if binding.asset.is_some() || !binding.transform.is_empty() {
            return None;
        }
        let sketched = self.sketched_items(needs);
        let found = |key: &str| sketched.iter().find(|item| item.key == key).cloned();
        // The item named, or, for what the picked item links to, the first
        // it links to, when that is sketched too.
        let one = |item: &ItemRef| {
            let named = found(&named_key(item, &request.state)?)?;
            match item.link() {
                Some(link) => {
                    let to = named.refs.get(link).and_then(|to| to.first());
                    to.and_then(|key| found(key))
                }
                None => Some(named),
            }
        };
        match (&binding.source, slice) {
            (Source::Items { kind, filter }, _) if filter.is_empty() => {
                let more: Vec<SliceItem> = sketched
                    .iter()
                    .filter(|item| &item.kind == kind)
                    .cloned()
                    .collect();
                let mut items = match slice {
                    ModelSlice::Collection { items } => items.clone(),
                    _ => Vec::new(),
                };
                items.extend(more.iter().cloned());
                (!more.is_empty()).then_some(ModelSlice::Collection { items })
            }
            (Source::Item(item), ModelSlice::Empty { .. }) => {
                one(item).map(|item| ModelSlice::Item { item })
            }
            (Source::Linked { from, link }, ModelSlice::Empty { .. }) => {
                let to = one(from)?.refs.remove(link).unwrap_or_default();
                let items = sketched
                    .iter()
                    .filter(|item| to.contains(&item.key))
                    .cloned()
                    .collect();
                Some(ModelSlice::Collection { items })
            }
            _ => None,
        }
    }

    /// The proposal whose draft the panel id `panel` names, when it names
    /// one the project keeps.
    pub(crate) fn proposal_drafted(&self, panel: &str) -> Option<PanelProposal> {
        self.panels.proposals.get(&proposal_of_draft(panel)?)
    }

    /// The named bindings of the draft `panel` names, as its spec last
    /// checked has them; `None` when `panel` is no draft's id.
    pub(crate) fn draft_named(&self, panel: &str) -> Option<BTreeMap<String, Binding>> {
        let proposal = proposal_of_draft(panel)?;
        let text = self.panels.proposals.draft_text(&proposal);
        let spec = text.and_then(|text| panel_spec::yaml::parse_panel(&text).ok());
        Some(spec.map(|spec| spec.bindings).unwrap_or_default())
    }

    /// `slice`, resolved for `request` of the panel `panel`: for a draft
    /// that binds what its proposal says is made first, the items the
    /// proposal sketches, with their values
    /// ([`Service::sketched_slice`]); and for anything else of it that
    /// resolved to nothing, a slice that says it is added when the panel
    /// is built, in place of "there is no kind".
    pub(crate) fn draft_placeholder(
        &self,
        panel: &str,
        request: &SliceRequest,
        slice: ModelSlice,
    ) -> ModelSlice {
        let brief = self
            .proposal_drafted(panel)
            .and_then(|proposal| proposal.brief);
        let Some(brief) = brief else {
            return slice;
        };
        if let Some(shown) = self.sketched_slice(&brief.needs_first, request, &slice) {
            return shown;
        }
        match (&slice, needed(&request.binding, &brief.needs_first)) {
            (ModelSlice::Empty { .. }, true) => ModelSlice::Empty {
                hint: ADDED_WHEN_BUILT.to_owned(),
            },
            _ => slice,
        }
    }
}

#[cfg(test)]
mod tests;
