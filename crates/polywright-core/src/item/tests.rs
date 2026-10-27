use leviath_core::mime::{Blob, MimeRegistry, MimeType};
use pipeui_core::path::ProjectPath;
use polywright_context::testing::Seed;

use super::*;
use crate::ItemId;
use crate::kind::KindId;
use crate::store::MemoryStateStore;

fn path(text: &str) -> ProjectPath {
    ProjectPath::new(text).unwrap()
}

fn sheet(file: &str) -> ItemRecord {
    let mut item = ItemRecord::new(KindId::new("character").unwrap(), ItemId("mira".into()));
    let blob = Blob::new(MimeType::parse("image/png").unwrap(), b"m".to_vec()).named(file);
    item.parts = vec![PartRef::describe(
        "sheet",
        path(file),
        &blob,
        &MimeRegistry::builtin(),
    )];
    item
}

fn change(path_text: &str, kind: ChangeKind) -> FileChange {
    FileChange {
        path: path(path_text),
        kind,
    }
}

#[test]
fn only_the_watcher_s_renames_move_parts() {
    let mut items = vec![sheet("art/mira.png")];
    let changes = [
        change("art/mira.png", ChangeKind::Removed),
        change("art/mira.png", ChangeKind::Modified),
        change(
            "art/m.png",
            ChangeKind::Renamed {
                from: path("art/mira.png"),
            },
        ),
    ];
    assert_eq!(follow(&mut items, &changes), [items[0].key()]);
    assert_eq!(items[0].parts[0].path.as_str(), "art/m.png");
}

#[test]
fn records_in_a_store_follow_the_watcher_s_renames() {
    let store = MemoryStateStore::default();
    let mira = sheet("art/mira.png");
    store.save_item(&mira).unwrap();
    let modified = [change("art/mira.png", ChangeKind::Modified)];
    assert_eq!(follow_in(&store, &modified).unwrap(), vec![]);
    let renamed = [change(
        "art/m.png",
        ChangeKind::Renamed {
            from: path("art/mira.png"),
        },
    )];
    assert_eq!(follow_in(&store, &renamed).unwrap(), [mira.key()]);
    let saved = store.load_item(&mira.key()).unwrap().unwrap();
    assert_eq!(saved.parts[0].path.as_str(), "art/m.png");
}
