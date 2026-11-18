//! The host a drawn panel asks: its model (each kind's schema, policy and
//! items), its bindings resolved by the project's store, and its items'
//! files read as its views ask for them, pictures uploaded to the drawing
//! context the first time and kept for the frames after.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::TextureId;
use panel_egui::{PanelHost, ViewHost};
use panel_spec::raster::Raster;
use panel_spec::slice::{ModelSlice, ViewState};
use panel_spec::{Binding, EditPolicy};
use polywright_context::Store;
use polywright_context::transforms::Transforms;
use polywright_core::worker::{ModelSnapshot, TrackInfo};
use polywright_project_agent::{SceneMedia, StoreMedia};
use serde_json::Value;

/// A picture asked for: uploaded, and its pixels; `None` when the item
/// has none in that slot.
type Shown = Option<(egui::TextureHandle, Arc<Raster>)>;

/// What a panel drawn from a project is given.
pub struct ProjectHost {
    /// The project folder, whose files the items' parts name.
    root: PathBuf,
    /// Its model store.
    store: Arc<Store>,
    /// What views need of the model besides slices.
    model: Arc<ModelSnapshot>,
    /// What resolves bindings' transform steps.
    transforms: Arc<Transforms>,
    /// The panel's named bindings, which a component's binding may name.
    named: BTreeMap<String, Binding>,
    /// The context pictures are uploaded to: the harness's, once it draws.
    ctx: RefCell<Option<egui::Context>>,
    /// Each picture asked for, by item and slot.
    pictures: RefCell<BTreeMap<(String, String), Shown>>,
    /// Each sound's timeline asked for, by item and slot.
    tracks: RefCell<BTreeMap<(String, String), Option<TrackInfo>>>,
}

impl ProjectHost {
    /// A host over the project at `root` with `store`, `model` and
    /// `transforms`, for a panel whose named bindings are `named`.
    pub fn new(
        root: &Path,
        store: Arc<Store>,
        model: Arc<ModelSnapshot>,
        transforms: Arc<Transforms>,
        named: BTreeMap<String, Binding>,
    ) -> Self {
        Self {
            root: root.to_path_buf(),
            store,
            model,
            transforms,
            named,
            ctx: RefCell::new(None),
            pictures: RefCell::default(),
            tracks: RefCell::default(),
        }
    }

    /// Upload pictures to `ctx` from now on: the harness's context, known
    /// once it draws. A picture uploaded to another context is forgotten,
    /// so it is uploaded again to this one.
    pub fn uploading_to(&self, ctx: &egui::Context) {
        let mut known = self.ctx.borrow_mut();
        if known.as_ref().is_some_and(|known| known == ctx) {
            return;
        }
        *known = Some(ctx.clone());
        self.pictures.borrow_mut().clear();
    }

    /// The items' files, read as asked for.
    fn media(&self) -> StoreMedia<'_> {
        StoreMedia::new(&self.root, &self.store)
    }

    /// The picture in `slot` of `item`, read and uploaded now if it hasn't
    /// been; `None` with no context to upload to yet.
    fn picture(&self, item: &str, slot: &str) -> Shown {
        let ctx = self.ctx.borrow().clone()?;
        let key = (item.to_owned(), slot.to_owned());
        let mut pictures = self.pictures.borrow_mut();
        let known = pictures.entry(key).or_insert_with(|| {
            let raster = self.media().picture(item, slot)?;
            let size = [raster.width as usize, raster.height as usize];
            let image = egui::ColorImage::from_rgba_unmultiplied(size, &raster.rgba());
            let texture = ctx.load_texture(
                format!("{item}#{slot}"),
                image,
                egui::TextureOptions::NEAREST,
            );
            Some((texture, Arc::new(raster)))
        });
        known.clone()
    }

    /// The timeline of the sound in `slot` of `item`, read now if it
    /// hasn't been.
    fn track(&self, item: &str, slot: &str) -> Option<TrackInfo> {
        let key = (item.to_owned(), slot.to_owned());
        let mut tracks = self.tracks.borrow_mut();
        let known = tracks
            .entry(key)
            .or_insert_with(|| self.media().track(item, slot));
        known.clone()
    }
}

impl ViewHost for ProjectHost {
    fn kind_schema(&self, kind: &str) -> Option<Value> {
        self.model.kinds.get(kind)?.schema.clone()
    }

    fn kind_extends(&self, kind: &str) -> Option<String> {
        self.model.kinds.get(kind)?.extends.clone()
    }

    fn pickable(
        &self,
        kind: &str,
        filter: &serde_json::Map<String, Value>,
    ) -> std::sync::Arc<Vec<panel_spec::Pick>> {
        self.model.pickable.picks(kind, filter)
    }

    fn pick_misfit(
        &self,
        kind: &str,
        filter: &serde_json::Map<String, Value>,
        key: &str,
    ) -> Option<String> {
        self.model.pickable.misfit(kind, filter, key)
    }

    fn image(&self, item: &str, slot: &str, _max_side: u32) -> Option<TextureId> {
        self.picture(item, slot).map(|(texture, _)| texture.id())
    }

    fn kind_policy(&self, kind: &str) -> EditPolicy {
        self.model
            .kinds
            .get(kind)
            .map_or(EditPolicy::Authored, |view| view.policy)
    }

    fn raster(&self, item: &str, slot: &str) -> Option<Arc<Raster>> {
        self.picture(item, slot).map(|(_, raster)| raster)
    }

    fn image_size(&self, item: &str, slot: &str) -> Option<[u32; 2]> {
        let (_, raster) = self.picture(item, slot)?;
        Some([raster.width, raster.height])
    }

    fn waveform(&self, item: &str, slot: &str, buckets: usize) -> Option<Vec<f32>> {
        self.track(item, slot)?.peaks_in(buckets)
    }

    fn duration_ms(&self, item: &str, slot: &str) -> Option<u64> {
        self.track(item, slot)?.duration_ms
    }
}

impl PanelHost for ProjectHost {
    /// `binding` resolved by the store, its transform steps run; its
    /// empty state says why when it can't be.
    fn resolve(&self, binding: &Binding, state: &ViewState) -> ModelSlice {
        self.transforms
            .resolve(&self.store, binding, state, &self.named)
            .unwrap_or_else(|error| ModelSlice::Empty {
                hint: error.message,
            })
    }
}
