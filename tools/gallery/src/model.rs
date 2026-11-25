//! The panels' model for a scene: a real model store over a throwaway
//! project folder, seeded with kinds and items, with what PolyWright
//! keeps itself (its agents) read in as items of the core kinds the way
//! the worker's store reads them, answering the panel commands the shell
//! sends the way the worker's panel host does (bindings resolved through
//! the store and its transforms, pictures and layers decoded from the
//! folder's files, sounds' timelines).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use leviath_core::mime::MimeRegistry;
use panel_spec::path::ProjectPath;
use panel_spec::slice::{Actor, EditLayer, LayerKind, ModelSlice, Mutation, Origin};
use panel_spec::{Catalog, PanelError};
use polywright_context::ids::ItemId;
use polywright_context::item::{ItemKey, ItemRecord, PartRef};
use polywright_context::kind::animation::files::media_part;
use polywright_context::kind::{KindDef, KindId, leviath_registry};
use polywright_context::store::OnDuplicate;
use polywright_context::testing::Seed;
use polywright_context::transforms::Transforms;
use polywright_context::{Envelope, FsItems, Store};
use polywright_core::item::projected::WithCore;
use polywright_core::specialist::{ProjectSpecialist, SPECIALIST_SCHEMA};
use polywright_core::store::{FsStateStore, StateStore};
use polywright_core::worker::{
    ConflictCard, DecodedImage, HostedPanel, KindView, ModelSnapshot, PanelCommand, PanelEvent,
    Picks, TrackInfo,
};
use serde_json::{Map, Value};

use crate::art;

/// A seeded model and the folder its files live in.
pub struct Model {
    /// The project folder, removed when the model is dropped.
    temp: tempfile::TempDir,
    /// What PolyWright keeps of the project itself (its agents), read
    /// into the store as items of the core kinds.
    state: Arc<dyn StateStore>,
    /// The store.
    pub store: Store,
    /// The mime types parts are described with.
    registry: MimeRegistry,
    /// The transforms bindings resolve with (no heavy runner: a heavy step
    /// with nothing made yet is pending).
    transforms: Transforms,
    /// Bindings whose text contains one of these answer pending, for a
    /// scene that shows a slice still on its way.
    pub pending: BTreeSet<String>,
    /// Open conflicts, for the decision cards.
    pub conflicts: Vec<ConflictCard>,
}

impl Model {
    /// A model with `kinds` (each YAML, as `.polywright/kinds/` holds them).
    pub fn new(kinds: &[&str]) -> Self {
        let temp = tempfile::tempdir().expect("a temporary folder");
        let items = FsItems::new(temp.path());
        std::fs::create_dir_all(items.dir()).expect("the store's folder");
        for text in kinds {
            let kind: KindDef = panel_spec::yaml::from_yaml(text).expect("a kind");
            items.save_kind(&kind).expect("a kind saved");
        }
        let state: Arc<dyn StateStore> = Arc::new(FsStateStore::new(temp.path()));
        let registry = leviath_registry(&BTreeMap::new()).expect("the built-in mime registry");
        let store = Store::new(Arc::new(WithCore::new(
            Arc::clone(&state),
            registry.clone(),
        )));
        Self {
            temp,
            state,
            store,
            registry,
            transforms: Transforms::new(Catalog::builtin()),
            pending: BTreeSet::new(),
            conflicts: Vec::new(),
        }
    }

    /// Apply `mutation` as the user, from the panel; a refusal is a broken
    /// fixture.
    pub fn apply(&self, mutation: Mutation) {
        let what = format!("{mutation:?}");
        let envelope = Envelope::new(
            mutation,
            Actor::User,
            Origin::Panel {
                id: "gallery".to_owned(),
            },
        )
        .on_duplicate(OnDuplicate::CreateAnyway);
        if let Err(refusal) = self.store.apply(envelope) {
            panic!("the gallery's model refused {what}: {refusal}");
        }
    }

    /// Make `kind/id` with `fields` (a JSON object).
    pub fn create(&self, kind: &str, id: &str, fields: Value) {
        let fields: Map<String, Value> = fields.as_object().cloned().unwrap_or_default();
        self.apply(Mutation::CreateItem {
            kind: kind.to_owned(),
            id: Some(id.to_owned()),
            fields,
        });
    }

    /// Make the agent `id`, named `name`, the way PolyWright keeps one: a
    /// project specialist saved to the project, read as an `agent` item
    /// a panel shows and never changes.
    pub fn agent(&self, id: &str, name: &str, description: &str) {
        let specialist = ProjectSpecialist {
            schema: SPECIALIST_SCHEMA,
            id: id.to_owned(),
            name: name.to_owned(),
            description: description.to_owned(),
            read_only: false,
            focus: None,
            needs: Vec::new(),
            consumes: Vec::new(),
            produces: Vec::new(),
            regions: Vec::new(),
            route: None,
            model_reason: String::new(),
            graph: serde_json::json!({}),
            stages: Vec::new(),
            roles: Vec::new(),
            created_at: polywright_core::clock::Timestamp::now(),
        };
        self.state
            .save_specialist(&specialist)
            .expect("the gallery's agent saved");
    }

