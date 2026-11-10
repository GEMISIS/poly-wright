//! What a dispatch is told when its part's spec can't be planned, in a
//! person's words: which of the item's fields to fill and where, or that
//! the kind's own spec must change; the agent's detail (each pointer, what
//! was expected and what was found) stays behind it.
//!
//! Live run 2026-11-10's press came back as a raw `MutationNotPermitted`
//! reading "at /tiles: expected its tiles, found nothing". A refusal that
//! remains reads as what to do ([`refusal`]); on a panel, it names the
//! component that edits the field and the button to press again
//! ([`Service::press_refusal`]), with the contract's detail as what was
//! expected and found.

use panel_spec::contract::ContractError;
use panel_spec::{ErrorCode, PanelError, PanelSpec, Where};
use polywright_core::item::ItemRecord;
use polywright_core::kind::{KindCatalog, KindDef, PartSlot, spec_field};
use polywright_core::worker::{InvokeAsk, split_details, with_details};
use serde_json::{Map, Value};

use super::graph::words;
use super::{Refused, SpecGap, item_level, spec_problem};
use crate::service::Service;

/// The pack a panel edits an item's fields with.
const FIELD_EDIT: &str = "ctl.field_edit";

/// The pack of an agent button.
const INVOKE: &str = "ctl.invoke";

/// The item's fields a refused part needs filled or fixed, as the panel
/// host names them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Unfilled {
    /// What to do: "Fill" fields the item lacks, "Fix" ones it gives wrong.
    pub(crate) verb: &'static str,
    /// The kind, as people call it: "tile set".
    pub(crate) kind: String,
    /// The fields.
    pub(crate) fields: Vec<String>,
    /// What the contract found wrong.
    pub(crate) errors: Vec<ContractError>,
}

/// What the item must do about `errors` in `slot`'s spec, of the kind
/// `def`, `fields` its own ([`item_level`]): the fields, and whether it
/// fills or fixes them; `None` when the kind's own spec is at fault.
pub(crate) fn unfilled(
    def: &KindDef,
    slot: &PartSlot,
    fields: &Map<String, Value>,
    errors: &[ContractError],
) -> Option<Unfilled> {
    let (params, lacking) = item_level(def, slot, fields, errors)?;
    Some(Unfilled {
        verb: if lacking { "Fill" } else { "Fix" },
        kind: def.name.to_lowercase(),
        fields: params
            .iter()
            .map(|param| spec_field(def, &slot.name, param))
            .collect(),
        errors: errors.to_vec(),
    })
}

/// The refusal of a dispatch whose part `gap` names can't be planned, on
/// `catalog`'s kinds, `target` its item's record: what to do in a
/// sentence, with the agent's detail behind Details; and the fields to
/// fill or fix, when that is what it asks. An item with no record, and a
/// kind or part the project's kinds no longer have, are each said as
/// what they are.
pub(crate) fn refusal(
    catalog: &KindCatalog,
    gap: &SpecGap,
    target: Option<&ItemRecord>,
) -> Refused {
    let kind = gap.item.kind.as_str();
    let (item, slot) = (&gap.item, &gap.slot);
    let found = (target, catalog.get(kind), catalog.slot(kind, slot));
    let (plain, fill) = match found {
        (None, _, _) => (
            format!(
                "{item} has no record yet, so its {slot} can't be made: save the item first, \
                 then ask again."
            ),
            None,
        ),
        (Some(_), None, _) => (
            format!(
                "The project's kinds have no {kind} kind any more, so {item}'s {slot} can't be \
                 made: ask the Project Agent to bring the kind back."
            ),
            None,
        ),
        (Some(_), Some(def), None) => (
            format!(
                "The {} kind has no {slot} part any more, so {item}'s {slot} can't be made: \
                 ask for one of its parts.",
                def.name.to_lowercase()
            ),
            None,
        ),
        (Some(record), Some(def), Some(part)) => {
            match unfilled(def, part, &record.fields, &gap.errors) {
                Some(fill) => {
                    let plain = format!(
                        "{} the {}'s {} on {item}, then ask again: its {slot} can't be made until \
                     they hold to its spec.",
                        fill.verb,
                        fill.kind,
                        words(&fill.fields)
                    );
                    (plain, Some(fill))
                }
                None => {
                    let named = def.name.to_lowercase();
                    let plain = format!(
                        "The {named} kind's own {slot} spec has a problem, so no {named}'s {slot} \
                     can be made until the kind is fixed: ask the Project Agent to fix the kind."
                    );
                    (plain, None)
                }
            }
        }
    };
    Refused {
        said: with_details(&plain, &spec_problem(slot, &gap.errors)),
        unfilled: fill,
    }
}

