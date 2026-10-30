use super::*;
use crate::packs::Select;
use crate::views::Table;

#[test]
fn an_empty_registry_draws_nothing_and_a_builtin_one_draws_this_crates_views_and_packs() {
    let empty = Registry::new();
    assert!(empty.view("view.table").is_none());
    assert!(empty.pack("ctl.select").is_none());
    assert!(empty.view_ids().is_empty() && empty.pack_ids().is_empty());
    let builtin = Registry::builtin();
    assert_eq!(builtin.view("view.table").unwrap().id(), "view.table");
    assert_eq!(builtin.pack("ctl.select").unwrap().id(), "ctl.select");
    assert_eq!(builtin.view_ids().len(), 22);
    assert_eq!(builtin.pack_ids().len(), 13);
}

#[test]
fn another_crate_adds_its_own_by_catalog_id() {
    let mut registry = Registry::new();
    registry.add_view(Box::new(Table));
    registry.add_pack(Box::new(Select));
    assert_eq!(registry.view_ids(), ["view.table"]);
    assert_eq!(registry.pack_ids(), ["ctl.select"]);
    // Adding again replaces, never doubles.
    registry.add_view(Box::new(Table));
    assert_eq!(registry.view_ids().len(), 1);
}

#[test]
fn a_missing_id_falls_back_to_something_that_does_nothing() {
    let registry = Registry::new();
    assert_eq!(registry.view_or_none("view.nothing").id(), "");
    assert_eq!(registry.pack_or_none("ctl.nothing").id(), "");
    let builtin = Registry::builtin();
    assert_eq!(builtin.view_or_none("view.table").id(), "view.table");
    assert_eq!(builtin.pack_or_none("ctl.select").id(), "ctl.select");
}
