//! The panel as a pack sees it at a press ([`Scope`]): its slices beyond
//! the pack's own component, and the host for an item none of them shows.

use std::collections::BTreeMap;
use std::sync::Arc;

use panel_spec::slice::{ModelSlice, SliceItem, ViewState};
use panel_spec::{Binding, ItemRef, Source};
use serde_json::Value;

use super::{Instance, PanelView};
use crate::host::PanelHost;
use crate::pack::Scope;
use crate::prompt::{self, Subject};

/// A [`PanelView`]'s slices, borrowed for one instance's draw.
pub(crate) struct PanelScope<'a> {
    /// Each instance's slice, by instance id.
    pub slices: &'a BTreeMap<String, Arc<ModelSlice>>,
    /// Every item of each kind that feeds a selection by itself.
    pub kind_items: &'a BTreeMap<String, Arc<ModelSlice>>,
    /// The instances, for their slots.
    pub instances: &'a [Arc<Instance>],
    /// The host, for an item no slice shows.
    pub host: &'a dyn PanelHost,
}

/// The item `key` in `slice`, if it shows it.
fn item_in<'a>(slice: &'a ModelSlice, key: &str) -> Option<&'a SliceItem> {
    match slice {
        ModelSlice::Item { item } | ModelSlice::Asset { item, .. } if item.key == key => Some(item),
        ModelSlice::Collection { items } => items.iter().find(|item| item.key == key),
        _ => None,
    }
}

impl Scope for PanelScope<'_> {
    fn item(&self, key: &str) -> Option<SliceItem> {
        let shown = self
            .slices
            .values()
            .chain(self.kind_items.values())
            .find_map(|slice| item_in(slice, key));
        if let Some(item) = shown {
            return Some(item.clone());
        }
        // A fixed key never reads a selection, so no state is needed.
        let binding = Binding::new(Source::Item(ItemRef::Key(key.to_owned())));
        let resolved = self.host.resolve(&binding, &ViewState::default());
        item_in(&resolved, key).cloned()
    }

    fn slot(&self, slot: &str) -> Option<ModelSlice> {
        let instance = self
            .instances
            .iter()
            .find(|instance| !instance.header && instance.slot.as_deref() == Some(slot))?;
        self.slices
            .get(&instance.id)
            .map(|slice| ModelSlice::clone(slice))
    }

    fn slots(&self) -> Vec<String> {
        self.instances
            .iter()
            .filter(|instance| !instance.header)
            .filter_map(|instance| instance.slot.clone())
            .collect()
    }
}

impl PanelView {
    /// The rest of the panel, as a pack sees it at a press.
    pub(crate) fn scope<'a>(&'a self, host: &'a dyn PanelHost) -> PanelScope<'a> {
        PanelScope {
            slices: &self.slices,
            kind_items: &self.kind_items,
            instances: &self.instances,
            host,
        }
    }

    /// The context the agent button `pack` (its index among the instance
    /// `instance`'s controllers) would render its prompt against now, for
    /// a preview or for what a template may name. `None` when there is no
    /// such button.
    pub fn prompt_context(
        &self,
        host: &dyn PanelHost,
        instance: &str,
        pack: usize,
    ) -> Option<Value> {
        let found = self.instances.iter().find(|found| found.id == instance)?;
        let attached = found
            .packs
            .get(pack)
            .filter(|attached| attached.spec.may_invoke)?;
        let slice = self
            .slices
            .get(instance)
            .map_or(ModelSlice::Pending, |slice| ModelSlice::clone(slice));
        let (items, _) =
            prompt::subject(&attached.pack, found.binding.as_ref(), &self.state, &slice);
        let scope = self.scope(host);
        let subject = Subject {
            host,
            scope: &scope,
            decls: &self.spec.selections,
            state: &self.state,
            slice: &slice,
        };
        Some(subject.context(&items))
    }
}
