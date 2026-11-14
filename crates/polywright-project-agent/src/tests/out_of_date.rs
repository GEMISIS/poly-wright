//! A part whose file no longer meets what its item asks of it now reads
//! out of date wherever it is read: a panel's live slices, sent again when
//! the field changes; what a repair shows over it; what the Project Agent
//! is told of the item; and what a run reads of it (issue #338). Nothing
//! is started by the read.

use std::collections::BTreeSet;
use std::sync::Arc;

use leviath_core::mime::MimeRegistry;
use panel_spec::path::ProjectPath;
use panel_spec::slice::{ModelSlice, Mutation, PartStatus, SliceItem, ViewState};
use panel_spec::{Binding, Source};
use polywright_context::item::{ItemKey, ItemRecord, PartRef};
use polywright_context::kind::KindDef;
use polywright_context::testing::Seed;
use polywright_context::{Actor, Envelope, FsItems, Origin, Store};
use polywright_core::panel::PanelStorage;
use polywright_core::store::StateStore;
use polywright_core::worker::{Event, PanelCommand, PanelEvent, SliceRequest, slice_key};
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use serde_json::{Value, json};

use super::support::{Rig, Unit};
use crate::mend::Repair;
use crate::panel_host::tests::wait_for;
use crate::selector::Asked;

/// A tune keeps one sound, as long as its `seconds` asks.
const TUNE: &str = r#"
id: tune
name: Tune
fields:
  type: object
  properties:
    title: { type: string }
    seconds: { type: number }
parts:
  - { name: sound, accepts: ["audio/*"], contract: "audio@1", spec: { seconds: 2 } }
"#;

/// `seconds` of silence, as a mono WAV file at 8 kHz.
fn silence(seconds: usize) -> Vec<u8> {
    polywright_context::join::wav(&vec![0.0; 8_000 * seconds], 1, 8_000)
}

/// A user's change, from a panel.
fn user(mutation: Mutation) -> Envelope {
    let origin = Origin::Panel {
        id: "music".to_owned(),
    };
    Envelope::new(mutation, Actor::User, origin)
}

/// A unit whose project has `tune/theme`, its sound a 2 s file landed
/// while the theme asked 2 s; its model kept on disk, as a project's is.
fn tuned() -> Unit {
    let unit = Rig::new(Vec::new()).unit();
    let root = unit.rig.project.root.clone();
    std::fs::create_dir_all(root.join(".polywright")).unwrap();
    let items = FsItems::new(&root);
    let kind: KindDef = panel_spec::yaml::from_yaml(TUNE).unwrap();
    items.save_kind(&kind).unwrap();
    std::fs::create_dir_all(root.join("music")).unwrap();
    let bytes = silence(2);
    std::fs::write(root.join("music/theme.wav"), &bytes).unwrap();
    items.save_item(&theme(2, bytes)).unwrap();
    let store = Store::new(Arc::new(items));
    assert!(unit.service.panels.store.set(store).is_ok());
    unit
}

/// The theme asking `seconds`, its sound `bytes` at `music/theme.wav`.
fn theme(seconds: u64, bytes: Vec<u8>) -> ItemRecord {
    let mut theme = ItemRecord::new(key().kind, key().id);
    theme.fields.insert("title".to_owned(), json!("Theme"));
    theme.fields.insert("seconds".to_owned(), json!(seconds));
    let path = ProjectPath::new("music/theme.wav").unwrap();
    let registry = MimeRegistry::builtin();
    theme
        .parts
        .push(PartRef::detect("sound", path, bytes, &registry));
    theme
}

/// Set the theme's `seconds` to `value`, as the form does.
fn ask(unit: &Unit, value: Value) {
    let set = Mutation::SetField {
        item: "tune/theme".to_owned(),
        path: "/seconds".to_owned(),
        value,
    };
    unit.service.model().apply(user(set)).unwrap();
}

/// The theme as a panel shows it, held.
fn shown(unit: &Unit) -> SliceItem {
    let model = unit.service.model();
    let key = ItemKey::parse("tune/theme").unwrap();
    let record = model.backend().load_item(&key).unwrap().unwrap();
    let item = model.slice_item(&record, &model.catalog().unwrap());
    match unit.service.with_holds(ModelSlice::Item { item }) {
        ModelSlice::Item { item } => item,
        other => panic!("{other:?}"),
    }
}

