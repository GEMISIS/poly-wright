//! The needs a design keeps, on the agents a real game project's setup
//! designed: the composer and the illustrator declared reads of every
//! media family, and the level designer a read of pictures, though it
//! only writes JSON.

use leviath_core::mime::MimeRegistry;
use serde_json::json;

use super::*;

#[test]
fn a_region_taking_every_family_or_anything_is_a_catch_all() {
    let registry = MimeRegistry::builtin();
    let list = |items: &[&str]| items.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert!(catch_all(&list(&["*/*"]), &registry));
    assert!(catch_all(
        &list(&["image/*", "audio/*", "video/*"]),
        &registry
    ));
    assert!(!catch_all(&list(&["image/*", "video/*"]), &registry));
    assert!(!catch_all(
        &list(&["image/png", "image/*", "text/*"]),
        &registry
    ));
    assert!(!catch_all(&[], &registry));
    let region = json!({"accepts": ["image/*", "text/plain"]});
    assert_eq!(region_media(&region, &registry), ["image/*"]);
    let region = json!({"accepts": ["image/*", "audio/*", "model/*"]});
    assert_eq!(region_media(&region, &registry), Vec::<String>::new());
}
