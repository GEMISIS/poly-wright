//! What landing holds a file to by its part's contract, before anything
//! is made of it.

use polywright_core::kind::{Contract, PartSlot, PartSpec};

/// `Err` when `slot` is a tile sheet: it is packed by PolyWright from its
/// tiles, each drawn alone ([`crate::pieces`]), so a whole sheet a model
/// drew is refused, whatever its item's spec says (live run 14's 4646x468
/// strip, sliced by every reader into 1536 "tiles").
pub(super) fn sheet_refused(slot: &PartSlot) -> Result<(), String> {
    match slot.holds(Contract::TileSheet) {
        true => Err(format!(
            "its {} part is a tile sheet, which PolyWright packs from its tiles, each drawn \
             alone: a whole sheet handed back is never kept",
            slot.name
        )),
        false => Ok(()),
    }
}

/// `Err` when `bytes`, a file handed back for a JSON part held to `part`,
/// breaks its contract's file schema.
pub(super) fn holds(part: &PartSpec, bytes: &[u8]) -> Result<(), String> {
    match part.contract.contract {
        Contract::TileMap | Contract::Values | Contract::Data => {
            let schema = match part.contract.contract {
                Contract::Data => part.spec["schema"].clone(),
                other => other.file_schema().unwrap_or_default(),
            };
            let doc: serde_json::Value = serde_json::from_slice(bytes)
                .map_err(|error| format!("it isn't JSON ({error})"))?;
            let errors = panel_spec::contract::from_schema(
                panel_spec::schema::validate(&schema, &doc),
                &doc,
            );
            match errors.is_empty() {
                true => Ok(()),
                false => Err(format!(
                    "it breaks its contract {}:\n{}",
                    part.contract,
                    panel_spec::contract::lines(&errors)
                )),
            }
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests;
