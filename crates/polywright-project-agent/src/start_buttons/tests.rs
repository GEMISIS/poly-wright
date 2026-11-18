//! 2026-11-14, magic-demo: "Add tile" added a row its kind refuses.

use std::sync::Arc;

use polywright_context::FsItems;
use polywright_context::testing::Seed;

use super::*;

/// A store with a `room` kind whose `code` and whose `doors` rows have
/// no starting value, and whose `windows` rows do; and a `hall` kind
/// with nothing wrong.
fn store(root: &std::path::Path) -> Store {
    let items = FsItems::new(root);
    std::fs::create_dir_all(items.dir()).unwrap();
    let room = toml::from_str(
        r#"
id = "room"
name = "Room"
description = "A room of a level"

[fields]
type = "object"
required = ["code"]

[fields.properties.code]
type = "string"
minLength = 3

[fields.properties.doors]
type = "array"

[fields.properties.doors.items]
type = "object"
required = ["code"]

[fields.properties.doors.items.properties.code]
type = "string"
minLength = 3

[fields.properties.windows]
type = "array"

[fields.properties.windows.items]
type = "object"
required = ["name"]

[fields.properties.windows.items.properties.name]
type = "string"
pattern = "^[a-z][a-z0-9_]*$"
x-pattern-hint = "Use lowercase letters, digits or _, starting with a letter."
"#,
    )
    .unwrap();
    items.save_kind(&room).unwrap();
    let hall = toml::from_str(
        "id = \"hall\"\nname = \"Hall\"\ndescription = \"A hall\"\n\
         fields = { type = \"object\", properties = { title = { type = \"string\" } } }\n",
    )
    .unwrap();
    items.save_kind(&hall).unwrap();
    Store::new(Arc::new(items))
}

const ROOMS: &str = "panel_id: rooms
title: Rooms
description: Edit the rooms.
layout: fields
selections:
  room: { kind: room, default: first }
  hall: { kind: hall, default: first }
  any: { default: first }
header:
  - controllers:
      - { pack: ctl.create, kind: room, label: New room }
      - { pack: ctl.create, kind: hall, label: New hall }
      - { pack: ctl.create, label: New nothing }
  - component: view.field_grid
    bind: { item: $room }
  - component: view.field_grid
    bind: { item: $room }
    props: { fields: [code, windows] }
    controllers: [ctl.field_edit]
  - component: view.field_grid
    bind: { item: $hall }
    controllers: [ctl.field_edit]
  - component: view.field_grid
    bind: { item: $any }
    controllers: [ctl.field_edit]
  - component: view.field_grid
    bind: { item: $ghost }
    controllers: [ctl.field_edit]
  - component: view.field_grid
    controllers: [ctl.field_edit]
components:
  - slot: fields
    component: view.field_grid
    bind: { item: $room }
    controllers: [ctl.field_edit]
";

#[test]
fn a_button_that_can_add_nothing_its_kind_takes_is_an_error_of_the_panel() {
    let root = tempfile::tempdir().unwrap();
    let store = store(root.path());
    let spec = panel_spec::yaml::parse_panel(ROOMS).unwrap();
    let found = errors(&spec, &store);
    let said: Vec<&str> = found.iter().map(|error| error.message.as_str()).collect();
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(
        said[0]
            .starts_with("this button can make no room: its field \"code\" has no starting value"),
        "{}",
        said[0]
    );
    assert!(
        said[1].starts_with(
            "this form's Add button can add no row to room's \"doors\": a row's \"code\" has \
             no starting value"
        ),
        "{}",
        said[1]
    );
    assert!(found.iter().all(PanelError::is_error));
    assert_eq!(found[0].at.component.as_deref(), Some("header"));
    assert_eq!(found[1].at.component.as_deref(), Some("fields"));
}
