//! `ctl.copy`: a "Duplicate" button for an item, or with `rows: true` on
//! a list, Duplicate in each row's own menu.
//!
//! It emits one `CopyItem` for each item its `item` names (a key, or what
//! a `$selection` holds): into a new item, or onto the one `onto` names.
//! The store does the copying, with no agent run: the fields, the parts'
//! files written again as the copy's own, and the links, as far as the
//! target's kind takes them. A new item is selected into the pack's
//! `select` selection once the host confirms it
//! ([`crate::PanelView::item_created`]); an item copied onto is selected
//! at once.
//!
//! On a list's rows it draws no button: it asks the view for a menu on
//! each row ([`ViewNeeds::duplicate`]) and copies the item whose menu was
//! used ([`ViewResponse::duplicate`]) into a new one, selected the same
//! way. A kind that takes no new items says so in the panel's banner,
//! where a button would be off with the reason beside it.

use egui::Ui;
use panel_spec::catalog::COPY_ROWS;
use panel_spec::slice::{CopyMap, ModelSlice, Mutation, MutationKind, SelectionValue, ViewState};
use panel_spec::{ErrorCode, PackRef, PanelError, Where};
use serde_json::{Map, Value};

use crate::controls::{self, ButtonStyle};
use crate::fields::humanize;
use crate::pack::{ControllerPack, PackCx, PackOutput, PendingCreate, SelectionWrite, refusal};
use crate::packs::invoke::select_first;
use crate::packs::reason;
use crate::prompt;
use crate::view::{ViewNeeds, ViewResponse};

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

/// Whether `attached` offers Duplicate in each row's menu, in place of a
/// button.
fn in_rows(attached: &PackRef) -> bool {
    attached.params.get(COPY_ROWS) == Some(&Value::Bool(true))
}

/// The copy of `from` the pack of `cx` makes: onto `onto`, else into a
/// new item, carrying what its params say.
fn copy_of(cx: &PackCx<'_>, from: &str, onto: Option<&String>) -> Mutation {
    let map = cx.attached.params.get("map").cloned();
    let map: CopyMap = map
        .and_then(|map| serde_json::from_value(map).ok())
        .unwrap_or_default();
    Mutation::CopyItem {
        from: from.to_owned(),
        onto: onto.cloned(),
        kind: cx.attached.param_str("kind").map(str::to_owned),
        id: None,
        fields: names(cx, "fields"),
        parts: names(cx, "parts"),
        links: names(cx, "links"),
        map,
        set: Map::new(),
    }
}

impl ControllerPack for Copy {
    fn id(&self) -> &'static str {
        "ctl.copy"
    }

    fn configure(&self, attached: &PackRef, needs: &mut ViewNeeds) {
        needs.duplicate |= in_rows(attached);
    }

    fn has_affordances(&self, cx: &PackCx<'_>, _slice: &ModelSlice) -> bool {
        !in_rows(cx.attached)
    }

    fn handle_input(
        &self,
        cx: &PackCx<'_>,
        _state: &mut ViewState,
        _slice: &ModelSlice,
        response: &ViewResponse,
    ) -> PackOutput {
        let mut out = PackOutput::default();
        let asked = response.duplicate.as_ref().filter(|_| in_rows(cx.attached));
        let Some(from) = asked else {
            return out;
        };
        let kind = cx.attached.param_str("kind").unwrap_or(kind_of(from));
        let policy = cx.host.kind_policy(kind);
        if let Some(why) = refusal(policy, MutationKind::CreateItem, &humanize(kind)) {
            let at = Where::new().component(cx.instance).pack(self.id());
            let error = PanelError::new(ErrorCode::MutationNotPermitted, why)
                .at(at)
                .expected("a kind that takes new items");
            out.errors.push(error);
            return out;
        }
        out.mutations.push(copy_of(cx, from, None));
        out.pending_create = Some(PendingCreate {
            kind: kind.to_owned(),
            select: cx.attached.param_str("select").map(str::to_owned),
        });
        out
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
            for from in &items {
                out.mutations.push(copy_of(cx, from, onto.as_ref()));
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
