//! The shared bench every test draws through: an in-memory fake host, the
//! plan's Brand Assets spec, and harnesses for a whole panel and for one
//! view.

use std::collections::BTreeMap;
use std::sync::Arc;

use egui::TextureId;
use egui_kittest::Harness;
use panel_spec::binding::ItemRef;
use panel_spec::model::MemoryModel;
use panel_spec::raster::Raster;
use panel_spec::slice::{
    LogEntry, ModelSlice, Mutation, PartStatus, SliceItem, SlicePart, ViewState,
};
use panel_spec::{
    Actor, Binding, Catalog, EditPolicy, KindInfo, Origin, Shape, Source, parse_panel,
    presets::PresetLayers,
};
use serde_json::{Map, Value, json};

use crate::host::{FrameOutput, PanelHost};
use crate::panel::PanelView;
use crate::registry::Registry;
use crate::theme::Theme;
use crate::view::{
    ComponentState, Props, ViewComponent, ViewCx, ViewHost, ViewNeeds, ViewResponse,
};

mod arranged_lists;
mod chart_fit;
pub(crate) mod contracts;
mod diagram_height;
mod map_starts;
mod master_detail;
mod media_fill;
pub(crate) mod media_panels;
mod overflow;
mod panel_fit;
mod part_dragged;
mod room_sizing;
mod run13_layouts;
mod stable_layout;
mod tile_maps;
mod tile_names;
mod tile_sets;

/// The plan's Brand Assets panel, with a card where the image canvas goes
/// (the media views come later).
pub(crate) const BRAND: &str = r#"
panel_id: brand-assets
title: "Brand Assets"
layout: { template: browser, list: assets, detail: [preview, details] }
selections:
  asset: { kind: brand_asset, cardinality: one, default: first }
header:
  - component: view.agent_status
    bind: { item: "agent/brand-asset-maker" }
  - controllers: [{ pack: ctl.create, kind: brand_asset, select: asset }]
components:
  - slot: assets
    component: view.table
    bind: { items: [brand_asset] }
    props: { columns: [title, type, rights_notes, "part_status:content"] }
    controllers: [{ pack: ctl.select, into: asset }]
  - slot: preview
    component: view.item_card
    bind: { item: $asset }
    controllers: [{ pack: ctl.invoke, agent: brand-asset-maker, prompt: "Change {{item.title}}{{#item.rights_notes}} ({{item.rights_notes}}){{/item.rights_notes}}" }]
  - slot: details
    component: view.field_grid
    bind: { item: $asset }
    controllers: [ctl.field_edit]
"#;

/// An item with `fields` (a JSON object).
pub(crate) fn item(kind: &str, id: &str, fields: Value) -> SliceItem {
    let mut item = SliceItem::new(kind, id);
    if let Value::Object(map) = fields {
        item.fields = map;
    }
    item
}

/// The kind schema of a brand asset.
pub(crate) fn brand_schema() -> Value {
    json!({
        "type": "object",
        "required": ["title", "type"],
        "properties": {
            "title": {"type": "string"},
            "type": {"enum": ["logo", "photo", "icon"]},
            "rights_notes": {"type": "string", "format": "textarea"},
            "tags": {"type": "array", "items": {"enum": ["web", "print"]}},
            "approved": {"type": "boolean"},
            "weight": {"type": "integer", "minimum": 0, "maximum": 10, "x-widget": "slider"}
        }
    })
}