/// Whether the component `pack`s belong to edits every one of `fields`:
/// it has the field editor, editing every field or each of these.
fn edits(controllers: &[panel_spec::PackRef], fields: &[String]) -> bool {
    controllers.iter().any(|pack| {
        let named: Vec<&str> = pack
            .params
            .get("fields")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let missing = fields
            .iter()
            .filter(|field| !named.contains(&field.as_str()))
            .count();
        (pack.id == FIELD_EDIT) & (named.is_empty() | (missing == 0))
    })
}

/// The component of `spec` that edits `fields`, by its layout slot.
fn editor(spec: &PanelSpec, fields: &[String]) -> Option<String> {
    spec.components
        .iter()
        .find(|component| edits(&component.controllers, fields))
        .map(|component| component.slot.clone().unwrap_or_default())
}

/// The label of `spec`'s button that `ask` pressed: its agent's, on its
/// slot.
fn label(spec: &PanelSpec, ask: &InvokeAsk) -> Option<String> {
    let mine = (INVOKE, Some(ask.agent.as_str()), ask.slot.as_deref());
    spec.header
        .iter()
        .chain(&spec.components)
        .flat_map(|component| &component.controllers)
        .find(|pack| {
            (
                pack.id.as_str(),
                pack.param_str("agent"),
                pack.param_str("slot"),
            ) == mine
        })
        .and_then(|pack| pack.param_str("label"))
        .map(str::to_owned)
}

impl Service {
    /// What the press of `ask` on the panel `panel` is refused with,
    /// `refused` the dispatch's refusal: its sentence, the detail behind it
    /// as what was found. A part whose spec the item hasn't completed names the
    /// fields to fill, where on the panel they are edited, and the button
    /// to press again ("Fill the tile set's tiles (in the fields below),
    /// then press Draw sheet again."), with the contract's detail as what
    /// was expected and found.
    pub(crate) fn press_refusal(
        &self,
        panel: &str,
        ask: &InvokeAsk,
        refused: &Refused,
    ) -> PanelError {
        let (plain, details) = split_details(&refused.said);
        let at = Where::new().panel(panel);
        let detail = details.unwrap_or_default();
        let Some(unfilled) = &refused.unfilled else {
            let refused = PanelError::new(ErrorCode::MutationNotPermitted, plain).at(at);
            return match details {
                Some(details) => refused.actual(details),
                None => refused,
            };
        };
        let spec = self
            .panel_state(panel)
            .and_then(|state| panel_spec::parse_panel(&state.panel).ok());
        let component = spec
            .as_ref()
            .and_then(|spec| editor(spec, &unfilled.fields));
        let pressed = spec.as_ref().and_then(|spec| label(spec, ask));
        let (place, at) = match component {
            Some(component) => (" (in the fields below)", at.component(component)),
            None => ("", at),
        };
        let press = match pressed {
            Some(label) => format!("press {label} again"),
            None => "press the button again".to_owned(),
        };
        let expected: Vec<String> = unfilled
            .errors
            .iter()
            .map(|error| format!("{}: {}", error.pointer, error.expected))
            .collect();
        let message = format!(
            "{} the {}'s {}{place}, then {press}.",
            unfilled.verb,
            unfilled.kind,
            words(&unfilled.fields)
        );
        PanelError::new(ErrorCode::SchemaViolation, message)
            .at(at)
            .expected(expected.join("; "))
            .actual(detail)
    }
}
