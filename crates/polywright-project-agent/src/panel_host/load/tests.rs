use polywright_context::MemoryItems;

use super::*;

#[test]
fn the_snapshot_has_every_kind_and_each_kinds_items() {
    let store = Store::new(std::sync::Arc::new(MemoryItems::default()));
    let snapshot = snapshot(&store);
    assert!(snapshot.kinds.contains_key("command"));
    assert!(snapshot.pickable.is_empty());
    assert!(std::ptr::eq(catalog(), catalog()), "made once");
}