/// An in-memory host: items, schemas, tombstones, a log and pictures.
#[derive(Default)]
pub(crate) struct FakeHost {
    pub items: BTreeMap<String, SliceItem>,
    pub schemas: BTreeMap<String, Value>,
    /// The kind each kind extends.
    pub extends: BTreeMap<String, String>,
    pub tombstones: BTreeMap<String, String>,
    pub log: Vec<LogEntry>,
    pub images: BTreeMap<String, TextureId>,
    pub policies: BTreeMap<String, EditPolicy>,
    pub pending: bool,
    /// Decoded pictures, by item key.
    pub rasters: BTreeMap<String, Arc<Raster>>,
    /// Decoded image layers, by layer id.
    pub layer_rasters: BTreeMap<String, Arc<Raster>>,
    /// True picture sizes, by item key.
    pub sizes: BTreeMap<String, [u32; 2]>,
    /// Waveforms, by item key.
    pub waves: BTreeMap<String, Vec<f32>>,
    /// Lengths, by item key.
    pub durations: BTreeMap<String, u64>,
    /// Surface frames, by source.
    pub frames: BTreeMap<String, TextureId>,
    /// Where each frame asked for was in its source, in order.
    pub frames_at: std::cell::RefCell<Vec<u64>>,
    /// The videos whose frames can't be read, by source.
    pub frames_failed: std::collections::BTreeSet<String>,
    /// Where the buttons' work stands.
    pub actions: Vec<panel_spec::Action>,
    /// Where each agent stands by its newest task.
    pub agents: BTreeMap<String, panel_spec::ActionState>,
    /// The title of each agent's newest task.
    pub agent_tasks: BTreeMap<String, String>,
    /// Why each agent that can't run can't.
    pub unavailable: BTreeMap<String, String>,
    /// What the worker holds, when the host answers for pictures the way
    /// it does ([`FakeHost::worker`]): the size of each picture it can
    /// decode, by project path.
    pub worker: Option<BTreeMap<String, [u32; 2]>>,
    /// The sounds and videos views asked about, as `item@slot`, in order.
    pub timed: std::cell::RefCell<Vec<String>>,
    /// The pictures views drew, as `item@slot`, in order.
    pub asked: std::cell::RefCell<Vec<String>>,
    /// What is heard of each instance's sound, by instance.
    pub heard: std::cell::RefCell<BTreeMap<String, crate::playback::Heard>>,
    /// Why each instance's sound can't be heard, by instance.
    pub notes: BTreeMap<String, String>,
}

impl FakeHost {
    /// The Brand Assets model: three assets and the agent.
    pub fn brand() -> Self {
        let mut host = FakeHost::default();
        host.schemas.insert("brand_asset".into(), brand_schema());
        let mut shore = item(
            "brand_asset",
            "honolulu",
            json!({"title": "Honolulu shoreline reference", "type": "photo",
                   "rights_notes": "Licensed for 2026", "tags": ["web"], "weight": 3}),
        );
        shore.parts.push(SlicePart {
            slot: "content".into(),
            path: Some("assets/honolulu.png".into()),
            mime: Some("image/png".into()),
            status: PartStatus::Made,
            ..SlicePart::default()
        });
        let logo = item(
            "brand_asset",
            "logo",
            json!({"title": "Primary logo", "type": "logo", "rights_notes": "Ours"}),
        );
        let icon = item(
            "brand_asset",
            "icon",
            json!({"title": "App icon", "type": "icon", "rights_notes": "Ours"}),
        );
        let agent = item(
            "agent",
            "brand-asset-maker",
            json!({"name": "Brand Asset Maker", "status": "ready", "now": "Waiting for a request"}),
        );
        for one in [shore, logo, icon, agent] {
            host.items.insert(one.key.clone(), one);
        }
        host
    }

    /// Apply a mutation the way a store would, for the cases that follow
    /// one through.
    pub fn apply(&mut self, mutation: &Mutation) {
        match mutation {
            Mutation::SetField { item, path, value } => {
                if let Some(one) = self.items.get_mut(item) {
                    one.fields
                        .insert(path.trim_start_matches('/').to_owned(), value.clone());
                    one.version += 1;
                }
            }
            Mutation::CreateItem { kind, id, fields } => {
                let id = id
                    .clone()
                    .unwrap_or_else(|| format!("new-{}", self.items.len()));
                let mut made = SliceItem::new(kind, &id);
                made.fields = fields.clone();
                self.items.insert(made.key.clone(), made);
            }
            Mutation::DeleteItem { item } => {
                self.items.remove(item);
            }
            Mutation::AddEditLayer { item, slot, layer } => {
                self.working(item, slot, |working| {
                    working.layers.push(panel_spec::slice::LayerInfo {
                        id: layer.id.clone(),
                        kind: layer.kind,
                        actor: panel_spec::Actor::User,
                        visible: layer.visible,
                        payload: layer.payload.clone(),
                    });
                });
            }
            Mutation::UpdateLayer {
                item,
                slot,
                layer,
                payload,
            } => {
                self.working(item, slot, |working| {
                    for one in &mut working.layers {
                        if one.id == *layer {
                            one.payload = payload.clone();
                        }
                    }
                });
            }
            _ => {}
        }
    }

