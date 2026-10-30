//! A project file's text saved from a panel, end to end on the service:
//! it lands once, its views hear of it (and of a change made outside),
//! the watcher's echo logs nothing, and a save over a file that changed
//! on disk is kept as a card the user settles.

use std::time::Duration;

use leviath_core::mime::sha256_hex;
use panel_spec::slice::{ModelSlice, Mutation, ViewState};
use panel_spec::{Binding, ItemRef, Source};
use polywright_context::log::Entry;
use polywright_core::worker::{Event, PanelCommand, PanelEvent, SliceRequest, slice_key};

use super::*;
use crate::panel_host::lock;
use std::sync::Arc;

use polywright_core::item::projected::WithCore;
use polywright_core::store::{FsStateStore, StateStore};

use polywright_core::panel::PanelStorage;
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};

use crate::panel_host::tests::{BRAND_ASSETS, wait_for};
use crate::panel_host::watch::Seen;
use crate::tests::support::Rig;
use crate::tests::support::Unit;

const ITEM: &str = "file/scripts/hop.gd";

/// The script's text as a slice sent shows it.
fn text_shown(event: &Event) -> Option<String> {
    let Event::Panel(PanelEvent::Slices { slices, .. }) = event else {
        return None;
    };
    slices.iter().find_map(|(_, slice)| match slice {
        ModelSlice::Item { item } if item.key == ITEM => {
            item.fields["text"].as_str().map(str::to_owned)
        }
        _ => None,
    })
}

/// Ask for the script's slice, from the Brand Assets panel.
fn watch_script(unit: &Unit) {
    let binding = Binding::new(Source::Item(ItemRef::parse(ITEM)));
    let state = ViewState::default();
    unit.service.panel(PanelCommand::Resolve {
        panel: "brand-assets".to_owned(),
        requests: vec![SliceRequest {
            key: slice_key(&binding, &state),
            state,
            binding,
        }],
    });
}

/// Save `text` over the script from version `base`.
fn save(unit: &Unit, text: &str, base: &str) {
    unit.service.submit(
        "brand-assets",
        "code",
        "ctl.text_edit",
        vec![Mutation::SetFileText {
            item: ITEM.to_owned(),
            text: text.to_owned(),
            base_sha256: base.to_owned(),
        }],
    );
}

/// A unit whose model is the project on disk, its files read in as
/// items, with the script, its panels started.
fn script_unit() -> (Unit, std::path::PathBuf) {
    let unit = Rig::new(Vec::new()).unit();
    let root = unit.rig.project.root.clone();
    std::fs::create_dir_all(root.join(MARKER_DIR)).unwrap();
    let state: Arc<dyn StateStore> = Arc::new(FsStateStore::new(&root));
    let backend = WithCore::new(state, leviath_core::mime::MimeRegistry::builtin());
    let store = polywright_context::Store::new(Arc::new(backend));
    assert!(unit.service.panels.store.set(store).is_ok());
    // A panel in the workspace, for the script's slice to be kept live.
    let view = ViewSpec {
        id: "brand-assets".to_owned(),
        title: "Brand Assets".to_owned(),
        description: String::new(),
        doc: panel_spec::from_yaml(BRAND_ASSETS).unwrap(),
        accepted: true,
        storage: PanelStorage::Committed,
        error: None,
    };
    let workspace = WorkspaceManifest { views: vec![view] };
    unit.rig.store.inner.save_workspace(&workspace).unwrap();
    *lock(&unit.service.panels.poll) = Some(Duration::from_secs(3600));
    let file = root.join("scripts/hop.gd");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "extends Node\n").unwrap();
    unit.service.start_panels();
    (unit, file)
}

/// The log's mutations.
fn logged(unit: &Unit) -> Vec<Mutation> {
    let entries = unit.service.model().log().entries().unwrap();
    entries
        .into_iter()
        .filter_map(|entry| match entry {
            Entry::Mutation(entry) => Some(entry.mutation),
            _ => None,
        })
        .collect()
}

