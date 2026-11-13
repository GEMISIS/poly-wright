//! What a task was fed, read once, and the copy a backend writes beside.

use leviath_core::mime::sha256_hex;
use polywright_context::testing::Seed;
use polywright_core::item::ItemRecord;
use polywright_core::store::FsStateStore;
use polywright_core::task::ItemPlan;

use super::*;
use crate::tests::kinds::{key, part};

#[test]
fn what_a_task_was_fed_is_read_once_and_kept_whatever_its_copy_becomes() {
    let dir = tempfile::tempdir().unwrap();
    let store = FsStateStore::new(dir.path());
    std::fs::create_dir_all(store.dir()).unwrap();
    let mut one = ItemRecord::new(key("level/one").kind, key("level/one").id);
    one.parts.push(part(
        "map",
        "levels/one-map.json",
        "application/json",
        b"{}",
    ));
    store.save_item(&one).unwrap();
    let mut mira = ItemRecord::new(key("character/mira").kind, key("character/mira").id);
    mira.parts
        .push(part("sheet", "art/mira.png", "image/png", b"mira"));
    store.save_item(&mira).unwrap();
    let plan = ItemPlan {
        repairing: None,
        agent: "designer".to_owned(),
        produces: Vec::new(),
        from: vec![key("character/mira"), key("character/nobody")],
        target: Some(key("level/one")),
        slot: None,
        count: None,
        prompt: String::new(),
        animation: None,
        pieces: None,
        makes: Vec::new(),
        passed_over: None,
    };
    let changes = [
        FileChange::Added("levels/new.json".to_owned()),
        FileChange::Modified("levels/one-map.json".to_owned()),
        FileChange::Deleted("art/old.png".to_owned()),
    ];
    let fed = Fed::read(&store, &plan, &changes).unwrap();
    // Read once: what it holds stands without the copy it came from.
    drop(dir);
    let map = &fed.by_sha[&sha256_hex(b"{}")];
    assert_eq!(map.len(), 1);
    assert_eq!(
        (map[0].key.to_string(), map[0].slot.as_str()),
        ("level/one".to_owned(), "map")
    );
    let sheet = &fed.by_path["art/mira.png"];
    assert_eq!(sheet.key, key("character/mira"));
    assert_eq!(fed.added, BTreeSet::from(["levels/new.json".to_owned()]));
    assert_eq!(
        fed.touched,
        BTreeSet::from([
            "levels/new.json".to_owned(),
            "levels/one-map.json".to_owned()
        ])
    );
    assert!(!fed.idle(&key("level/one")), "nothing landed for it yet");
}

#[test]
fn a_copy_beside_names_the_file_it_was_written_beside() {
    let sha = sha256_hex(b"map");
    let mark: String = sha.chars().take(8).collect();
    assert_eq!(
        unbeside(&format!("levels/one-map-{mark}.json"), &sha).as_deref(),
        Some("levels/one-map.json")
    );
    assert_eq!(
        unbeside(&format!("notes/readme-{mark}"), &sha).as_deref(),
        Some("notes/readme")
    );
    assert_eq!(unbeside("levels/world-1.json", &sha), None);
    assert_eq!(unbeside("levels/one-map-00000000.json", &sha), None);
    assert_eq!(
        unbeside(&format!("map-{mark}.json"), &sha).as_deref(),
        Some("map.json"),
        "no folder"
    );
}

#[test]
fn a_dot_in_a_folder_is_not_the_file_s_extension() {
    let sha = sha256_hex(b"map");
    let mark: String = sha.chars().take(8).collect();
    assert_eq!(
        unbeside(&format!("assets.v2/map-{mark}"), &sha).as_deref(),
        Some("assets.v2/map")
    );
    assert_eq!(
        unbeside(&format!("assets.v2/map-{mark}.json"), &sha).as_deref(),
        Some("assets.v2/map.json")
    );
}

#[test]
fn a_part_s_extension_is_matched_in_any_case() {
    let judged = |path: &str| Judged {
        at: Some(ProjectPath::new(path).unwrap()),
        ..Judged::default()
    };
    let json = ["json".to_owned()];
    let upper = judged("levels/MAP.JSON").at(&json);
    assert_eq!(
        upper.map(|at| at.as_str().to_owned()).as_deref(),
        Some("levels/MAP.JSON")
    );
    assert!(
        judged("assets.json/map").at(&json).is_none(),
        "a folder's dot"
    );
    assert!(judged("levels/map.png").at(&json).is_none());
}