    /// Change the working copy of `slot` of `item`, bumping its version.
    fn working(
        &mut self,
        item: &str,
        slot: &str,
        change: impl FnOnce(&mut panel_spec::slice::WorkingInfo),
    ) {
        let one = self.items.get_mut(item).expect("the item is there");
        // `tiles#3` is the third file of `tiles`, as the store reads it.
        let (slot, place) = panel_spec::slice::split_slot(slot);
        let part = one
            .parts
            .iter_mut()
            .filter(|part| part.slot == slot)
            .nth(place.unwrap_or(1) - 1)
            .expect("the part is there");
        change(part.working.get_or_insert_with(Default::default));
        one.version += 1;
    }

    /// The project path the worker opens for the address `slot` of `item`:
    /// the file the item's own slice shows there ([`SliceItem::media_part`],
    /// the one reading of an address), and its size when it is a picture
    /// the worker decodes. `None` when the host answers by maps instead.
    fn opened(&self, item: &str, slot: &str) -> Option<(Option<String>, Option<[u32; 2]>)> {
        let pictures = self.worker.as_ref()?;
        let path = self
            .items
            .get(item)
            .and_then(|one| one.media_part(slot))
            .and_then(|part| part.path.clone());
        let size = path.as_ref().and_then(|path| pictures.get(path)).copied();
        Some((path, size))
    }

    /// What `map` holds for the file in `slot` of `item`: under
    /// `item@slot`, else under the item alone.
    fn of<T: Clone>(map: &BTreeMap<String, T>, item: &str, slot: &str) -> Option<T> {
        map.get(&format!("{item}@{slot}"))
            .or_else(|| map.get(item))
            .cloned()
    }

    /// The key an item reference names, given the selections.
    fn key_of(&self, reference: &ItemRef, state: &ViewState) -> Option<String> {
        match reference {
            ItemRef::Key(key) => Some(key.clone()),
            ItemRef::Selection(name) => state.selected(name).first().cloned(),
            ItemRef::Linked { selection, link } => {
                let from = self.items.get(state.selected(selection).first()?)?;
                from.refs.get(link)?.first().cloned()
            }
        }
    }
}

/// Whether `item` matches `filter`: each field equal to the value, or one
/// of a list; the model's matching, simply.
fn fake_takes(item: &SliceItem, filter: &Map<String, Value>) -> bool {
    filter.iter().all(|(field, want)| {
        let got = item.fields.get(field);
        let listed = want.as_array().map(Vec::as_slice).unwrap_or_default();
        got == Some(want) || got.is_some_and(|got| listed.contains(got))
    })
}

impl ViewHost for FakeHost {
    fn kind_schema(&self, kind: &str) -> Option<Value> {
        self.schemas.get(kind).cloned()
    }

    fn kind_extends(&self, kind: &str) -> Option<String> {
        self.extends.get(kind).cloned()
    }

    fn pickable(&self, kind: &str, filter: &Map<String, Value>) -> Arc<Vec<panel_spec::Pick>> {
        let picks = self
            .items
            .values()
            .filter(|item| item.kind == kind)
            .map(|item| panel_spec::Pick {
                key: item.key.clone(),
                label: crate::views::item_title(item),
                takes: fake_takes(item, filter),
            });
        Arc::new(picks.collect())
    }

