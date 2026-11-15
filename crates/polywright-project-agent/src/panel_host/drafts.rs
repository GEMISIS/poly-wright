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
//! proposal says is made first is not there yet, and says so
//! ([`Service::draft_placeholder`]).

use std::collections::BTreeMap;

use panel_spec::slice::ModelSlice;
use panel_spec::{Binding, ItemRef, Source};
use polywright_core::panel_proposal::{NeedFirst, PanelProposal, proposal_of_draft};
use polywright_core::worker::PanelCommand;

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

impl Service {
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

    /// `slice`, resolved for `binding` of the panel `panel`: for a draft
    /// that binds what its proposal says is made first, which resolved to
    /// nothing, one that says it is added when the panel is built, in
    /// place of "there is no kind".
    pub(crate) fn draft_placeholder(
        &self,
        panel: &str,
        binding: &Binding,
        slice: ModelSlice,
    ) -> ModelSlice {
        let ModelSlice::Empty { .. } = &slice else {
            return slice;
        };
        let brief = self
            .proposal_drafted(panel)
            .and_then(|proposal| proposal.brief);
        match brief.is_some_and(|brief| needed(binding, &brief.needs_first)) {
            true => ModelSlice::Empty {
                hint: ADDED_WHEN_BUILT.to_owned(),
            },
            false => slice,
        }
    }
}

#[cfg(test)]
mod tests;
