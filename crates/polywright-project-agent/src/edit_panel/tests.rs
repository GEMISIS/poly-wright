//! edit_panel: a panel's spec patched in place, checked first, versioned.

use polywright_core::panel::{PanelFile, PanelStorage};
use serde_json::{Value, json};

use super::*;
use crate::tests::kinds::with_story;
use crate::tests::support::{Rig, Unit};

/// The story's project with the panel `shots`, a field grid of the
/// opening shot.
fn unit() -> Unit {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    let text = "panel_id: shots\ntitle: Shots\nlayout: main\ncomponents:\n  - slot: main\n    component: view.field_grid\n    bind: { item: \"shot/opening\" }\n";
    let file = panel::from_text(text).unwrap();
    panel::write_panel(&rig.project.root, PanelStorage::Committed, &file).unwrap();
    rig.unit()
}

fn edit(patch: Value) -> EditPanelArgs {
    EditPanelArgs {
        id: "shots".to_owned(),
        patch: Some(patch),
        summary: String::new(),
    }
}

fn saved(unit: &Unit) -> PanelFile {
    let path = panel::panel_path(&unit.service.project.root, PanelStorage::Committed, "shots");
    panel::read_panel(&path, "shots").unwrap()
}

#[test]
fn a_patch_merges_keys_removes_nulls_and_replaces_the_rest() {
    let mut target = json!({"a": 1, "b": {"c": 2, "d": 3}, "e": [1]});
    merge_patch(
        &mut target,
        &json!({"a": null, "b": {"c": 9, "f": {"g": 1}}, "e": [2]}),
    );
    assert_eq!(
        target,
        json!({"b": {"c": 9, "d": 3, "f": {"g": 1}}, "e": [2]})
    );
    let mut scalar = json!(5);
    merge_patch(&mut scalar, &json!({"x": 1}));
    assert_eq!(scalar, json!({"x": 1}));
    merge_patch(&mut scalar, &json!("whole"));
    assert_eq!(scalar, json!("whole"));
}

#[test]
fn a_checked_patch_is_saved_as_a_new_version() {
    let unit = unit();
    let said = unit
        .service
        .edit_panel(&EditPanelArgs {
            summary: "  retitled ".to_owned(),
            ..edit(json!({"title": "The shots", "panel_id": "other"}))
        })
        .unwrap();
    assert!(said.starts_with("Changed the panel \"shots\""), "{said}");
    let file = saved(&unit);
    assert_eq!(file.title, "The shots");
    assert_eq!(file.id, "shots", "the patch never renames it");
    let versions = polywright_core::panel_versions::list(&unit.service.project.root, "shots");
    assert_eq!(versions.len(), 2, "before and after");
    assert_eq!(versions[0].summary, "retitled");
    // Unsummarized, it says who changed it.
    unit.service
        .edit_panel(&edit(json!({"title": "Again"})))
        .unwrap();
    let versions = polywright_core::panel_versions::list(&unit.service.project.root, "shots");
    assert_eq!(versions[0].summary, "changed by the Project Agent");
}

#[test]
fn a_patch_that_doesnt_check_or_a_panel_that_isnt_there_changes_nothing() {
    let unit = unit();
    let bad = unit
        .service
        .edit_panel(&edit(
            json!({"components": [{"slot": "main", "component": "view.nope"}]}),
        ))
        .unwrap_err();
    assert!(bad.contains("UnknownComponent"), "{bad}");
    assert_eq!(saved(&unit).title, "Shots");
    let garbled = unit
        .service
        .edit_panel(&edit(json!({"layout": {"split": 5}})))
        .unwrap_err();
    assert!(garbled.contains("doesn't check"), "{garbled}");
    let none = EditPanelArgs {
        patch: None,
        ..edit(json!({}))
    };
    assert!(
        unit.service
            .edit_panel(&none)
            .unwrap_err()
            .contains("doesn't check")
    );
    let ghost = EditPanelArgs {
        id: "ghost".to_owned(),
        ..edit(json!({}))
    };
    assert!(
        unit.service
            .edit_panel(&ghost)
            .unwrap_err()
            .starts_with("There is no panel")
    );
    let stateless = Rig::new(Vec::new()).without_state().unit();
    assert_eq!(
        stateless.service.edit_panel(&edit(json!({}))),
        Err(NO_STATE.to_string())
    );
}

#[cfg(unix)]
#[test]
fn a_panel_that_cant_be_written_says_so() {
    use std::os::unix::fs::PermissionsExt;
    let unit = unit();
    let dir = panel::panels_dir(&unit.service.project.root, PanelStorage::Committed);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    let said = unit.service.edit_panel(&edit(json!({"title": "Blocked"})));
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        said.unwrap_err()
            .starts_with("PolyWright couldn't save the panel")
    );
}
