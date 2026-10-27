//! `ctl.create`: a "New" button (`New brand asset`) for a kind.
//!
//! It emits one `CreateItem` (the store runs its duplicate check) and
//! remembers that the result should be selected into the pack's `select`
//! selection: the host calls [`crate::PanelView::item_created`] once it
//! confirms what was made.

use egui::Ui;
use panel_spec::slice::{ModelSlice, Mutation, MutationKind, ViewState};
use serde_json::Map;

use crate::controls::{self, ButtonStyle};
use crate::fields::humanize;
use crate::pack::{ControllerPack, PackCx, PackOutput, PendingCreate, refusal};
use crate::packs::reason;

/// `ctl.create`.
pub struct Create;

impl ControllerPack for Create {
    fn id(&self) -> &'static str {
        "ctl.create"
    }

    fn has_affordances(&self, _cx: &PackCx<'_>, _slice: &ModelSlice) -> bool {
        true
    }

    fn affordances(
        &self,
        ui: &mut Ui,
        cx: &PackCx<'_>,
        _state: &mut ViewState,
        _slice: &ModelSlice,
    ) -> PackOutput {
        let mut out = PackOutput::default();
        let Some(kind) = cx.attached.param_str("kind") else {
            reason(ui, cx, "This button names no kind");
            return out;
        };
        let label = cx.attached.param_str("label").map_or_else(
            || format!("New {}", humanize(kind).to_lowercase()),
            str::to_owned,
        );
        let refused = refusal(
            cx.host.kind_policy(kind),
            MutationKind::CreateItem,
            &humanize(kind),
        );
        ui.horizontal_wrapped(|ui| {
            let press = controls::button(ui, &label, ButtonStyle::Primary, refused.is_none());
            if let Some(why) = &refused {
                reason(ui, cx, why);
            }
            if press.clicked() && refused.is_none() {
                out.mutations.push(Mutation::CreateItem {
                    kind: kind.to_owned(),
                    id: None,
                    fields: Map::new(),
                });
                out.pending_create = Some(PendingCreate {
                    kind: kind.to_owned(),
                    select: cx.attached.param_str("select").map(str::to_owned),
                });
            }
        });
        out
    }
}

#[cfg(test)]
mod tests;
