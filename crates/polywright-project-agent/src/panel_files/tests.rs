//! The project's panels read from their files, and which run a command.

use polywright_core::panel::PanelStorage;

use super::*;

/// A dashboard that starts the artist and runs the tests and the build.
const DASHBOARD: &str = "panel_id: dash
title: Dash
layout: main
header:
  - controllers: [{ pack: ctl.invoke, agent: artist, prompt: Go }, { pack: ctl.run, command: command/test }]
  - controllers: [ctl.run]
components:
  - slot: main
    component: view.command
    bind: { item: command/build }
    controllers: [ctl.run]
  - slot: list
    component: view.table
    bind: { items: [command] }
    controllers: [ctl.run]
";

/// A panel with no Run button.
const SPRITES: &str = "panel_id: sprites
title: Sprites
layout: main
components:
  - slot: main
    component: view.field_grid
    bind: { item: sprite/frog }
    controllers: [ctl.field_edit]
";

/// `texts` read as specs, each with its text.
fn specs(texts: &[&str]) -> Vec<(PanelSpec, String)> {
    texts
        .iter()
        .map(|text| {
            (
                panel_spec::yaml::parse_panel(text).unwrap(),
                text.to_string(),
            )
        })
        .collect()
}

#[test]
fn the_panels_whose_buttons_run_a_command_are_named_by_its_key() {
    let on = run_buttons(&specs(&[DASHBOARD, SPRITES]));
    assert_eq!(
        on,
        BTreeMap::from([
            ("command/build".to_string(), vec!["Dash (dash)".to_string()]),
            ("command/test".to_string(), vec!["Dash (dash)".to_string()]),
        ])
    );
}

#[test]
fn every_panel_that_reads_is_read_with_its_text() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let file = panel::from_text(SPRITES).unwrap();
    panel::write_panel(root, PanelStorage::Local, &file).unwrap();
    let broken = panel::panel_path(root, PanelStorage::Committed, "broken");
    std::fs::create_dir_all(broken.parent().unwrap()).unwrap();
    std::fs::write(&broken, "panel_id: [").unwrap();
    let read = project_panels(root);
    assert_eq!(read.len(), 1, "the broken one is left out");
    assert_eq!(read[0].0.panel_id, "sprites");
    assert!(read[0].1.contains("view.field_grid"));
}
