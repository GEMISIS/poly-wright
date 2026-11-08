//! A tile sheet is never kept as a model drew it; every other part is
//! measured and held to its contract with the one check.

use polywright_core::kind::{ContractRef, KindCatalog};
use serde_json::json;

use super::*;
use crate::tests::kinds::story_kinds;
use crate::tests::wrong_files::{hop_items, hop_kinds, png_of, wav, wrong_files};

/// The hop game's kinds with the story's, and their items.
fn catalog() -> (KindCatalog, Vec<ItemRecord>) {
    let mut kinds = hop_kinds();
    kinds.extend(story_kinds());
    (KindCatalog::with_project(kinds).0, hop_items())
}

#[test]
fn a_part_with_no_contract_is_held_to_nothing_and_a_right_file_is_measured() {
    let (catalog, items) = catalog();
    let load = |key: &ItemKey| items.iter().find(|item| item.key() == *key).cloned();
    let mira = crate::tests::kinds::item("character/mira");
    let sheet = holds(&catalog, &mira, "sheet", (b"png", "image/png"), &load);
    assert_eq!(sheet.unwrap(), None);
    let frog = crate::tests::kinds::item("portrait/frog");
    let picture = holds(
        &catalog,
        &frog,
        "picture",
        (&png_of(32, 32), "image/png"),
        &load,
    );
    assert_eq!(
        picture.unwrap(),
        Some(FileFacts::Image {
            width: 32,
            height: 32,
            alpha: true,
        })
    );
    let one = crate::tests::kinds::item("level/one");
    let music = holds(&catalog, &one, "music", (&wav(60.0), "audio/wav"), &load);
    assert!(music.unwrap().is_some());
}

#[test]
fn a_wrong_file_is_refused_with_its_contract_and_the_check_s_findings() {
    let (catalog, items) = catalog();
    let load = |key: &ItemKey| items.iter().find(|item| item.key() == *key).cloned();
    for wrong in wrong_files() {
        let record = load(&crate::tests::kinds::key(wrong.item)).unwrap();
        let contract = catalog
            .slot(record.kind.as_str(), wrong.slot)
            .and_then(|slot| slot.contract)
            .unwrap();
        let file = (wrong.bytes.as_slice(), wrong.mime);
        let errors = holds(&catalog, &record, wrong.slot, file, &load).unwrap_err();
        assert!(errors.contains(&wrong.error), "{errors:?}");
        let refused = broken(&catalog, &record, wrong.slot, &errors);
        assert!(
            refused.starts_with(&format!("it breaks its contract {contract}:\n")),
            "{refused}"
        );
        assert!(refused.contains(&wrong.error.to_string()), "{refused}");
    }
}

#[test]
fn only_a_looping_sound_is_said_to_be_unmeasured() {
    let part = |contract, spec| PartSpec {
        contract: ContractRef::current(contract),
        spec,
    };
    let looping = part(Contract::Audio, json!({"seconds": 60, "loop": true}));
    let said = unmeasured(&looping, "music").unwrap();
    assert!(said.starts_with("music's spec says it loops"), "{said}");
    assert_eq!(
        unmeasured(&part(Contract::Audio, json!({"seconds": 60})), "music"),
        None
    );
    assert_eq!(
        unmeasured(&part(Contract::Image, json!({"loop": true})), "picture"),
        None
    );
}
