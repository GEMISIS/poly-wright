//! The slices the UI asked for, kept live: each panel's requests by key,
//! with what each resolved slice depends on ([`Subscriptions`]), so a
//! change on the store's bus re-resolves only the slices it touches and
//! pushes them to the UI unasked.
//!
//! A panel keeps at most [`MAX_TRACKED`] slices; the oldest asked for go
//! first (a selection moved away from them, most likely), the UI is told
//! ([`PanelEvent::Untracked`]) so it drops its copies, and they come back
//! when asked for again.
//!
//! Each batch sent says the model's generation it was read at
//! ([`PanelEvent::Slices`]). A resolve that saw the generation move while
//! it read reads again (up to [`RESOLVE_TRIES`] times), so a slice read
//! before a change is never sent as new as the change's own.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::Ordering;

use panel_spec::slice::{ModelSlice, SliceItem, ViewState};
use panel_spec::{Binding, ItemRef, PanelSpec, Source};
use polywright_context::Store;
use polywright_context::bus::Changed;
use polywright_context::query::Subscriptions;
use polywright_context::transforms::Transforms;
use polywright_core::worker::{Event, PanelEvent, SliceRequest};
use serde_json::json;

use super::lock;
use crate::service::Service;

/// What an agent still being designed says it is doing.
pub(crate) const SETTING_UP: &str = "setting up";

/// The most slices one panel keeps live.
pub(crate) const MAX_TRACKED: usize = 64;

/// How many times a resolve reads again when the model changed while it
/// read; the last read is sent whatever happened meanwhile (the change's
/// own push follows it).
pub(crate) const RESOLVE_TRIES: usize = 3;

/// One panel's live slices.
#[derive(Debug, Default)]
pub(crate) struct Tracked {
    /// Each slice's request, by key.
    requests: BTreeMap<String, SliceRequest>,
    /// The keys, oldest asked for first.
    order: VecDeque<String>,
    /// What each depends on.
    subscriptions: Subscriptions,
}

impl Tracked {
    /// Keep `request`, resolved to `slice`, live; the oldest go past
    /// [`MAX_TRACKED`]: their keys.
    fn track(
        &mut self,
        request: SliceRequest,
        slice: &ModelSlice,
        named: &BTreeMap<String, Binding>,
    ) -> Vec<String> {
        let key = request.key.clone();
        self.subscriptions
            .track(&key, &request.binding, slice, named);
        self.order.retain(|known| known != &key);
        self.order.push_back(key.clone());
        self.requests.insert(key, request);
        let excess = self.order.len().saturating_sub(MAX_TRACKED);
        let gone: Vec<String> = self.order.drain(..excess).collect();
        for oldest in &gone {
            self.requests.remove(oldest);
            self.subscriptions.untrack(oldest);
        }
        gone
    }

    /// The keys it keeps.
    pub(crate) fn keys(&self) -> Vec<String> {
        self.order.iter().cloned().collect()
    }

    /// How many it keeps.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.requests.len()
    }
}

/// `binding` resolved in `store` with the selections in `state` and the
/// spec's named bindings, its transform steps run by `transforms`: the
/// slice, or its empty state saying why it could not resolve.
pub(crate) fn resolve(
    (store, transforms): (&Store, &Transforms),
    binding: &Binding,
    state: &ViewState,
    named: &BTreeMap<String, Binding>,
) -> ModelSlice {
    transforms
        .resolve(store, binding, state, named)
        .unwrap_or_else(|error| ModelSlice::Empty {
            hint: error.message,
        })
}

impl Service {
    /// `slice`, resolved for `binding`; for an agent the project has no
    /// item of yet (`agent/<id>`), one that stands in for it while it is
    /// being set up, or says its setup failed and why, so its status badge
    /// says where it stands rather than that there is no such item.
    pub(crate) fn agent_stand_in(&self, binding: &Binding, slice: ModelSlice) -> ModelSlice {
        let (Source::Item(ItemRef::Key(key)), ModelSlice::Empty { .. }) = (&binding.source, &slice)
        else {
            return slice;
        };
        let Some(id) = key.strip_prefix("agent/") else {
            return slice;
        };
        let state = self.state();
        let fields = match (state.starting_agents.get(id), state.failed_agents.get(id)) {
            (Some(agent), _) => json!({"name": agent.name, "status": SETTING_UP}),
            (None, Some((name, why))) => json!({"name": name, "status": "failed", "now": why}),
            (None, None) => return slice,
        };
        let mut item = SliceItem::new("agent", id);
        item.fields = fields.as_object().cloned().unwrap_or_default();
        item.policy = panel_spec::EditPolicy::Locked;
        ModelSlice::Item { item }
    }

