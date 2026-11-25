//! A button's prompt edited in the Spec drawer: checked first, versioned.

use panel_spec::ErrorCode;
use polywright_core::Event;
use polywright_core::panel::{PanelFile, PanelStorage};
use polywright_core::worker::{PanelCommand, PanelEvent};
use serde_json::{Value, json};

use super::*;
use crate::tests::kinds::with_story;
use crate::tests::support::{Rig, Unit};

/// The panel `shots` as its file now holds it.
fn saved(unit: &Unit) -> PanelFile {
    let path = panel::panel_path(&unit.service.project.root, PanelStorage::Committed, "shots");
    panel::read_panel(&path, "shots").unwrap()
}

/// The story's project with the panel `shots`: a header agent button on
/// the opening shot, and its field grid.
fn unit_with_button() -> Unit {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    let text = "panel_id: shots\ntitle: Shots\nlayout: main\nheader:\n  - controllers: [{ pack: ctl.invoke, agent: coder, item: \"shot/opening\", label: Redo, prompt: \"Redo it\" }]\ncomponents:\n  - slot: main\n    component: view.field_grid\n    bind: { item: \"shot/opening\" }\n    controllers: [ctl.field_edit, { pack: ctl.invoke, agent: coder, label: Fix, prompt: \"Fix it\" }]\n";
    let file = panel::from_text(text).unwrap();
    panel::write_panel(&rig.project.root, PanelStorage::Committed, &file).unwrap();
    rig.unit()
}

/// The refusals among `unit`'s events since the last call.
fn refusals(unit: &Unit) -> Vec<panel_spec::PanelError> {
    unit.events()
        .into_iter()
        .filter_map(|event| match event {
            Event::Panel(PanelEvent::Refused { errors, .. }) => Some(errors),
            _ => None,
        })
        .flatten()
        .collect()
}