    fn pick_misfit(&self, _kind: &str, filter: &Map<String, Value>, key: &str) -> Option<String> {
        let item = self.items.get(key)?;
        let label = crate::views::item_title(item);
        (!fake_takes(item, filter)).then(|| format!("{label} isn't one it takes"))
    }

    fn image(&self, item: &str, slot: &str, _max_side: u32) -> Option<TextureId> {
        self.asked.borrow_mut().push(format!("{item}@{slot}"));
        match self.opened(item, slot) {
            Some((_, size)) => size.map(|_| TextureId::Managed(0)),
            None => Self::of(&self.images, item, slot),
        }
    }

    fn kind_policy(&self, kind: &str) -> EditPolicy {
        self.policies.get(kind).copied().unwrap_or_default()
    }

    fn raster(&self, item: &str, slot: &str) -> Option<Arc<Raster>> {
        Self::of(&self.rasters, item, slot)
    }

    fn layer_raster(&self, _item: &str, _slot: &str, layer: &str) -> Option<Arc<Raster>> {
        self.layer_rasters.get(layer).cloned()
    }

    fn frames_failed(&self, item: &str, _slot: &str) -> bool {
        self.frames_failed.contains(item)
    }

    fn image_failure(&self, item: &str, slot: &str) -> Option<String> {
        let (path, size) = self.opened(item, slot)?;
        let path = path.filter(|_| size.is_none())?;
        Some(format!("{path} isn't a picture PolyWright shows."))
    }

    fn image_size(&self, item: &str, slot: &str) -> Option<[u32; 2]> {
        match self.opened(item, slot) {
            Some((_, size)) => size,
            None => Self::of(&self.sizes, item, slot),
        }
    }

    fn waveform(&self, item: &str, _slot: &str, buckets: usize) -> Option<Vec<f32>> {
        let wave = self.waves.get(item)?;
        if wave.is_empty() {
            return Some(Vec::new());
        }
        Some((0..buckets).map(|at| wave[at % wave.len()]).collect())
    }

    fn duration_ms(&self, item: &str, slot: &str) -> Option<u64> {
        self.timed.borrow_mut().push(format!("{item}@{slot}"));
        self.durations.get(item).copied()
    }

    fn heard(&self, instance: &str) -> Option<crate::playback::Heard> {
        self.heard.borrow().get(instance).copied()
    }

    fn playback_note(&self, instance: &str) -> Option<String> {
        self.notes.get(instance).cloned()
    }

    fn frame(&self, request: &crate::view::FrameRequest<'_>) -> Option<TextureId> {
        let slot = request.slot.unwrap_or_default();
        self.timed
            .borrow_mut()
            .push(format!("{}@{slot}", request.source));
        self.frames_at.borrow_mut().push(request.position_ms);
        self.frames.get(request.source).copied()
    }

    fn actions(&self) -> &[panel_spec::Action] {
        &self.actions
    }

    fn agent_state(&self, agent: &str) -> Option<panel_spec::ActionState> {
        self.agents.get(agent).cloned()
    }

    fn agent_last_task(&self, agent: &str) -> Option<String> {
        self.agent_tasks.get(agent).cloned()
    }

    fn agent_unavailable(&self, agent: &str) -> Option<String> {
        self.unavailable.get(agent).cloned()
    }

    fn command_unavailable(&self, command: &str) -> Option<String> {
        self.unavailable.get(command).cloned()
    }
}

