//! Spec-first dispatch, offline: live run 2026-11-10's Draw sheet on a
//! tile set with no tiles plans them, saves them on the item and draws the
//! sheet; an answer that breaks the spec is sent back once, then reported;
//! a problem the item can't plan is refused in words that say what to do.

use polywright_core::kind::KindDef;

use super::*;

/// Live run 2026-11-10's tile set: a sheet of 16 pixel pixel-art tiles,
/// eight to a row, whose tiles each item names.
const TILESET: &str = r#"
id = "tileset"
name = "Tile Set"
description = "Square tiles a level is built from"
fields = { type = "object", properties = { theme = { type = "string" } } }
[[parts]]
name = "sheet"
accepts = ["image/png"]
contract = "tile_sheet@1"
spec = { tile_size = 16, columns = 8, pixel_art = true }
[layout]
folder = "art/tilesets"
file = "{id}-{slot}.{ext}"
"#;

fn tileset() -> KindDef {
    toml::from_str(TILESET).unwrap()
}

// ── The panel's button ──────────────────────────────────────────────────

// ── What can't be planned ───────────────────────────────────────────────

#[test]
fn a_dispatch_aimed_at_no_item_says_there_is_none_and_never_to_fill_its_fields() {
    // With no item to fill (target left out, or of another kind), "fill
    // the item's spec fields first" is the same misdirection live run 7
    // followed: it says a saved item is to be named, or the kind's fault.
    let catalog = KindCatalog::with_project(vec![tileset()]).0;
    let errors = vec![at("/tiles")];
    let Unplanned::Said(said) =
        Unplanned::gap_of(&catalog, ("tileset", None), "sheet", errors.clone())
    else {
        panic!("said");
    };
    assert_eq!(
        said,
        "This task fills no tileset item, so no sheet can be made: its spec needs values a \
         tileset item gives. Give a saved tileset item as its target."
    );
    assert!(!said.contains(INCOMPLETE), "{said}");
    let said = words::unaimed(&catalog, "tileset", "sheet", &[at("/tile_size")]);
    assert!(
        said.starts_with("The tile set kind's own sheet spec has a problem"),
        "{said}"
    );
    assert!(said.ends_with("at /tile_size: expected something, found nothing"));
    // A kind or part the catalog lacks has no spec of its own to blame.
    let said = words::unaimed(&catalog, "mosaic", "sheet", &errors);
    assert!(said.starts_with("This task fills no mosaic item"), "{said}");
}

#[test]
fn a_press_refused_says_its_sentence_with_what_was_found_behind_it() {
    let unit = crate::tests::support::Rig::new(Vec::new()).unit();
    let plain = Refused::from("Not started.".to_owned());
    assert_eq!(unit.service.press_refusal("p", &plain).actual, None);
    let detailed = Refused::from(polywright_core::worker::with_details("Not started.", "why"));
    let error = unit.service.press_refusal("p", &detailed);
    assert_eq!(error.message, "Not started.");
    assert_eq!(error.actual.as_deref(), Some("why"));
}

// ── The pieces ──────────────────────────────────────────────────────────

/// A problem at `pointer`.
fn at(pointer: &str) -> ContractError {
    ContractError::new(pointer, "something", "nothing")
}
