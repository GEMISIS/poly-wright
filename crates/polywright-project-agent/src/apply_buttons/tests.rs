//! Live run 8's tuning panel: `Apply frog tuning` started a paid developer
//! run for values the game read from the frog's values file.

use std::sync::Arc;

use panel_spec::path::ProjectPath;
use polywright_context::FsItems;
use polywright_context::bound::ConstantBinding;
use polywright_context::item::PartRef;
use polywright_context::testing::Seed;
use polywright_core::ItemId;

use super::*;

/// A store with a frog whose values file the code reads, a beetle with a
/// field bound to a constant, and a level with neither.
fn store(root: &std::path::Path) -> Store {
    let items = FsItems::new(root);
    std::fs::create_dir_all(items.dir()).unwrap();
    let registry = leviath_core::mime::MimeRegistry::builtin();
    let record =
        |kind: &str, id: &str| ItemRecord::new(KindId::new(kind).unwrap(), ItemId(id.to_owned()));
    let mut frog = record("hero", "frog");
    let path = ProjectPath::new("data/hero/frog.json").unwrap();
    frog.parts.push(PartRef::detect(
        VALUES_SLOT,
        path,
        b"{\"speed\": 120}".to_vec(),
        &registry,
    ));
    items.save_item(&frog).unwrap();
    let mut beetle = record("enemy", "beetle");
    beetle.constants.push(ConstantBinding {
        field: "patrol_speed".to_owned(),
        path: ProjectPath::new("scripts/beetle.gd").unwrap(),
        name: "PATROL_SPEED".to_owned(),
    });
    items.save_item(&beetle).unwrap();
    items.save_item(&record("level", "one")).unwrap();
    Store::new(Arc::new(items))
}

const TUNING: &str = "panel_id: tuning
title: Tuning
description: Tune the frog and the beetle.
layout: frog_fields
selections:
  beetle: { kind: enemy, default: first }
  level: { kind: level, default: first }
  ghost: { kind: nothing, default: first }
header:
  - controllers:
      - { pack: ctl.invoke, agent: developer, item: hero/frog, label: Apply frog tuning, prompt: apply tuning to scripts/player.gd }
      - { pack: ctl.invoke, agent: developer, item: $beetle, label: Push, prompt: Syncs patrol_speed }
      - { pack: ctl.invoke, agent: developer, item: $level, label: Apply level, prompt: Go }
      - { pack: ctl.invoke, agent: developer, item: $ghost, label: Apply, prompt: Go }
      - { pack: ctl.invoke, agent: developer, item: $unknown, label: Apply, prompt: Go }
      - { pack: ctl.invoke, agent: developer, item: level/gone, label: Apply, prompt: Go }
      - { pack: ctl.invoke, agent: developer, item: hero/frog, label: Fix the jumps, prompt: Go }
      - { pack: ctl.invoke, agent: artist, item: hero/frog, slot: sheet, label: Apply a new look, prompt: Go }
      - { pack: ctl.invoke, agent: developer, label: Apply, prompt: Go }
      - { pack: ctl.create, kind: level, label: Apply }
components:
  - slot: frog_fields
    component: view.field_grid
    bind: { item: hero/frog }
    controllers:
      - ctl.field_edit
      - { pack: ctl.invoke, agent: developer, item: hero/frog, label: Sync, prompt: Go }
";

#[test]
fn an_agent_button_that_applies_values_an_edit_applies_is_noted() {
    let root = tempfile::tempdir().unwrap();
    let store = store(root.path());
    let spec = panel_spec::yaml::parse_panel(TUNING).unwrap();
    let found = notes(&spec, &store);
    let said: Vec<String> = found.iter().map(|note| note.message.clone()).collect();
    assert_eq!(
        said,
        [
            "`Apply frog tuning` starts developer to apply hero/frog's values, but the code \
             reads them from its values file or bound constants: an edit reaches the code at \
             once, so the button starts a paid run for nothing",
            "`Push` starts developer to apply $beetle's values, but the code reads them from \
             its values file or bound constants: an edit reaches the code at once, so the \
             button starts a paid run for nothing",
            "`Sync` starts developer to apply hero/frog's values, but the code reads them from \
             its values file or bound constants: an edit reaches the code at once, so the \
             button starts a paid run for nothing",
        ]
    );
    // Notes, never errors, where each button is.
    assert!(found.iter().all(|note| !note.is_error()));
    assert_eq!(found[0].at.component.as_deref(), Some("header"));
    assert_eq!(found[2].at.component.as_deref(), Some("frog_fields"));
}