    /// The spec's named bindings of the panel `panel`.
    pub(crate) fn named(&self, panel: &str) -> BTreeMap<String, Binding> {
        // A proposal's draft has its own ([`super::drafts`]).
        if let Some(named) = self.draft_named(panel) {
            return named;
        }
        lock(&self.panels.hosted)
            .get(panel)
            .and_then(|hosted| {
                hosted
                    .spec
                    .as_deref()
                    .map(|spec: &PanelSpec| spec.bindings.clone())
            })
            .unwrap_or_default()
    }

    /// Resolve `requests` of the panel `panel`, keep them live, and send
    /// the slices with the generation they were read at; tell the UI of
    /// those no longer kept live.
    pub(crate) fn resolve_slices(&self, panel: &str, requests: Vec<SliceRequest>) {
        let named = self.named(panel);
        let generation = &self.panels.generation;
        let mut gone = Vec::new();
        for tries in 1..=RESOLVE_TRIES {
            let read_at = generation.load(Ordering::SeqCst);
            let mut slices = Vec::new();
            for request in &requests {
                let at = (self.model(), self.transforms());
                let slice = resolve(at, &request.binding, &request.state, &named);
                let slice = self.agent_stand_in(&request.binding, slice);
                let slice = self.draft_placeholder(panel, &request.binding, slice);
                let slice = self.with_starts(slice);
                let slice = self.with_holds(slice);
                gone.extend(
                    lock(&self.panels.tracked)
                        .entry(panel.to_owned())
                        .or_default()
                        .track(request.clone(), &slice, &named),
                );
                slices.push((request.key.clone(), slice));
            }
            #[cfg(test)]
            if let Some(meanwhile) = lock(&self.panels.resolving).as_ref() {
                meanwhile();
            }
            // Tracked before this look: a change after it pushes them again.
            if tries == RESOLVE_TRIES || generation.load(Ordering::SeqCst) == read_at {
                self.emit(Event::Panel(PanelEvent::Slices {
                    panel: panel.to_owned(),
                    slices,
                    generation: read_at,
                }));
                break;
            }
        }
        self.untracked(panel, gone);
    }

    /// Tell the UI that the panel `panel`'s slices `keys` are no longer
    /// kept live, when there are any.
    pub(crate) fn untracked(&self, panel: &str, keys: Vec<String>) {
        if !keys.is_empty() {
            self.emit(Event::Panel(PanelEvent::Untracked {
                panel: panel.to_owned(),
                keys,
            }));
        }
    }

    /// Resolve again every live slice `changed` touches, and send them.
    pub(crate) fn refresh_slices(&self, changed: &Changed) {
        let touched: Vec<(String, Vec<SliceRequest>)> = lock(&self.panels.tracked)
            .iter()
            .map(|(panel, tracked)| {
                let requests = tracked
                    .subscriptions
                    .affected(changed)
                    .into_iter()
                    .filter_map(|key| tracked.requests.get(&key).cloned())
                    .collect();
                (panel.clone(), requests)
            })
            .filter(|(_, requests): &(String, Vec<SliceRequest>)| !requests.is_empty())
            .collect();
        for (panel, requests) in touched {
            self.resolve_slices(&panel, requests);
        }
    }
}

#[cfg(test)]
mod tests {
    use panel_spec::{ItemRef, Source};

    use super::*;

    #[test]
    fn a_panel_keeps_its_newest_slices_live() {
        let mut tracked = Tracked::default();
        let named = BTreeMap::new();
        let slice = ModelSlice::Pending;
        for n in 0..MAX_TRACKED + 3 {
            let binding = Binding::new(Source::Item(ItemRef::parse(&format!("note/{n}"))));
            let request = SliceRequest {
                key: format!("k{n}"),
                binding,
                state: ViewState::default(),
            };
            tracked.track(request.clone(), &slice, &named);
            // Asked again, it moves to the back, not twice.
            tracked.track(request, &slice, &named);
        }
        assert_eq!(tracked.len(), MAX_TRACKED);
        assert!(!tracked.requests.contains_key("k0"));
        assert!(
            tracked
                .requests
                .contains_key(&format!("k{}", MAX_TRACKED + 2))
        );
    }
}