/// A Music panel: the tunes, each with its sound's status.
const MUSIC: &str = "\
panel_id: music
title: Music
layout: { single: tunes }
components:
  - slot: tunes
    component: view.table
    bind: { items: [tune] }
    props: { columns: [title, \"part_status:sound\"] }
";

#[test]
fn a_panel_s_live_slice_is_sent_again_out_of_date_when_the_field_changes() {
    let unit = tuned();
    let view = ViewSpec {
        id: "music".to_owned(),
        title: "Music".to_owned(),
        description: String::new(),
        doc: panel_spec::from_yaml(MUSIC).unwrap(),
        accepted: true,
        storage: PanelStorage::Committed,
        error: None,
    };
    let workspace = WorkspaceManifest { views: vec![view] };
    unit.rig.store.inner.save_workspace(&workspace).unwrap();
    let service = &unit.service;
    service.start_panels();
    wait_for(&unit, "the panels", |event| match event {
        Event::Panel(PanelEvent::Listed(panels)) => Some(panels.len()),
        _ => None,
    });
    let binding = Binding::new(Source::Items {
        kind: "tune".to_owned(),
        filter: Default::default(),
    });
    let state = ViewState::default();
    let request = SliceRequest {
        key: slice_key(&binding, &state),
        state: state.clone(),
        binding,
    };
    let status = |event: &Event| match event {
        Event::Panel(PanelEvent::Slices { slices, .. }) => {
            slices.iter().find_map(|(_, slice)| match slice {
                ModelSlice::Collection { items } => Some(items[0].parts[0].status),
                _ => None,
            })
        }
        _ => None,
    };
    service.panel(PanelCommand::Resolve {
        panel: "music".to_owned(),
        requests: vec![request],
    });
    assert_eq!(wait_for(&unit, "the tunes", status), PartStatus::Made);
    // The field changes: the slice comes again on its own, out of date.
    ask(&unit, json!(4));
    let again = wait_for(&unit, "the tunes again", |event| {
        status(event).filter(|status| *status == PartStatus::Stale)
    });
    assert_eq!(again, PartStatus::Stale);
    // Nothing was started by reading it.
    assert!(unit.rig.backend.started().is_empty());
    assert!(service.repairs().of_item(&key()).is_empty());
    service.stop_panels();
}

/// The theme's key.
fn key() -> ItemKey {
    ItemKey::parse("tune/theme").unwrap()
}

/// A repair of the theme's sound: `running`, or stopped on the file of
/// `sha256`.
fn repair(running: bool, sha256: Option<String>) -> Repair {
    Repair {
        item: key(),
        slot: "sound".to_owned(),
        agent: "composer".to_owned(),
        asked: "A theme.".to_owned(),
        failures: Vec::new(),
        repairs: Vec::new(),
        running,
        sha256,
        exhausted: !running,
        conversation: None,
    }
}

#[test]
fn a_repair_shows_over_an_out_of_date_part_as_before() {
    let unit = tuned();
    ask(&unit, json!(4));
    let out = shown(&unit);
    assert_eq!(out.parts[0].status, PartStatus::Stale);
    // Being made wins while a repair runs.
    unit.service.repairs().put(repair(true, None));
    assert_eq!(shown(&unit).parts[0].status, PartStatus::Pending);
    // Repairing gave up on this very file: it breaks its contract.
    let sha = out.parts[0].sha256.clone();
    unit.service.repairs().put(repair(false, sha));
    assert_eq!(shown(&unit).parts[0].status, PartStatus::Invalid);
    // On another file, it reads as it is: out of date.
    unit.service
        .repairs()
        .put(repair(false, Some("other".to_owned())));
    assert_eq!(shown(&unit).parts[0].status, PartStatus::Stale);
}

#[test]
fn the_project_agent_is_told_a_part_in_focus_is_out_of_date_and_why() {
    let unit = tuned();
    let asked = Asked {
        text: "Look at @tune/theme".to_owned(),
        ..Asked::default()
    };
    let text = |unit: &Unit| {
        let focus = unit.service.focus(&asked, &BTreeSet::new());
        focus.region.unwrap().content[0].content.inline_text()
    };
    // The Project Agent reads items from the project's store; the theme as
    // it is there, first at the 2 s its file meets, then at 4 s.
    let save = |seconds| {
        let record = theme(seconds, silence(2));
        unit.rig.store.inner.save_item(&record).unwrap();
    };
    save(2);
    assert!(!text(&unit).contains("out of date"), "{}", text(&unit));
    save(4);
    let told = text(&unit);
    assert!(
        told.contains("its sound is out of date: at the whole: expected a sound of about 4 s"),
        "{told}"
    );
    assert!(told.contains("found one of 2.0 s"), "{told}");
}

/// A tile set naming grass, and a stage whose 10x10 map, drawn from it,
/// is all lava.
const STAGE: [&str; 2] = [
    r#"
id: tileset
name: Tile set
parts:
  - { name: tiles, accepts: ["image/*"], contract: "tile_sheet@1", spec: { tile_size: 16 } }
"#,
    r#"
id: stage
name: Stage
parts:
  - name: map
    accepts: ["application/json"]
    contract: "tile_map@1"
    spec: { width: 10, height: 10, tileset: tileset }
refs:
  - { name: tileset, kind: tileset }
"#,
];

#[test]
fn the_reason_an_item_is_in_focus_stays_however_long_its_out_of_date_words() {
    let unit = tuned();
    let root = unit.rig.project.root.clone();
    let items = FsItems::new(&root);
    for text in STAGE {
        let kind: KindDef = panel_spec::yaml::from_yaml(text).unwrap();
        items.save_kind(&kind).unwrap();
    }
    let mut meadow = ItemRecord::new(
        polywright_context::kind::KindId::new("tileset").unwrap(),
        polywright_context::ids::ItemId("meadow".to_owned()),
    );
    meadow.fields.insert(
        "tiles".to_owned(),
        json!([{"name": "grass", "shape": "fill"}]),
    );
    items.save_item(&meadow).unwrap();
    let grid = vec![vec!["lava"; 10]; 10];
    let map = json!({"width": 10, "height": 10, "tileset": "meadow", "entities": [],
                     "grid": grid});
    let bytes = map.to_string().into_bytes();
    std::fs::create_dir_all(root.join("maps")).unwrap();
    std::fs::write(root.join("maps/one.json"), &bytes).unwrap();
    let mut one = ItemRecord::new(
        polywright_context::kind::KindId::new("stage").unwrap(),
        polywright_context::ids::ItemId("one".to_owned()),
    );
    let path = ProjectPath::new("maps/one.json").unwrap();
    let registry = MimeRegistry::builtin();
    one.parts
        .push(PartRef::detect("map", path, bytes, &registry));
    one.refs.push(polywright_context::item::ItemRef {
        name: "tileset".to_owned(),
        kind: meadow.kind.clone(),
        id: meadow.id.clone(),
    });
    items.save_item(&one).unwrap();
    unit.rig.store.inner.save_item(&one).unwrap();
    let asked = Asked {
        text: "Look at @stage/one".to_owned(),
        ..Asked::default()
    };
    let focus = unit.service.focus(&asked, &BTreeSet::new());
    let told = focus.region.unwrap().content[0].content.inline_text();
    assert!(told.contains("its map is out of date"), "{told}");
    assert!(told.contains("(the user mentioned it)"), "{told}");
}

#[test]
fn a_run_reads_a_part_out_of_date_with_why() {
    let f = crate::context_mcp::tests::fixture();
    let items = FsItems::new(f.root());
    let kind: KindDef = panel_spec::yaml::from_yaml(TUNE).unwrap();
    items.save_kind(&kind).unwrap();
    std::fs::create_dir_all(f.root().join("music")).unwrap();
    let bytes = silence(2);
    std::fs::write(f.root().join("music/theme.wav"), &bytes).unwrap();
    items.save_item(&theme(4, bytes)).unwrap();
    f.desk(|_| {});
    let (read, error) = f.call("read_item", json!({"item": "tune/theme"}));
    assert!(!error, "{read}");
    assert_eq!(read["item"]["parts"][0]["status"], "stale");
    let unmet = &read["item"]["specs"]["sound"]["unmet"][0];
    assert!(
        unmet["expected"].as_str().unwrap().contains("about 4 s"),
        "{read}"
    );
}
