//! Feeding a run: the items its dispatch names, at pinned versions.

use super::*;
use crate::tests::kinds::*;
use crate::tests::support::*;

fn keys(fed: &Fed) -> Vec<&str> {
    fed.items.iter().map(|(key, _)| key.as_str()).collect()
}

#[test]
fn a_run_is_fed_the_items_it_names_once_each_at_their_versions() {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    let unit = rig.unit();
    let store = unit.service.model();
    let ids = [
        "shot/opening".to_owned(),
        "shot/ghost".to_owned(),
        "not a key".to_owned(),
        "shot/opening".to_owned(),
        "character/mira".to_owned(),
    ];
    let fed = feed(store, &ids);
    assert_eq!(keys(&fed), ["shot/opening", "character/mira"]);
    assert_eq!(fed.versions()["shot/opening"], 1);
    // At most so many.
    let mut many = Fed::default();
    for n in 0..MAX_FED + 3 {
        many.push(format!("shot/s{n}"), 1);
    }
    assert_eq!(many.items.len(), MAX_FED);
}