impl PanelHost for FakeHost {
    fn resolve(&self, binding: &Binding, state: &ViewState) -> ModelSlice {
        if self.pending {
            return ModelSlice::Pending;
        }
        let missing = |what: &str| ModelSlice::Empty {
            hint: format!("{what} is not there"),
        };
        match &binding.source {
            Source::Item(reference) => {
                let Some(key) = self.key_of(reference, state) else {
                    return missing("That item");
                };
                match (self.items.get(&key), &binding.asset) {
                    (Some(item), Some(slot)) => ModelSlice::Asset {
                        item: item.clone(),
                        slot: slot.clone(),
                    },
                    (Some(item), None) => ModelSlice::Item { item: item.clone() },
                    (None, _) => missing(&key),
                }
            }
            Source::Items { kind, filter } => {
                // The items its links must point at (`{beat: $beat}`).
                let pointed: Vec<(&String, String)> = filter
                    .iter()
                    .filter_map(|(link, want)| {
                        let to = panel_spec::binding::pointed_at(want)?;
                        Some((link, self.key_of(&to, state)?))
                    })
                    .collect();
                let points = |item: &&SliceItem| {
                    let has = |(link, key): &(&String, String)| {
                        item.refs.get(*link).is_some_and(|to| to.contains(key))
                    };
                    pointed.iter().all(has)
                };
                ModelSlice::Collection {
                    items: self
                        .items
                        .values()
                        .filter(|item| &item.kind == kind)
                        .filter(points)
                        .cloned()
                        .collect(),
                }
            }
            Source::Linked { from, link } => {
                let Some(key) = self.key_of(from, state) else {
                    return missing("That item");
                };
                let targets = self
                    .items
                    .get(&key)
                    .and_then(|item| item.refs.get(link))
                    .cloned()
                    .unwrap_or_default();
                ModelSlice::Collection {
                    items: targets
                        .iter()
                        .filter_map(|target| self.items.get(target).cloned())
                        .collect(),
                }
            }
            Source::Field { item, path } => {
                let Some(key) = self.key_of(item, state) else {
                    return missing("That item");
                };
                let value = self
                    .items
                    .get(&key)
                    .and_then(|found| crate::fields::lookup(&found.fields, path))
                    .cloned()
                    .unwrap_or(Value::Null);
                ModelSlice::Field {
                    item: key,
                    path: path.clone(),
                    value,
                }
            }
            Source::Log(_) => ModelSlice::Log {
                entries: self.log.clone(),
            },
            Source::Selection(name) => ModelSlice::Collection {
                items: state
                    .selected(name)
                    .iter()
                    .filter_map(|key| self.items.get(key).cloned())
                    .collect(),
            },
            Source::Named(_) => missing("That binding"),
        }
    }

    fn tombstone(&self, key: &str) -> Option<String> {
        self.tombstones.get(key).cloned()
    }
}

/// A panel under test, its host, and every frame that asked for something.
pub(crate) struct Bench {
    pub view: PanelView,
    pub host: FakeHost,
    pub frames: Vec<FrameOutput>,
}

impl Bench {
    /// Everything the frames asked for, merged.
    pub fn taken(&mut self) -> FrameOutput {
        let mut all = FrameOutput::default();
        for frame in std::mem::take(&mut self.frames) {
            all.submissions.extend(frame.submissions);
            all.invokes.extend(frame.invokes);
            all.runs.extend(frame.runs);
            all.stops.extend(frame.stops);
            all.rechecks.extend(frame.rechecks);
            all.refreshes.extend(frame.refreshes);
            all.errors.extend(frame.errors);
            all.selections_changed.extend(frame.selections_changed);
            all.opens.extend(frame.opens);
            all.open_files.extend(frame.open_files);
            all.state_changed |= frame.state_changed;
        }
        all
    }
}

/// A view of `yaml` with the built-in catalog, presets and renderers.
pub(crate) fn view_of(yaml: &str, saved: Option<ViewState>) -> PanelView {
    view_with(yaml, saved, Registry::builtin())
}

/// A view of `yaml` with `registry`.
pub(crate) fn view_with(yaml: &str, saved: Option<ViewState>, registry: Registry) -> PanelView {
    let spec = parse_panel(yaml).expect("the test spec parses");
    PanelView::new(
        spec,
        Arc::new(Catalog::builtin()),
        PresetLayers::builtin_ref(),
        Arc::new(registry),
        saved,
    )
}

/// The Brand Assets panel.
pub(crate) fn brand_view(saved: Option<ViewState>) -> PanelView {
    view_of(BRAND, saved)
}

