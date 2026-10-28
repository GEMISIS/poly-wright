use std::collections::BTreeMap;

use panel_spec::slice::SliceItem;
use panel_spec::{Binding, ItemRef, Source};

use super::*;
use crate::tests::{FakeHost, item, pack_cx};
use crate::theme::Theme;
use crate::view::FieldEdit as Edit;

/// A level linked to one tile set and two tracks.
fn level() -> SliceItem {
    let mut level = item("level", "one", json!({"title": "One"}));
    level
        .refs
        .insert("tileset".into(), vec!["tileset/pond".into()]);
    level
        .refs
        .insert("tracks".into(), vec!["track/a".into(), "track/b".into()]);
    level
}

/// The level kind's view schema: a title, a link to one, a link to many.
fn host() -> FakeHost {
    let mut host = FakeHost::default();
    host.schemas.insert(
        "level".into(),
        json!({"properties": {
            "title": {"type": "string"},
            "tileset": {"type": "string", "format": "ref:tileset", "x-link": true},
            "tracks": {"type": "array", "items": {"type": "string", "format": "ref:track"},
                       "x-link": true}
        }}),
    );
    host
}

fn edited(host: &FakeHost, slice: &ModelSlice, path: &str, value: Value) -> Vec<Mutation> {
    let theme = Theme::default();
    let decls = BTreeMap::new();
    let attached = PackRef::new("ctl.field_edit");
    let binding = Binding::new(Source::Item(ItemRef::Key("level/one".into())));
    let cx = pack_cx(&theme, host, &attached, &decls, Some(&binding));
    let response = ViewResponse {
        edits: vec![Edit {
            item: "level/one".into(),
            path: path.into(),
            value,
        }],
        ..ViewResponse::default()
    };
    FieldEdit
        .handle_input(&cx, &mut ViewState::default(), slice, &response)
        .mutations
}

#[test]
fn a_links_edit_relinks_it_and_a_fields_sets_it() {
    let host = host();
    let slice = ModelSlice::Item { item: level() };
    let link = |to: &str| Mutation::AddLink {
        from: "level/one".into(),
        link: "tracks".into(),
        to: to.into(),
    };
    let unlink = |to: &str| Mutation::RemoveLink {
        from: "level/one".into(),
        link: "tracks".into(),
        to: to.into(),
    };
    // A link to many: each key dropped unlinked, each new one linked.
    let made = edited(&host, &slice, "/tracks", json!(["track/b", "track/c", 3]));
    assert_eq!(made, [unlink("track/a"), link("track/c")]);
    // The key a link to one already points at: nothing.
    assert!(edited(&host, &slice, "/tileset", json!("tileset/pond")).is_empty());
    // A field is set.
    let set = edited(&host, &slice, "/title", json!("Two"));
    assert!(matches!(&set[..], [Mutation::SetField { path, .. }] if path == "/title"));
    // Not one item, or a kind with no schema: a field.
    let many = ModelSlice::Collection {
        items: vec![level()],
    };
    let set = edited(&host, &many, "/tileset", json!("tileset/cave"));
    assert!(matches!(&set[..], [Mutation::SetField { .. }]));
    let set = edited(
        &FakeHost::default(),
        &slice,
        "/tileset",
        json!("tileset/cave"),
    );
    assert!(matches!(&set[..], [Mutation::SetField { .. }]));
}
