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

use panel_spec::contract::{self, ContractError};
use panel_spec::{ErrorCode, PanelError, Where};
use polywright_core::kind::contracts::item_params;
use polywright_core::kind::{KindCatalog, KindDef, PartSlot};
use polywright_core::worker::{split_details, with_details};

use super::Refused;
use crate::service::Service;

/// That the kind `def`'s own `slot` spec is at fault, and what is true of
/// it: the value is the kind's, for every item, and nothing in PolyWright
/// changes a kind after setup yet, though History undoes a change to it.
/// Live run 7 (2026-11-11) was told to "ask the Project Agent to fix the
/// kind": nothing in PolyWright changes an existing kind, so the Project
/// Agent sent a coder, which could do nothing. Live run 9 sent the user to
/// edit the kind's file under `.polywright/` by hand, which no one is sent
/// to do.
fn kind_fault(def: &KindDef, slot: &str) -> String {
    let named = def.name.to_lowercase();
    format!(
        "The {named} kind's own {slot} spec has a problem, so no {named}'s {slot} can be made. \
         Its values are the kind's, the same for every item, and changing a kind after setup is \
         not something PolyWright does yet; if a change to the kind caused it, undo that change \
         in History."
    )
}

/// Whether every one of `errors` in `slot`'s spec is a value an item of
/// its kind would give: one of `slot`'s item parameters ([`item_params`])
/// the kind gives no value of. `false` when any is the kind's own, or
/// there is none.
fn items_to_give(slot: &PartSlot, errors: &[ContractError]) -> bool {
    let params = item_params(slot);
    let item_s =
        |name: &str| params.iter().any(|param| param == name) && !slot.spec.contains_key(name);
    let named = |error: &ContractError| {
        let rest = error.pointer.strip_prefix('/').unwrap_or_default();
        item_s(rest.split('/').next().unwrap_or_default())
    };
    !errors.is_empty() && errors.iter().all(named)
}

/// What a dispatch aimed at no item of `kind` is told when the spec of its
/// `slot` meets `errors` on `catalog`'s kinds: the kind's own fault, with
/// the contract's lines; else that the spec needs an item's values and the
/// task fills none, so a saved item is named as its target. Never "fill
/// the item's spec fields": there is no item.
pub(crate) fn unaimed(
    catalog: &KindCatalog,
    kind: &str,
    slot: &str,
    errors: &[ContractError],
) -> String {
    match catalog.get(kind).zip(catalog.slot(kind, slot)) {
        Some((def, part)) if !items_to_give(part, errors) => {
            with_details(&kind_fault(def, slot), &contract::lines(errors))
        }
        _ => format!(
            "This task fills no {kind} item, so no {slot} can be made: its spec needs values a \
             {kind} item gives. Give a saved {kind} item as its target."
        ),
    }
}

impl Service {
    /// What a press on the panel `panel` is refused with, `refused` the
    /// dispatch's refusal: its sentence, the detail behind it as what was
    /// found.
    pub(crate) fn press_refusal(&self, panel: &str, refused: &Refused) -> PanelError {
        let (plain, details) = split_details(&refused.said);
        let at = Where::new().panel(panel);
        let refused = PanelError::new(ErrorCode::MutationNotPermitted, plain).at(at);
        match details {
            Some(details) => refused.actual(details),
            None => refused,
        }
    }
}
