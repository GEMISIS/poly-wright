//! `ctl.create`: a "New" button (`New brand asset`) for a kind.
//!
//! It emits one `CreateItem` (the store runs its duplicate check), with
//! the kind's defaults and a name of its own ([`starting_fields`]), and
//! remembers that the result should be selected into the pack's `select`
//! selection: the host calls [`crate::PanelView::item_created`] once it
//! confirms what was made.

use egui::Ui;
use panel_spec::schema::start::{Names, start};
use panel_spec::slice::{ModelSlice, Mutation, MutationKind, ViewState};
use serde_json::{Map, Value};

use crate::controls::{self, ButtonStyle};
use crate::fields::humanize;
use crate::pack::{ControllerPack, PackCx, PackOutput, PendingCreate, refusal};
use crate::packs::reason;

/// `ctl.create`.
pub struct Create;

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

/// What a new item of `kind` starts with, by its fields `schema`: what
/// the shared rule gives it ([`panel_spec::schema::start`]): each field's
/// `default`, so a sound starts at its default length, not at its
/// slider's least; each field it must hold, at a value that fits; and,
/// when the kind is named by a `title` or `name` with no default, a name
/// of its own: `Sound effect 2`, the first number no item in `taken` (the
/// kind's items' labels) is called ([`calls`]), or `sound_effect_2` where
/// the name's own rules refuse the first. The worker makes its ordinals
/// its own too, from the items there are. Nothing for a kind whose schema
/// isn't known. Or why no item can start, in a line for the button: the
/// kind then says how one does.
pub fn starting_fields(
    kind: &str,
    schema: Option<&Value>,
    taken: &[String],
) -> Result<Map<String, Value>, String> {
    let Some(schema) = schema else {
        return Ok(Map::new());
    };
    let named = |_: &str, name: &str| taken.iter().any(|label| calls(label, name));
    let names = Names {
        noun: kind,
        always: true,
        taken: &named,
    };
    start(schema, &names).map_err(|error| {
        let field = error.pointer.trim_start_matches('/');
        let what = humanize(kind).to_lowercase();
        format!(
            "A {what} can't be made here: its {field:?} {}",
            error.message
        )
    })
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
        // What it would make, before it is pressed: never an item the
        // kind's own rules refuse. A kind no item can start for says why
        // on the button instead of failing when pressed.
        let started = match refused {
            Some(why) => Err((why, None)),
            None => {
                let schema = cx.host.kind_schema(kind);
                let taken: Vec<String> = cx
                    .host
                    .pickable(kind, &serde_json::Map::new())
                    .iter()
                    .map(|pick| pick.label.clone())
                    .collect();
                // Said to the person in plain words, with the reason in
                // the kind's own terms on hover.
                starting_fields(kind, schema.as_ref(), &taken).map_err(|why| {
                    let what = humanize(kind).to_lowercase();
                    let plain = format!(
                        "A {what} can't be made yet: its setup needs a fix. Ask the Project \
                         Agent to fix this panel."
                    );
                    (plain, Some(why))
                })
            }
        };
        ui.horizontal_wrapped(|ui| {
            let press = controls::button(ui, &label, ButtonStyle::Primary, started.is_ok());
            let fields = match started {
                Ok(fields) => fields,
                Err((why, detail)) => {
                    let said = ui.label(
                        egui::RichText::new(why)
                            .size(cx.theme.caption_size)
                            .color(cx.theme.text_tertiary),
                    );
                    if let Some(detail) = detail {
                        said.on_hover_text(detail);
                    }
                    return;
                }
            };
            if press.clicked() {
                out.mutations.push(Mutation::CreateItem {
                    kind: kind.to_owned(),
                    id: None,
                    fields,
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