/// The model the Brand Assets spec is validated against.
pub(crate) fn brand_model() -> MemoryModel {
    let text = || Shape::Text;
    MemoryModel::new()
        .with_kind(
            "brand_asset",
            KindInfo::new(Shape::record([
                ("title", text()),
                (
                    "type",
                    Shape::Enum(vec!["photo".into(), "logo".into(), "icon".into()]),
                ),
                ("rights_notes", text()),
            ]))
            .part("content", "image/*"),
        )
        .with_kind("agent", KindInfo::new(Shape::record([("name", text())])))
        .with_item("agent/brand-asset-maker")
}

/// A harness of `size` drawing `view` against `host`.
pub(crate) fn panel_harness(
    view: PanelView,
    host: FakeHost,
    size: egui::Vec2,
) -> Harness<'static, Bench> {
    let mut harness = Harness::builder()
        .with_size(size)
        .with_max_steps(64)
        .build_ui_state(
            |ui, bench: &mut Bench| {
                let out = bench.view.show(ui, &bench.host);
                if !out.is_quiet() {
                    bench.frames.push(out);
                }
            },
            Bench {
                view,
                host,
                frames: Vec::new(),
            },
        );
    harness.run_ok();
    harness
}

/// A harness of the usual size.
pub(crate) fn brand_harness() -> Harness<'static, Bench> {
    panel_harness(
        brand_view(None),
        FakeHost::brand(),
        egui::vec2(1000.0, 800.0),
    )
}

/// One view under test: what it was drawn with, and what it reported.
pub(crate) struct ViewBench {
    pub slice: ModelSlice,
    pub props: Map<String, Value>,
    pub needs: ViewNeeds,
    pub host: FakeHost,
    pub selected: Vec<String>,
    pub state: ComponentState,
    pub responses: Vec<ViewResponse>,
    pub region: Option<panel_spec::slice::Region>,
    pub playback: panel_spec::slice::Playback,
    pub fill: bool,
    /// Its pane's share of the first screen, when it has one.
    pub screen: Option<f32>,
    /// The items the view's item links to, when it draws from them.
    pub linked: Option<ModelSlice>,
    /// The kind its binding names.
    pub kind: Option<String>,
}

impl ViewBench {
    /// A bench drawing `slice` with no props, no needs.
    pub fn new(slice: ModelSlice) -> Self {
        Self {
            slice,
            props: Map::new(),
            needs: ViewNeeds::default(),
            host: FakeHost::brand(),
            selected: Vec::new(),
            state: Value::Null,
            responses: Vec::new(),
            region: None,
            playback: Default::default(),
            fill: false,
            screen: None,
            linked: None,
            kind: None,
        }
    }

    /// With props from a JSON object.
    pub fn props(mut self, props: Value) -> Self {
        if let Value::Object(map) = props {
            self.props = map;
        }
        self
    }
}

/// A harness drawing `view` through a bench.
pub(crate) fn view_harness(
    view: impl ViewComponent + 'static,
    bench: ViewBench,
    size: egui::Vec2,
) -> Harness<'static, ViewBench> {
    let theme = Theme::default();
    let mut harness = Harness::builder()
        .with_size(size)
        .with_max_steps(64)
        .build_ui_state(
            move |ui, bench: &mut ViewBench| {
                let cx = ViewCx {
                    theme: &theme,
                    host: &bench.host,
                    id: egui::Id::unique("view"),
                    needs: &bench.needs,
                    selected: &bench.selected,
                    empty_hint: "Nothing here",
                    region: bench.region.as_ref(),
                    playback: bench.playback,
                    linked: bench.linked.as_ref(),
                    fill: bench.fill,
                    alone: bench.fill,
                    screen: bench.screen,
                    kind: bench.kind.as_deref(),
                };
                let props = Props::new(&bench.props);
                let response = view.render(ui, &cx, &bench.slice, &props, &mut bench.state);
                bench.responses.push(response);
            },
            bench,
        );
    harness.run_ok();
    harness
}

