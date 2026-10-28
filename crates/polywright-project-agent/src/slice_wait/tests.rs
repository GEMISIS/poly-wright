//! Why a slice's piece is held, or isn't: what can't be told runs.

use polywright_backend::BackendError;
use polywright_context::testing::Seed;
use polywright_core::kind::KindDef;

use super::*;
use crate::tests::kinds::*;
use crate::tests::support::*;

/// A project with the story's kinds, a memo whose body is text and a
/// poster whose art is a picture for a purpose.
fn unit() -> Unit {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    for text in [
        "id = \"memo\"\nname = \"Memo\"\n[[parts]]\nname = \"body\"\naccepts = [\"text/markdown\"]\n",
        "id = \"poster\"\nname = \"Poster\"\n[[parts]]\nname = \"art\"\naccepts = [\"image/*\"]\npurpose = \"illustration\"\n",
    ] {
        let kind: KindDef = toml::from_str(text).unwrap();
        rig.store.inner.save_kind(&kind).unwrap();
    }
    rig.unit()
}

fn piece(item: &str, slot: &str) -> SliceMedia {
    SliceMedia {
        item: item.to_string(),
        slot: slot.to_string(),
        what: "A picture.".to_string(),
        ..SliceMedia::default()
    }
}

#[test]
fn a_piece_whose_need_cannot_be_told_is_not_held() {
    let unit = unit();
    let service = &unit.service;
    // Not an item, a kind nobody has, a slot that takes text.
    assert!(service.media_need(&piece("nope", "art")).is_none());
    assert!(service.media_need(&piece("ghost/x", "art")).is_none());
    assert!(service.media_need(&piece("memo/a", "body")).is_none());
    // A picture for a purpose is a need.
    let need = service.media_need(&piece("poster/p", "art")).unwrap();
    assert_eq!(need.purpose.as_deref(), Some("illustration"));
    // Kinds that can't be read tell nothing.
    unit.rig.store.fail.set("load_kinds");
    assert!(service.media_need(&piece("poster/p", "art")).is_none());
    unit.rig.store.fail.clear("load_kinds");
    // Nor can models that can't be listed.
    unit.rig
        .backend
        .inner
        .on_models(Err(BackendError::Transport("reset".into())));
    assert!(service.media_unmade(&piece("poster/p", "art")).is_none());
}