/// The prompt of the `pack`th controller of `instance` in the saved spec.
fn saved_prompt(unit: &Unit, instance: &str, pack: usize) -> Option<String> {
    let mut doc = saved(unit).doc;
    controller_mut(&mut doc, instance, pack)
        .and_then(|controller| controller.get("prompt"))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

#[test]
fn an_edited_prompt_is_checked_saved_and_versioned_as_the_users() {
    let unit = unit_with_button();
    unit.events();
    unit.service
        .edit_prompt("shots", "header[0]", 0, "Redo {{item.title}}");
    assert!(refusals(&unit).is_empty());
    assert_eq!(
        saved_prompt(&unit, "header[0]", 0).as_deref(),
        Some("Redo {{item.title}}")
    );
    // A button on a component, by its slot, and by its place.
    unit.service
        .edit_prompt("shots", "main", 1, "Fix {{item.title}}");
    unit.service
        .edit_prompt("shots", "components[0]", 1, "Fix {{item.title}} again");
    assert!(refusals(&unit).is_empty());
    assert_eq!(
        saved_prompt(&unit, "main", 1).as_deref(),
        Some("Fix {{item.title}} again")
    );
    let versions = polywright_core::panel_versions::list(&unit.service.project.root, "shots");
    assert_eq!(versions.len(), 4, "the one before, and three edits");
    assert_eq!(versions[0].summary, PROMPT_EDITED);
    assert_eq!(
        versions[0].by,
        polywright_core::panel_versions::ChangedBy::You
    );
}

#[test]
fn a_prompt_that_doesnt_check_or_names_no_button_is_refused_and_changes_nothing() {
    let unit = unit_with_button();
    unit.events();
    // A field the shot kind hasn't.
    unit.service
        .edit_prompt("shots", "header[0]", 0, "Redo {{item.nope}}");
    let refused = refusals(&unit);
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert_eq!(refused[0].code, ErrorCode::TemplateError);
    assert_eq!(
        saved_prompt(&unit, "header[0]", 0).as_deref(),
        Some("Redo it")
    );
    // Bad syntax.
    unit.service
        .edit_prompt("shots", "header[0]", 0, "{{#item.title}}open");
    assert_eq!(refusals(&unit)[0].code, ErrorCode::TemplateError);
    // Not an agent button, no such controller, no such instance, no such
    // panel.
    for (instance, pack) in [
        ("main", 0),
        ("main", 5),
        ("header[3]", 0),
        ("side", 0),
        ("components[9]", 0),
    ] {
        unit.service.edit_prompt("shots", instance, pack, "Go");
        let refused = refusals(&unit);
        assert_eq!(refused.len(), 1, "{instance}[{pack}]: {refused:?}");
        assert_eq!(refused[0].code, ErrorCode::BindingUnresolvable);
        assert!(
            refused[0].message.contains("no agent button"),
            "{}",
            refused[0].message
        );
    }
    unit.service.edit_prompt("ghost", "header[0]", 0, "Go");
    let refused = refusals(&unit);
    assert!(
        refused[0].message.starts_with("There is no panel"),
        "{refused:?}"
    );
    assert_eq!(
        saved_prompt(&unit, "header[0]", 0).as_deref(),
        Some("Redo it")
    );
    let versions = polywright_core::panel_versions::list(&unit.service.project.root, "shots");
    assert!(versions.len() <= 1, "nothing saved: {versions:?}");
}

#[cfg(unix)]
#[test]
fn a_prompt_whose_panel_cant_be_written_is_refused_with_why() {
    use std::os::unix::fs::PermissionsExt;
    let unit = unit_with_button();
    unit.events();
    let dir = panel::panels_dir(&unit.service.project.root, PanelStorage::Committed);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    unit.service
        .edit_prompt("shots", "header[0]", 0, "Redo {{item.title}}");
    let refused = refusals(&unit);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert!(
        refused[0].message.starts_with("PolyWright couldn't save"),
        "{refused:?}"
    );
}

#[test]
fn a_controller_is_found_by_its_instances_slot_or_place_or_not_at_all() {
    let mut doc = json!({
        "header": [{"controllers": [{"pack": "ctl.invoke"}]}],
        "components": [
            {"slot": "main", "controllers": ["ctl.field_edit", {"pack": "ctl.invoke"}]},
            {"slot": "bare"}
        ]
    });
    assert!(controller_mut(&mut doc, "header[0]", 0).is_some());
    assert!(controller_mut(&mut doc, "components[0]", 1).is_some());
    assert!(controller_mut(&mut doc, "main", 1).is_some());
    for (instance, pack) in [
        ("header[1]", 0),
        ("header[0]", 1),
        ("headers", 0),
        ("header[1", 0),
        ("header[x]", 0),
        ("components[2]", 0),
        ("bare", 0),
        ("side", 0),
    ] {
        assert!(
            controller_mut(&mut doc, instance, pack).is_none(),
            "{instance}[{pack}]"
        );
    }
    let mut headless = json!({"components": "not a list"});
    assert!(controller_mut(&mut headless, "header[0]", 0).is_none());
    assert!(controller_mut(&mut headless, "components[0]", 0).is_none());
    assert!(controller_mut(&mut headless, "main", 0).is_none());
    let mut empty = json!({});
    assert!(controller_mut(&mut empty, "main", 0).is_none());
    assert!(controller_mut(&mut empty, "components[0]", 0).is_none());
}

#[test]
fn the_panel_command_edits_the_prompt_off_the_ui_thread() {
    let unit = unit_with_button();
    unit.events();
    unit.service.panel(PanelCommand::EditPrompt {
        panel: "shots".to_owned(),
        instance: "header[0]".to_owned(),
        pack: 0,
        template: "Redo {{item.title}} now".to_owned(),
    });
    assert!(refusals(&unit).is_empty());
    assert_eq!(
        saved_prompt(&unit, "header[0]", 0).as_deref(),
        Some("Redo {{item.title}} now")
    );
}

#[test]
fn a_spec_that_does_not_check_says_each_problem() {
    let kept = Saving::Check(vec![
        PanelError::new(ErrorCode::SchemaViolation, "no such slot"),
        PanelError::new(ErrorCode::SchemaViolation, "no such field"),
    ]);
    assert_eq!(
        kept.said("shots"),
        "the panel \"shots\" doesn't check: no such slot; no such field"
    );
}

#[test]
fn a_document_that_is_no_panel_spec_is_kept_from_being_saved() {
    let unit = unit_with_button();
    let kept = unit.service.save_doc(
        "shots",
        PanelStorage::Committed,
        json!({"layout": {"split": 5}}),
        polywright_core::panel_versions::ChangedBy::You,
        "garbled",
    );
    let errors = match kept {
        Err(Saving::Check(errors)) => errors,
        other => panic!("{other:?}"),
    };
    assert!(!errors.is_empty());
    // The panel is as it was.
    assert_eq!(saved(&unit).title, "Shots");
}