    /// Write `bytes` to the project file `path`.
    pub fn file(&self, path: &str, bytes: &[u8]) {
        let full = self.temp.path().join(path);
        std::fs::create_dir_all(full.parent().expect("a folder")).expect("a folder made");
        std::fs::write(full, bytes).expect("a file written");
    }

    /// Write `bytes` to `path` and make it `item`'s `slot`.
    pub fn asset(&self, item: &str, slot: &str, path: &str, bytes: &[u8]) {
        self.file(path, bytes);
        self.apply(Mutation::SetAsset {
            item: item.to_owned(),
            slot: slot.to_owned(),
            path: path.to_owned(),
        });
    }

    /// Make the sprite `id` with `fields`, its `sprite` part `files` (each
    /// `(path, bytes)`: the index, its key pose and the sheet it names), as
    /// an agent lands one: all recorded in the one slot, in that order.
    pub fn sprite(&self, id: &str, fields: Value, files: Vec<(&str, Vec<u8>)>) {
        let kind = KindId::new("sprite").expect("a kind id");
        let mut record = ItemRecord::new(kind, ItemId(id.to_owned()));
        record.fields = fields.as_object().cloned().unwrap_or_default();
        for (path, bytes) in files {
            self.file(path, &bytes);
            let path = ProjectPath::new(path).expect("a project path");
            record
                .parts
                .push(PartRef::detect("sprite", path, bytes, &self.registry));
        }
        self.store
            .backend()
            .save_item(&record)
            .expect("the gallery's sprite saved");
    }

    /// Link `from` to `to` by `link`.
    pub fn link(&self, from: &str, link: &str, to: &str) {
        self.apply(Mutation::AddLink {
            from: from.to_owned(),
            link: link.to_owned(),
            to: to.to_owned(),
        });
    }

    /// Paint `ops` (stroke ops, as `ctl.pixel_edit` writes them) in a new
    /// layer `id` of `item`'s `slot`.
    pub fn strokes(&self, item: &str, slot: &str, id: &str, ops: Value) {
        self.apply(Mutation::AddEditLayer {
            item: item.to_owned(),
            slot: slot.to_owned(),
            layer: EditLayer {
                id: id.to_owned(),
                kind: LayerKind::Strokes,
                payload: serde_json::json!({ "ops": ops }),
                visible: true,
            },
        });
    }

    /// The file `item`'s `slot` changed on disk to `bytes`: its working
    /// copy goes stale, as the file watcher would mark it.
    pub fn edited_outside(&self, item: &str, slot: &str, bytes: &[u8]) {
        let path = self.part_path(item, slot).expect("the part's file");
        self.file(&path, bytes);
        self.store
            .mark_stale_if_changed(item, slot)
            .expect("marked stale");
    }

    /// The project-relative file of `item`'s `slot`.
    fn part_path(&self, item: &str, slot: &str) -> Option<String> {
        let key = ItemKey::parse(item).ok()?;
        let record = self.store.backend().load_item(&key).ok()??;
        record
            .parts
            .iter()
            .find(|part: &&PartRef| part.slot == slot)
            .map(|part| part.path.to_string())
    }

    /// What views need of the model besides slices, as the worker sends
    /// it.
    pub fn snapshot(&self) -> ModelSnapshot {
        let mut snapshot = ModelSnapshot::default();
        let catalog = self.store.catalog().unwrap_or_default();
        for def in catalog.kinds() {
            let view = KindView {
                schema: catalog.view_schema(def.id.as_str()),
                policy: def.policy,
                extends: def.extends.as_ref().map(ToString::to_string),
            };
            snapshot.kinds.insert(def.id.to_string(), view);
        }
        let records = self.store.backend().load_all_items().unwrap_or_default();
        snapshot.pickable = Picks::new(catalog, &records);
        snapshot.conflicts = self.conflicts.clone();
        snapshot
    }

    /// The panel `yaml` as the worker lists it: parsed and checked against
    /// the catalog and this model.
    pub fn hosted(&self, yaml: &str) -> HostedPanel {
        match panel_spec::parse_panel(yaml) {
            Ok(spec) => {
                let errors = panel_spec::validate(&spec, &Catalog::builtin(), &self.store);
                HostedPanel {
                    id: spec.panel_id.clone(),
                    title: spec.title.clone(),
                    spec: Some(Arc::new(spec)),
                    errors,
                    saved: None,
                    can_update: false,
                }
            }
            Err(error) => {
                let error: PanelError = error;
                HostedPanel {
                    id: "broken".to_owned(),
                    title: "Broken".to_owned(),
                    spec: None,
                    errors: vec![error],
                    saved: None,
                    can_update: false,
                }
            }
        }
    }

    /// The workspace's panel `view` as the worker lists it, under its own
    /// id and title.
    pub fn hosted_view(&self, view: &polywright_core::workspace::ViewSpec) -> HostedPanel {
        let text = serde_json::to_string(&view.doc).unwrap_or_default();
        HostedPanel {
            id: view.id.clone(),
            title: view.title.clone(),
            ..self.hosted(&text)
        }
    }