/// A harness drawing `draw` into a `size` window with `state`.
pub(crate) fn ui_harness<S: 'static>(
    state: S,
    size: egui::Vec2,
    mut draw: impl FnMut(&mut egui::Ui, &mut S) + 'static,
) -> Harness<'static, S> {
    let mut harness = Harness::builder()
        .with_size(size)
        .with_max_steps(64)
        .build_ui_state(move |ui, state: &mut S| draw(ui, state), state);
    harness.run_ok();
    harness
}

/// A collection slice of the brand assets.
pub(crate) fn brand_collection() -> ModelSlice {
    let host = FakeHost::brand();
    ModelSlice::Collection {
        items: host
            .items
            .values()
            .filter(|item| item.kind == "brand_asset")
            .cloned()
            .collect(),
    }
}

/// One brand asset as a slice.
pub(crate) fn brand_item(id: &str) -> ModelSlice {
    ModelSlice::Item {
        item: FakeHost::brand().items[&format!("brand_asset/{id}")].clone(),
    }
}

/// Finding the input that holds a value (a label can say the same text).
pub(crate) trait Inputs {
    /// The input whose value is `value`, if there is one.
    fn text_input<'a>(&'a self, value: &'a str) -> Option<egui_kittest::Node<'a>>;

    /// The input whose value is `value`.
    fn get_text_input<'a>(&'a self, value: &'a str) -> egui_kittest::Node<'a> {
        self.text_input(value)
            .unwrap_or_else(|| panic!("no input holds {value:?}"))
    }
}

impl<S> Inputs for Harness<'static, S> {
    fn text_input<'a>(&'a self, value: &'a str) -> Option<egui_kittest::Node<'a>> {
        use egui_kittest::kittest::{NodeT, Queryable};
        self.query_all_by_value(value).find(|node| {
            matches!(
                node.accesskit_node().role(),
                egui::Role::TextInput | egui::Role::MultilineTextInput
            )
        })
    }
}

/// Where the texture `texture` was painted among `shapes`: each rect a
/// picture was drawn into, whether as a textured rectangle
/// (`egui::Image::paint_at`) or a mesh (`Painter::image`).
pub(crate) fn pictured(
    shapes: &[egui::epaint::ClippedShape],
    texture: TextureId,
) -> Vec<egui::Rect> {
    shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Rect(rect) => rect
                .brush
                .as_ref()
                .filter(|brush| brush.fill_texture_id == texture)
                .map(|_| rect.rect),
            egui::Shape::Mesh(mesh) if mesh.texture_id == texture => Some(mesh.calc_bounds()),
            _ => None,
        })
        .collect()
}

/// A log entry by the user.
pub(crate) fn entry(seq: u64, mutation: Mutation) -> LogEntry {
    LogEntry {
        seq,
        at: format!("10:0{seq}"),
        actor: Actor::User,
        origin: Origin::Watcher,
        mutation,
    }
}

/// What a pack is given, for calling one directly.
pub(crate) fn pack_cx<'a>(
    theme: &'a Theme,
    host: &'a FakeHost,
    attached: &'a panel_spec::PackRef,
    decls: &'a BTreeMap<String, panel_spec::SelectionDecl>,
    binding: Option<&'a Binding>,
) -> crate::pack::PackCx<'a> {
    crate::pack::PackCx {
        linked: None,
        theme,
        host,
        instance: "main",
        id: egui::Id::unique(("pack", &attached.id)),
        attached,
        decls,
        binding,
        props: no_props(),
        playback: Default::default(),
        scope: &crate::pack::NoScope,
    }
}

/// No props, for a pack context in a test.
pub(crate) fn no_props() -> &'static serde_json::Map<String, serde_json::Value> {
    static EMPTY: std::sync::OnceLock<serde_json::Map<String, serde_json::Value>> =
        std::sync::OnceLock::new();
    EMPTY.get_or_init(serde_json::Map::new)
}
