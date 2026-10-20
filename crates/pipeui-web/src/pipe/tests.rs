use std::sync::Arc;

use super::*;

fn bytes(size: usize) -> Piped {
    Piped::Bytes(Payload::new(
        Mime::octet_stream(),
        Arc::from(vec![7_u8; size]),
    ))
}

fn file(path: &str) -> Piped {
    Piped::File {
        path: path.to_owned(),
        mime: Mime::for_path(path),
        neighbours: false,
    }
}

#[test]
fn entries_are_kept_and_found_by_view_port_and_number() {
    let store = PipeStore::new();
    assert!(store.is_empty());
    store.put("a", "src", 1, bytes(10)).expect("kept");
    store.put("a", "src", 2, file("m/x.glb")).expect("kept");
    store.put("b", "src", 1, bytes(5)).expect("kept");
    assert_eq!(store.len(), 3);
    assert_eq!(store.bytes(), 10 + "m/x.glb".len() + 5);
    assert_eq!(store.get("a", "src", 2), Some(file("m/x.glb")));
    assert_eq!(store.get("a", "src", 3), None);
    assert_eq!(store.get("a", "other", 1), None);
    assert_eq!(store.get("c", "src", 1), None);
    store.forget("a");
    assert_eq!((store.len(), store.bytes()), (1, 5));
    store.forget("nobody");
    assert_eq!(store.len(), 1);
}

#[test]
fn the_least_recently_used_go_first_to_make_room() {
    let store = PipeStore::new();
    let third = PIPE_CAP / 3;
    store.put("a", "p", 1, bytes(third)).expect("kept");
    store.put("a", "p", 2, bytes(third)).expect("kept");
    store.put("a", "p", 3, bytes(third)).expect("kept");
    // Using the first makes the second the oldest.
    assert!(store.get("a", "p", 1).is_some());
    store.put("a", "p", 4, bytes(third)).expect("kept");
    assert_eq!(store.get("a", "p", 2), None);
    assert!(store.get("a", "p", 1).is_some() && store.get("a", "p", 4).is_some());
    assert!(store.bytes() <= PIPE_CAP);
    assert_eq!(
        store.put("a", "p", 5, bytes(PIPE_CAP + 1)),
        Err(format!(
            "a payload of {} bytes is larger than the {PIPE_CAP}-byte limit",
            PIPE_CAP + 1
        ))
    );
}

#[test]
fn it_holds_at_most_so_many_entries() {
    let store = PipeStore::new();
    for seq in 0..MAX_ENTRIES as u64 + 3 {
        store.put("a", "p", seq, bytes(1)).expect("kept");
    }
    assert_eq!(store.len(), MAX_ENTRIES);
    assert_eq!(store.get("a", "p", 0), None);
}

#[test]
fn a_panic_while_it_is_held_leaves_it_usable() {
    let store = PipeStore::new();
    store.put("a", "p", 1, bytes(3)).expect("kept");
    let clone = store.clone();
    let _ = std::thread::spawn(move || {
        let _held = clone.lock();
        panic!("while held");
    })
    .join();
    assert_eq!(store.len(), 1);
}