    /// What the worker answers `command` with.
    pub fn answer(&self, command: &PanelCommand) -> Vec<PanelEvent> {
        match command {
            PanelCommand::Resolve { panel, requests }
            | PanelCommand::Refresh { panel, requests } => {
                let slices = requests
                    .iter()
                    .map(|request| {
                        let text = request.binding.to_value().to_string();
                        let slice = if self.pending.iter().any(|p| text.contains(p.as_str())) {
                            ModelSlice::Pending
                        } else {
                            self.transforms
                                .resolve(
                                    &self.store,
                                    &request.binding,
                                    &request.state,
                                    &BTreeMap::new(),
                                )
                                .unwrap_or_else(|error| ModelSlice::Empty {
                                    hint: error.message,
                                })
                        };
                        (request.key.clone(), slice)
                    })
                    .collect();
                // The gallery answers from its own store as it is now, so every
                // answer is as new as the last.
                vec![PanelEvent::Slices {
                    panel: panel.clone(),
                    slices,
                    generation: 0,
                }]
            }
            PanelCommand::LoadPicture {
                panel,
                item,
                slot,
                sha256,
            } => vec![PanelEvent::Picture {
                panel: panel.clone(),
                item: item.clone(),
                slot: slot.clone(),
                sha256: sha256.clone(),
                picture: self.picture(item, slot),
            }],
            PanelCommand::LoadFrame {
                panel,
                item,
                slot,
                at_ms,
                sha256,
            } => vec![PanelEvent::Frame {
                panel: panel.clone(),
                item: item.clone(),
                slot: slot.clone(),
                at_ms: *at_ms,
                sha256: sha256.clone(),
                // A document's frame is its page, a second a page.
                picture: Ok(decoded(&match self.is_paged(item, slot) {
                    true => art::page(*at_ms / panel_spec::address::PAGE_MS),
                    false => art::video_frame(*at_ms),
                })),
            }],
            PanelCommand::LoadLayer {
                panel,
                item,
                slot,
                layer,
            } => {
                let picture = self
                    .store
                    .layers(item, slot)
                    .ok()
                    .and_then(|layers| layers.into_iter().find(|one| one.id == *layer))
                    .ok_or_else(|| format!("no layer {layer}"))
                    .and_then(|one| {
                        self.store
                            .layer_picture(&one)
                            .map_err(|refusal| refusal.to_string())
                    })
                    .map(|raster| DecodedImage {
                        width: raster.width,
                        height: raster.height,
                        rgba: raster.pixels.iter().flatten().copied().collect(),
                    });
                vec![PanelEvent::Layer {
                    panel: panel.clone(),
                    item: item.clone(),
                    slot: slot.clone(),
                    layer: layer.clone(),
                    picture,
                }]
            }
            PanelCommand::LoadTrack {
                panel,
                item,
                slot,
                sha256,
            } => vec![PanelEvent::Track {
                panel: panel.clone(),
                item: item.clone(),
                slot: slot.clone(),
                sha256: sha256.clone(),
                track: Ok(TrackInfo {
                    duration_ms: Some(art::SOUND_MS),
                    peaks: art::peaks(item),
                    sound: None,
                }),
            }],
            _ => Vec::new(),
        }
    }

    /// Whether the file in `slot` of `item` is a paged document, by its
    /// name.
    fn is_paged(&self, item: &str, slot: &str) -> bool {
        let record = ItemKey::parse(item)
            .ok()
            .and_then(|key| self.store.backend().load_item(&key).ok().flatten());
        record.is_some_and(|record| {
            media_part(Some(self.temp.path()), &record, slot)
                .is_some_and(|at| record.parts[at].path.as_str().ends_with(".pdf"))
        })
    }

    /// `item`'s `slot` decoded from its file, the address read as the
    /// worker reads it ([`media_part`]): a bare slot is the sheet its index
    /// names, `slot#n` the `n`th file.
    fn picture(&self, item: &str, slot: &str) -> Result<DecodedImage, String> {
        let missing = || format!("{item}'s {slot} isn't made yet.");
        let key = ItemKey::parse(item).map_err(|_| missing())?;
        let record = self
            .store
            .backend()
            .load_item(&key)
            .ok()
            .flatten()
            .ok_or_else(missing)?;
        let at = media_part(Some(self.temp.path()), &record, slot).ok_or_else(missing)?;
        let path = record.parts[at].path.to_string();
        let bytes = std::fs::read(self.temp.path().join(&path)).map_err(|e| e.to_string())?;
        let image = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
        Ok(decoded(&image.to_rgba8()))
    }
}

/// `image`'s pixels as the worker hands them over.
pub fn decoded(image: &image::RgbaImage) -> DecodedImage {
    DecodedImage {
        width: image.width(),
        height: image.height(),
        rgba: image.as_raw().as_slice().into(),
    }
}
