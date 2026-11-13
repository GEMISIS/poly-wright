//! `ctl.create`: a "New" button (`New brand asset`) for a kind.
//!
//! It emits one `CreateItem` (the store runs its duplicate check), with
//! the kind's defaults and a name of its own ([`starting_fields`]), and
//! remembers that the result should be selected into the pack's `select`
//! selection: the host calls [`crate::PanelView::item_created`] once it
//! confirms what was made.

use egui::Ui;
use panel_spec::slice::{ModelSlice, Mutation, MutationKind, ViewState};
use serde_json::{Map, Value};

use crate::controls::{self, ButtonStyle};
use crate::fields::humanize;
use crate::pack::{ControllerPack, PackCx, PackOutput, PendingCreate, refusal};
use crate::packs::reason;

/// `ctl.create`.
pub struct Create;

/// The fields that name an item, in the order a new one is named by.
pub const NAME_FIELDS: [&str; 2] = ["title", "name"];

/// Whether an item called `label` takes the name `name`: it is called it,
/// or it and more after a mark that is no letter or digit (`Level 1:
/// Pondside Hop` takes `Level 1`; `Level 10` doesn't), ignoring case.
fn calls(label: &str, name: &str) -> bool {
    let label = label.to_lowercase();
    label
        .strip_prefix(&name.to_lowercase())
        .is_some_and(|rest| {
            rest.chars()
                .next()
                .is_none_or(|next| !next.is_alphanumeric())
        })
}

/// What a new item of `kind` starts with, by its fields `schema`: each
/// field's `default`, so a sound starts at its default length, not at its
/// slider's least; and, when the kind is named by a `title` or `name`
/// with no default, a name of its own: `Sound effect 2`, the first number
/// no item in `taken` (the kind's items' labels) is called ([`calls`]).
/// The worker makes its ordinals its own too, from the items there are.
/// Nothing for a kind whose schema isn't known.
pub fn starting_fields(kind: &str, schema: Option<&Value>, taken: &[String]) -> Map<String, Value> {
    let mut fields = Map::new();
    let properties = schema
        .and_then(|schema| schema.get("properties"))
        .and_then(Value::as_object);
    let Some(properties) = properties else {
        return fields;
    };
    for (name, property) in properties {
        if let Some(default) = property.get("default") {
            fields.insert(name.clone(), default.clone());
        }
    }
    let named = NAME_FIELDS
        .iter()
        .find(|field| properties.contains_key(**field));
    if let Some(field) = named.filter(|field| !fields.contains_key(**field)) {
        let base = humanize(kind);
        let name = (1..)
            .map(|n| format!("{base} {n}"))
            .find(|name| !taken.iter().any(|label| calls(label, name)))
            .unwrap_or(base);
        fields.insert((*field).to_owned(), Value::from(name));
    }
    fields
}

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
                let schema = cx.host.kind_schema(kind);
                let taken: Vec<String> = cx
                    .host
                    .pickable(kind, &serde_json::Map::new())
                    .iter()
                    .map(|pick| pick.label.clone())
                    .collect();
                out.mutations.push(Mutation::CreateItem {
                    kind: kind.to_owned(),
                    id: None,
                    fields: starting_fields(kind, schema.as_ref(), &taken),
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