#[test]
fn a_file_s_text_saved_from_a_panel_lands_once_and_its_views_hear_of_it() {
    let (unit, file) = script_unit();
    watch_script(&unit);
    let first = wait_for(&unit, "the script", text_shown);
    assert_eq!(first, "extends Node\n");
    let before = logged(&unit).len();
    save(&unit, "extends Node2D\n", &sha256_hex(b"extends Node\n"));
    let pushed = wait_for(&unit, "the saved script", |event| {
        text_shown(event).filter(|text| text == "extends Node2D\n")
    });
    assert_eq!(pushed, "extends Node2D\n");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "extends Node2D\n");
    // The watcher hears its own write: nothing more is logged.
    unit.service.panel_files_seen(Seen {
        files: vec!["scripts/hop.gd".to_owned()],
        ..Seen::default()
    });
    let after = logged(&unit);
    assert_eq!(after.len(), before + 1, "{after:?}");
    assert!(matches!(after.last(), Some(Mutation::SetFileText { .. })));
    // A change made outside reaches the views too.
    std::fs::write(&file, "extends Sprite2D\n").unwrap();
    unit.service.panel_files_seen(Seen {
        files: vec!["scripts/hop.gd".to_owned()],
        ..Seen::default()
    });
    wait_for(&unit, "the script changed outside", |event| {
        text_shown(event).filter(|text| text == "extends Sprite2D\n")
    });
    unit.service.stop_panels();
}

/// The open text cards in the last model among `sent`.
fn cards(sent: Vec<Event>) -> Vec<ConflictCard> {
    let models = sent.into_iter().filter_map(|event| match event {
        Event::Panel(PanelEvent::Model(model)) => Some(model),
        _ => None,
    });
    let last = models.last().expect("a model is sent");
    last.conflicts
        .iter()
        .filter(|card| card.id.starts_with(PREFIX))
        .cloned()
        .collect()
}

/// Choose `choice` on the card `id`.
fn settle(unit: &Unit, id: &str, choice: &str) {
    unit.service.settle_text(id, choice);
}

#[test]
fn a_save_over_a_file_changed_on_disk_is_kept_as_a_card_and_settled() {
    let (unit, file) = script_unit();
    let start = sha256_hex(b"extends Node\n");
    std::fs::write(&file, "extends Area2D\n").unwrap();
    unit.link.drain();
    save(&unit, "mine\n", &start);
    let mut sent = Vec::new();
    polywright_testkit::wait_until("the refusal", &mut || {
        sent.extend(unit.link.drain());
        sent.iter()
            .any(|event| matches!(event, Event::Panel(PanelEvent::Refused { .. })))
    });
    let refused = sent.iter().find_map(|event| match event {
        Event::Panel(PanelEvent::Refused { errors, .. }) => Some(errors.clone()),
        _ => None,
    });
    assert_eq!(refused.unwrap()[0].code, ErrorCode::StaleWorkingCopy);
    let id = format!("{PREFIX}{ITEM}");
    let shown = cards(sent);
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].id, id);
    assert_eq!(shown[0].item, ITEM);
    assert_eq!(shown[0].why, CHANGED);
    assert_eq!(shown[0].options.len(), 2);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "extends Area2D\n");
    // Kept on this machine, so a restart keeps what was written.
    let kept = unit.rig.project.root.join(MARKER_DIR).join(TEXTS_FILE);
    assert!(std::fs::read_to_string(&kept).unwrap().contains("mine\\n"));
    // Not a choice: it stays open, saying so.
    settle(&unit, &id, "both");
    assert_eq!(unit.service.panels.texts.read()[&id].why, NOT_A_CHOICE);
    // The file changed again before the choice: open, on its new version.
    std::fs::write(&file, "extends Area3D\n").unwrap();
    settle(&unit, &id, MINE);
    let open = unit.service.panels.texts.read()[&id].clone();
    assert_eq!(open.why, CHANGED_AGAIN);
    assert_eq!(open.now_sha256, sha256_hex(b"extends Area3D\n"));
    // Saved over the version it shows now.
    settle(&unit, &id, MINE);
    assert!(unit.service.panels.texts.read().is_empty());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "mine\n");
    // Keeping the file drops the text; a card no longer open is nothing.
    unit.service.text_refused(ITEM, "other\n");
    unit.service.panel(PanelCommand::Settle {
        conflict: id.clone(),
        choice: THEIRS.to_owned(),
    });
    polywright_testkit::wait_until("the card settled", &mut || {
        unit.service.panels.texts.read().is_empty()
    });
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "mine\n");
    unit.service.settle_text(&id, MINE);
    // A file that went away can't take it: open, saying why.
    unit.service.text_refused(ITEM, "lost\n");
    std::fs::remove_file(&file).unwrap();
    settle(&unit, &id, MINE);
    let why = unit.service.panels.texts.read()[&id].why.clone();
    assert!(why.contains("there is no file scripts/hop.gd"), "{why}");
    unit.service.stop_panels();
}
