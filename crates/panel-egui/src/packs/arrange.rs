//! `ctl.arrange`: drag to reorder.
//!
//! Dragging a row or tile to a new place writes the new order into the
//! order field the pack names (`field:`, `order` by default), one
//! `SetField` for each item whose place changed, as one batch. On a
//! timeline, dragging a clip writes its new start (the field the view
//! reports). It is off, with its reason, when an item's edit policy
//! refuses the field.

use egui::Ui;
use panel_spec::PackRef;
use panel_spec::slice::{ModelSlice, Mutation, MutationKind, ViewState};
use serde_json::{Value, json};

use crate::pack::{ControllerPack, PackCx, PackOutput};
use crate::packs::reason;
use crate::view::{FieldEdit, Reorder, ViewNeeds, ViewResponse};

/// The field the order is kept in when the pack names none.
pub const ORDER_FIELD: &str = "order";

/// `ctl.arrange`.
pub struct Arrange;

/// The items of `slice`, with why dragging is off if any is refused.
fn refused(slice: &ModelSlice) -> Option<String> {
    let ModelSlice::Collection { items } = slice else {
        return None;
    };
    items
        .iter()
        .find(|item| !item.policy.permits(MutationKind::SetField))
        .map(|item| {
            format!(
                "Cannot reorder: some {} items are {}.",
                item.kind.replace('_', " "),
                item.policy.name()
            )
        })
}

/// The `SetField`s that move `reorder.key` to place `reorder.to` among
/// `keys` (in the order shown), for each item whose place changed.
pub fn moves(keys: &[(String, Option<i64>)], reorder: &Reorder, field: &str) -> Vec<Mutation> {
    let Some(from) = keys.iter().position(|(key, _)| *key == reorder.key) else {
        return Vec::new();
    };
    let mut order: Vec<&(String, Option<i64>)> = keys.iter().collect();
    let moved = order.remove(from);
    order.insert(reorder.to.min(order.len()), moved);
    order
        .into_iter()
        .enumerate()
        .filter(|(place, (_, have))| *have != Some(*place as i64))
        .map(|(place, (key, _))| Mutation::SetField {
            item: key.clone(),
            path: format!("/{field}"),
            value: json!(place),
        })
        .collect()
}

/// The `SetField` that puts an item where it was dragged (a clip to its
/// new start), unless its edit policy refuses.
fn place(slice: &ModelSlice, placed: &FieldEdit) -> PackOutput {
    let policy = match slice {
        ModelSlice::Collection { items } => items
            .iter()
            .find(|item| item.key == placed.item)
            .map(|item| item.policy),
        ModelSlice::Item { item } => Some(item.policy),
        _ => None,
    };
    if !policy.is_some_and(|policy| policy.permits(MutationKind::SetField)) {
        return PackOutput::default();
    }
    PackOutput {
        mutations: vec![Mutation::SetField {
            item: placed.item.clone(),
            path: placed.path.clone(),
            value: placed.value.clone(),
        }],
        ..PackOutput::default()
    }
}

impl ControllerPack for Arrange {
    fn id(&self) -> &'static str {
        "ctl.arrange"
    }

    fn configure(&self, _attached: &PackRef, needs: &mut ViewNeeds) {
        needs.reorder = true;
    }

    fn has_affordances(&self, _cx: &PackCx<'_>, slice: &ModelSlice) -> bool {
        refused(slice).is_some()
    }

    fn affordances(
        &self,
        ui: &mut Ui,
        cx: &PackCx<'_>,
        _state: &mut ViewState,
        slice: &ModelSlice,
    ) -> PackOutput {
        // Only drawn when there is a reason to give.
        for why in refused(slice).into_iter() {
            reason(ui, cx, &why);
        }
        PackOutput::default()
    }

    fn handle_input(
        &self,
        cx: &PackCx<'_>,
        _state: &mut ViewState,
        slice: &ModelSlice,
        response: &ViewResponse,
    ) -> PackOutput {
        if let Some(placed) = &response.placed {
            return place(slice, placed);
        }
        let (ModelSlice::Collection { items }, Some(reorder)) = (slice, &response.reorder) else {
            return PackOutput::default();
        };
        if refused(slice).is_some() {
            return PackOutput::default();
        }
        let field = cx.attached.param_str("field").unwrap_or(ORDER_FIELD);
        let keys: Vec<(String, Option<i64>)> = items
            .iter()
            .map(|item| {
                let have = item.fields.get(field).and_then(Value::as_i64);
                (item.key.clone(), have)
            })
            .collect();
        PackOutput {
            mutations: moves(&keys, reorder, field),
            ..PackOutput::default()
        }
    }
}

#[cfg(test)]
mod tests;
