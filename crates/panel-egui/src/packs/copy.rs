//! `ctl.copy`: a "Duplicate" button for an item.
//!
//! It emits one `CopyItem` for each item its `item` names (a key, or what
//! a `$selection` holds): into a new item, or onto the one `onto` names.
//! The store does the copying, with no agent run: the fields, the parts'
//! files written again as the copy's own, and the links, as far as the
//! target's kind takes them. A new item is selected into the pack's
//! `select` selection once the host confirms it
//! ([`crate::PanelView::item_created`]); an item copied onto is selected
//! at once.

use egui::Ui;
use panel_spec::slice::{CopyMap, ModelSlice, Mutation, MutationKind, SelectionValue, ViewState};
use serde_json::{Map, Value};

use crate::controls::{self, ButtonStyle};
use crate::fields::humanize;
use crate::pack::{ControllerPack, PackCx, PackOutput, PendingCreate, SelectionWrite, refusal};
use crate::packs::invoke::select_first;
use crate::packs::reason;
use crate::prompt;

/// `ctl.copy`.
pub struct Copy;

/// What the button says with no `label`.
const LABEL: &str = "Duplicate";

/// Why a copy onto an item is off while its selection holds none.
const ONTO_FIRST: &str = "Select the item to copy onto first";

/// The kind of the item `key`.
fn kind_of(key: &str) -> &str {
    key.split_once('/').map_or(key, |(kind, _)| kind)
}

/// The names the param `list` gives, when the pack has it.
fn names(cx: &PackCx<'_>, list: &str) -> Option<Vec<String>> {
    let given = cx.attached.params.get(list)?.as_array()?;
    let names = given.iter().filter_map(Value::as_str);
    Some(names.map(str::to_owned).collect())
}

impl ControllerPack for Copy {
    fn id(&self) -> &'static str {
        "ctl.copy"
    }

    fn has_affordances(&self, _cx: &PackCx<'_>, _slice: &ModelSlice) -> bool {
        true
    }

    fn affordances(
        &self,
        ui: &mut Ui,
        cx: &PackCx<'_>,
        state: &mut ViewState,
        slice: &ModelSlice,
    ) -> PackOutput {
        let mut out = PackOutput::default();
        let label = cx.attached.param_str("label").unwrap_or(LABEL);
        let (items, _) = prompt::subject(cx.attached, cx.binding, state, slice);
        // The item copied onto: none asked for, or what its selection
        // holds now, which may be nothing.
        let onto = cx
            .attached
            .param_str("onto")
            .map(|onto| match onto.strip_prefix('$') {
                Some(name) => state.selected(name).first().cloned(),
                None => Some(onto.to_owned()),
            });
        let kind = cx.attached.param_str("kind");
        let missing = match (items.first(), &onto) {
            (None, _) => Some(select_first(cx)),
            (Some(_), Some(None)) => Some(ONTO_FIRST.to_owned()),
            (Some(_), Some(Some(onto))) => {
                let onto = kind_of(onto);
                let policy = cx.host.kind_policy(onto);
                refusal(policy, MutationKind::CopyItem, &humanize(onto))
            }
            (Some(from), None) => {
                let kind = kind.unwrap_or(kind_of(from));
                let policy = cx.host.kind_policy(kind);
                refusal(policy, MutationKind::CreateItem, &humanize(kind))
            }
        };
        let onto = onto.flatten();
        ui.horizontal_wrapped(|ui| {
            let press = controls::button(ui, label, ButtonStyle::Secondary, missing.is_none());
            if let Some(why) = &missing {
                reason(ui, cx, why);
            }
            if !(press.clicked() && missing.is_none()) {
                return;
            }
            let map = cx.attached.params.get("map").cloned();
            let map: CopyMap = map
                .and_then(|map| serde_json::from_value(map).ok())
                .unwrap_or_default();
            for from in &items {
                out.mutations.push(Mutation::CopyItem {
                    from: from.clone(),
                    onto: onto.clone(),
                    kind: kind.map(str::to_owned),
                    id: None,
                    fields: names(cx, "fields"),
                    parts: names(cx, "parts"),
                    links: names(cx, "links"),
                    map: map.clone(),
                    set: Map::new(),
                });
            }
            let select = cx.attached.param_str("select").map(str::to_owned);
            match (&onto, select) {
                (Some(onto), Some(name)) => out.selection_writes.push(SelectionWrite {
                    name,
                    value: SelectionValue::Items {
                        items: vec![onto.clone()],
                    },
                }),
                (None, select) => {
                    out.pending_create = Some(PendingCreate {
                        kind: kind.unwrap_or(kind_of(&items[0])).to_owned(),
                        select,
                    });
                }
                (Some(_), None) => {}
            }
        });
        out
    }
}

#[cfg(test)]
mod tests;
