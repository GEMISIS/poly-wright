//! [`PanelView`]: one panel, from a validated [`PanelSpec`].
//!
//! It lays the spec out (a template from the presets, or a raw
//! split/tabs/grid tree, with the header row on top), renders each
//! component's view from the slice its binding resolves to, runs the
//! attached controller packs after it, and enforces each pack's `emits`
//! whitelist. It keeps the panel's named selections: defaults, re-picking
//! by key when a collection changes, clearing (or following a tombstone)
//! when an item goes, and re-resolving only the bindings that depend on a
//! selection that changed. What it keeps is the [`ViewState`], which the
//! host persists (debounced, off the frame, loss-tolerant).
//!
//! It is sans-IO: [`PanelView::show`] returns a [`FrameOutput`] and the
//! host does the rest.

mod bound;
mod draw;
pub mod held;
mod need;
mod scope;

pub use draw::{
    BAR_OPACITY, BAR_ROOM, COLUMN_LEAST, COMFORTABLE_PANE, LAYOUT_STATE, LOOK_ONLY, MIN_CELL,
    MIN_PANE, PANE_INSET, UNKNOWN_PANE, columns_that_fit, is_vacant, pane_heights, pane_widths,
    row_heights, set_tab, side_height, vacant_line,
};
pub use need::{LEAST_VIEW, MIN_PINNED_VIEW, Need, pane_least};

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use egui::Ui;
use panel_spec::slice::{ModelSlice, SelectionValue, ViewState};
use panel_spec::spec::{Layout, PanelSpec};
use panel_spec::{
    Binding, Catalog, ErrorCode, ItemRef, PackRef, PackSpec, PanelError, Source, Where,
    presets::PresetLayers,
};
use serde_json::{Map, Value};

use crate::enforce;
use crate::host::{FrameOutput, PanelHost};
use crate::pack::PendingCreate;
use crate::registry::Registry;
use crate::selection::{self, Pools};
use crate::states;
use crate::theme::Theme;
use crate::view::Props;

/// The most a named binding may chain through other named bindings.
const MAX_ALIASES: usize = 8;
/// The most times one frame re-resolves after selections moved.
const MAX_SETTLE: usize = 4;
/// The most creations a panel waits on at once; past that the oldest is
/// let go (its item is made, just not selected).
pub const MAX_PENDING: usize = 8;

/// A pack as attached to an instance: the spec's reference with its
/// params, and the catalog entry it was checked against.
pub(crate) struct Attached {
    /// The pack and its params.
    pub pack: PackRef,
    /// Its catalog entry, which its output is enforced against.
    pub spec: PackSpec,
}

/// One component (or header controller) of the spec, prepared.
pub(crate) struct Instance {
    /// A unique id: its slot, or its place in the spec.
    pub id: String,
    /// The slot it fills, if any.
    pub slot: Option<String>,
    /// Whether it is in the header row.
    pub header: bool,
    /// The catalog component, if the instance has one.
    pub component: Option<String>,
    /// Its binding with named bindings expanded.
    pub binding: Option<Binding>,
    /// The item whose tile link is followed, for a view that draws from the
    /// items it links to, resolved beside it ([`linked_binding`]).
    pub linked: Option<ItemRef>,
    /// Its props.
    pub props: Map<String, Value>,
    /// The packs attached that this build can run.
    pub packs: Vec<Attached>,
    /// Whether its binding has a heavy transform step, so a pending
    /// slice waits on a person's Refresh.
    pub heavy: bool,
    /// What stops it rendering at all.
    pub fatal: Option<PanelError>,
    /// What is wrong but does not stop it (a pack this build lacks).
    pub problems: Vec<PanelError>,
}

/// One panel.
pub struct PanelView {
    spec: PanelSpec,
    layout: Result<Arc<Layout>, PanelError>,
    registry: Arc<Registry>,
    instances: Vec<Arc<Instance>>,
    state: ViewState,
    slices: BTreeMap<String, Arc<ModelSlice>>,
    /// Each instance's linked items, resolved with its slice.
    linked: BTreeMap<String, Arc<ModelSlice>>,
    placeholder: Arc<ModelSlice>,
    stale: BTreeSet<String>,
    /// What feeds each item selection, worked out once per change of the
    /// slices (`None` after one), not once per frame.
    pools: Option<Pools>,
    /// Each selection a creation was just selected into: the item made,
    /// and what fed the selection when it was ([`PanelView::item_created`]).
    created: BTreeMap<String, (String, Option<Vec<String>>)>,
    /// Every item of a kind, by kind, for the item selections nothing on
    /// the panel lists: so `default: first` and dropping a deleted item
    /// work without a list.
    kind_items: BTreeMap<String, Arc<ModelSlice>>,
    pending: Vec<PendingCreate>,
    /// Where each header entry is drawn: placed once, from the layout.
    places: draw::HeaderPlaces,
    /// While a header block is drawn, the tab node it is under (or
    /// `wide`): salts its components' ids, so a copy under another strip
    /// has its own. Empty otherwise.
    id_salt: String,
    /// The instances whose Refresh was pressed and whose heavy transform
    /// has produced nothing yet: these show a spinner, the others a calm
    /// "not computed yet" with the button.
    refreshing: BTreeSet<String>,
    /// While a pane is drawn, how much more width than it has the view
    /// alone in it needs (a table's columns); negative when it has slack,
    /// `None` when it says nothing (see `draw::pane_in`).
    pane_short: Option<f32>,
    /// What each component alone in a pane needs, held for the split to
    /// size its pane by ([`held`]): a new view of the spec starts with none.
    held: BTreeMap<String, held::Held>,
    theme: Arc<Theme>,
    /// Whether it is only looked at ([`PanelView::set_look_only`]).
    look_only: bool,
    resolves: usize,
    /// Whether a panel of one component fills the room it is drawn in, as
    /// a pane does ([`PanelView::fill_room`]).
    fills: bool,
    /// What a filling panel needed as it was last drawn filling: what
    /// stands over its view (its header), and the pane's need. `None`
    /// until it was, and whenever it was drawn without filling.
    filled: Option<(f32, need::Need)>,
    /// The least a view that grows keeps in the pane being drawn.
    floor: f32,
    /// Laid out in a room this tall but drawn whole, unscrolled
    /// ([`PanelView::draw_whole`]); `None` scrolls it in its room.
    whole: Option<f32>,
    /// How tall its content was as last drawn, all of it.
    drawn: f32,
    /// The component instances whose view last said it has nothing to
    /// show ([`ViewResponse::inert`](crate::view::ViewResponse::inert)).
    inert: BTreeSet<String>,
}

/// What an item selection's items come from.
enum Feed<'a> {
    /// The collections these components show.
    Lists(Vec<&'a Instance>),
    /// Every item of this kind (nothing on the panel lists them).
    Kind(&'a str),
}

/// A name for the instance at `index` in its list: its slot, else its
/// place, made unique among `taken`.
fn instance_id(slot: Option<&str>, place: String, taken: &BTreeSet<String>) -> String {
    let base = slot.map_or(place, str::to_owned);
    let mut id = base.clone();
    let mut n = 2;
    while taken.contains(&id) {
        id = format!("{base}#{n}");
        n += 1;
    }
    id
}

impl PanelView {
    /// A view of `spec` (already validated), with its catalog, presets and
    /// renderers, starting from `saved` view state when there is some.
    pub fn new(
        spec: PanelSpec,
        catalog: Arc<Catalog>,
        presets: &PresetLayers,
        registry: Arc<Registry>,
        saved: Option<ViewState>,
    ) -> Self {
        let layout = presets
            .expand_layout(&spec.layout)
            .map(Arc::new)
            .map_err(|error| error.at(Where::new().panel(&spec.panel_id)));
        let places = draw::HeaderPlaces::new(&panel_spec::header_scopes(
            &spec,
            layout.as_ref().ok().map(|layout| &**layout),
        ));
        let mut taken = BTreeSet::new();
        let mut instances = Vec::new();
        for (header, list) in [(true, &spec.header), (false, &spec.components)] {
            for (index, component) in list.iter().enumerate() {
                let place = format!("{}[{index}]", if header { "header" } else { "components" });
                let id = instance_id(component.slot.as_deref(), place, &taken);
                taken.insert(id.clone());
                instances.push(Arc::new(prepare(
                    &spec, &catalog, &registry, id, header, component,
                )));
            }
        }
        Self {
            spec,
            layout,
            registry,
            instances,
            state: saved.unwrap_or_default(),
            slices: BTreeMap::new(),
            linked: BTreeMap::new(),
            placeholder: Arc::new(ModelSlice::Pending),
            stale: BTreeSet::new(),
            pools: None,
            created: BTreeMap::new(),
            kind_items: BTreeMap::new(),
            pending: Vec::new(),
            places,
            id_salt: String::new(),
            refreshing: BTreeSet::new(),
            pane_short: None,
            held: BTreeMap::new(),
            theme: Arc::new(Theme::default()),
            look_only: false,
            resolves: 0,
            fills: false,
            filled: None,
            floor: need::LEAST_VIEW,
            whole: None,
            drawn: 0.0,
            inert: BTreeSet::new(),
        }
    }

    /// Whether a panel of one component (layout `Single`, no header) fills
    /// the room it is drawn in, as a pane of a split does: a view that
    /// grows (a picture, a video) takes what its controls leave, however
    /// the room changes, and the panel scrolls once only when the room is
    /// less than the view's [`least_height`](Self::least_height).
    pub fn fill_room(&mut self, fills: bool) {
        self.fills = fills;
    }

    /// Lay the panel out as in a room `room` tall (a window's first screen,
    /// inside its margins), but draw all of it, past that room's bottom,
    /// unscrolled: for a picture of the whole panel as it lays out in that
    /// window. `None`, as a panel starts, scrolls it in the room it is drawn
    /// in.
    pub fn draw_whole(&mut self, room: Option<f32>) {
        self.whole = room;
    }

    /// How tall the panel's content was as last drawn: all of it, whether
    /// it scrolled or was drawn whole. 0 before it was drawn.
    pub fn drawn_height(&self) -> f32 {
        self.drawn
    }

    /// The least height the panel shows whole in, as it was last drawn
    /// filling its room ([`fill_room`](Self::fill_room)): what stands over
    /// its view (a header) and what the view says it needs with what
    /// stands around it. `None` before it was drawn filling, and for a
    /// panel that doesn't fill (a split, several components).
    pub fn least_height(&self) -> Option<f32> {
        self.filled.map(|(over, need)| over + need.least)
    }

    /// The look to draw with (dark by default).
    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = Arc::new(theme);
    }

    /// Make the panel one that is only looked at, or not: a draft of a
    /// panel that is not built yet, drawn with the project's real items.
    /// Its tabs, selections, scrolling, zoom and playback work; the
    /// controls of every pack that would change the project or start work
    /// ([`crate::pack::acts`]) are drawn off, saying [`draw::LOOK_ONLY`],
    /// and whatever such a pack returns is dropped before it leaves the
    /// panel, so nothing a person does in it edits an item, makes one,
    /// asks an agent or runs a command.
    pub fn set_look_only(&mut self, look_only: bool) {
        self.look_only = look_only;
    }

    /// The panel's id.
    pub fn panel_id(&self) -> &str {
        &self.spec.panel_id
    }

    /// The panel's title.
    pub fn title(&self) -> &str {
        &self.spec.title
    }

    /// The view state, for the host to persist.
    pub fn view_state(&self) -> &ViewState {
        &self.state
    }

    /// Restore saved view state (selections, scroll, folds): what comes
    /// back is reconciled with the items there are at the next frame.
    pub fn restore(&mut self, saved: ViewState) {
        self.state = saved;
        self.refresh();
    }

    /// Select `keys` in the declared selection `name`, as the open action
    /// does to seed a panel. Returns whether it was declared and changed.
    pub fn seed_selection(&mut self, name: &str, keys: Vec<String>) -> bool {
        if !self.spec.selections.contains_key(name) {
            return false;
        }
        let changed = enforce::apply_write(
            &mut self.state,
            crate::pack::SelectionWrite {
                name: name.to_owned(),
                value: SelectionValue::Items { items: keys },
            },
        );
        if changed {
            self.mark_dependents(&[name.to_owned()]);
        }
        changed
    }

    /// The model changed (the host's change bus fired): resolve every
    /// binding again at the next frame.
    pub fn refresh(&mut self) {
        self.slices.clear();
        self.linked.clear();
        self.kind_items.clear();
        self.pools = None;
    }

    /// The host refused some of the panel's mutations: a creation it was
    /// waiting on may never come, so it waits on none (a later creation
    /// of the same kind must not take an earlier one's selection).
    pub fn creates_refused(&mut self) {
        self.pending.clear();
    }

    /// Wait on the creations `pending`, at most [`MAX_PENDING`].
    fn wait_on(&mut self, pending: impl IntoIterator<Item = PendingCreate>) {
        self.pending.extend(pending);
        let over = self.pending.len().saturating_sub(MAX_PENDING);
        self.pending.drain(..over);
    }

    /// The host confirmed that creating a `kind` made `key`: select it into
    /// the selection the creating pack named. Returns whether a pending
    /// creation of that kind was waiting.
    ///
    /// The lists that feed the selection may still be the ones from before
    /// the item was made: the host says it was made before their new
    /// slices come. Reconciled against those, the new key isn't there and
    /// the selection went back to the first item (live run 8's New level).
    /// So it is kept while what feeds it is what fed it when it was made,
    /// and reconciled as usual once that changes.
    pub fn item_created(&mut self, kind: &str, key: &str) -> bool {
        let Some(at) = self.pending.iter().position(|pending| pending.kind == kind) else {
            return false;
        };
        let pending = self.pending.remove(at);
        let mut before = self.pools();
        self.refresh();
        if let Some(name) = pending.select
            && self.spec.selections.contains_key(&name)
        {
            let fed = before.remove(&name).flatten();
            self.created.insert(name.clone(), (key.to_owned(), fed));
            self.seed_selection(&name, vec![key.to_owned()]);
        }
        true
    }

    /// `pools` as the selections are reconciled against them: a selection
    /// a creation was selected into is left alone while what feeds it is
    /// what fed it before ([`PanelView::item_created`]). One whose feed
    /// changed, with the new item or without, is reconciled as usual from
    /// then on.
    fn awaiting_created(&mut self, pools: &Pools) -> Pools {
        let mut used = pools.clone();
        self.created.retain(|name, (_, before)| {
            let Some(Some(now)) = pools.get(name) else {
                return true;
            };
            let unchanged = before.as_ref() == Some(now);
            if unchanged {
                used.insert(name.clone(), None);
            }
            unchanged
        });
        used
    }

    /// How many times a binding has been resolved so far, for tests and
    /// diagnostics: only bindings that depend on a changed selection (or
    /// all, after [`PanelView::refresh`]) are resolved again.
    pub fn resolve_count(&self) -> usize {
        self.resolves
    }

    /// The slice a component instance last resolved to.
    pub fn slice_of(&self, instance: &str) -> Option<&ModelSlice> {
        self.slices.get(instance).map(Arc::as_ref)
    }

    /// Draw the panel into `ui`, never wider than the room it has, and
    /// return what it asks of the host.
    pub fn show(&mut self, ui: &mut Ui, host: &dyn PanelHost) -> FrameOutput {
        let before = self.state.clone();
        let mut out = FrameOutput::default();
        self.sync(host);
        self.draw(ui, host, &mut out);
        out.state_changed = self.state != before;
        out
    }

    /// Resolve what needs it and reconcile the selections, until they
    /// settle.
    fn sync(&mut self, host: &dyn PanelHost) {
        for _ in 0..MAX_SETTLE {
            self.resolve_stale(host);
            self.resolve_kind_items(host);
            let pools = match self.pools.take() {
                Some(pools) => pools,
                None => self.pools(),
            };
            let used = self.awaiting_created(&pools);
            let changed =
                selection::reconcile(&self.spec.selections, &mut self.state, &used, &|key| {
                    host.tombstone(key)
                });
            self.pools = Some(pools);
            if changed.is_empty() {
                break;
            }
            self.mark_dependents(&changed);
        }
    }

    /// Resolve the instances with no slice (new, refreshed, or depending
    /// on a selection that changed).
    fn resolve_stale(&mut self, host: &dyn PanelHost) {
        for instance in self.instances.clone() {
            let id = &instance.id;
            if self.slices.contains_key(id) && !self.stale.contains(id) {
                continue;
            }
            let slice = match (&instance.binding, &instance.fatal) {
                (_, Some(_)) | (None, _) => ModelSlice::Empty {
                    hint: String::new(),
                },
                (Some(binding), None) => self.resolve_binding(host, binding),
            };
            let linked = instance
                .linked
                .as_ref()
                .filter(|_| instance.fatal.is_none())
                .and_then(|from| tile_link(from, &slice, &instance.props));
            match linked {
                Some(linked) => {
                    let items = self.resolve_binding(host, &linked);
                    self.linked.insert(id.clone(), Arc::new(items));
                }
                None => {
                    self.linked.remove(id);
                }
            }
            self.slices.insert(id.clone(), Arc::new(slice));
            self.stale.remove(id);
            self.pools = None;
        }
    }

    /// One binding's slice: the empty state with a hint when it names a
    /// selection with nothing in it, else the host's answer.
    fn resolve_binding(&mut self, host: &dyn PanelHost, binding: &Binding) -> ModelSlice {
        for name in binding.selections() {
            if self.state.selected(name).is_empty() && self.state.region(name).is_none() {
                let kind = self
                    .spec
                    .selections
                    .get(name)
                    .and_then(|decl| decl.kind.as_deref());
                return ModelSlice::Empty {
                    hint: states::select_hint(name, kind),
                };
            }
        }
        self.resolves += 1;
        host.resolve(binding, &self.state)
    }

    /// What feeds each item selection: the components whose packs write
    /// it with `into:`; for a selection no pack writes that way (one a
    /// create selects into, or one seeded by the open action), the
    /// unfiltered collections of the selection's kind (a filtered one
    /// would drop a selected item it filters out); and with none of
    /// those, every item of its kind.
    fn feeds(&self) -> BTreeMap<String, Feed<'_>> {
        let mut writers: BTreeMap<String, Vec<&Instance>> = BTreeMap::new();
        for instance in &self.instances {
            for pack in &instance.packs {
                if let Some(name) = pack.pack.param_str("into") {
                    writers.entry(name.to_owned()).or_default().push(instance);
                }
            }
        }
        let mut feeds: BTreeMap<String, Feed<'_>> = writers
            .into_iter()
            .map(|(name, lists)| (name, Feed::Lists(lists)))
            .collect();
        for (name, decl) in &self.spec.selections {
            let Some(kind) = decl.kind.as_deref().filter(|_| !feeds.contains_key(name)) else {
                continue;
            };
            let of_kind: Vec<&Instance> = self
                .instances
                .iter()
                .map(Arc::as_ref)
                .filter(|instance| {
                    matches!(
                        instance.binding.as_ref().map(|binding| &binding.source),
                        Some(Source::Items { kind: bound, filter }) if bound == kind && filter.is_empty()
                    )
                })
                .collect();
            let feed = if of_kind.is_empty() {
                Feed::Kind(kind)
            } else {
                Feed::Lists(of_kind)
            };
            feeds.insert(name.clone(), feed);
        }
        feeds
    }

    /// Ask the host for every item of each kind that feeds a selection by
    /// itself, once until the next refresh.
    fn resolve_kind_items(&mut self, host: &dyn PanelHost) {
        let wanted: Vec<String> = self
            .feeds()
            .into_values()
            .filter_map(|feed| match feed {
                Feed::Kind(kind) if !self.kind_items.contains_key(kind) => Some(kind.to_owned()),
                _ => None,
            })
            .collect();
        for kind in wanted {
            let binding = Binding::new(Source::Items {
                kind: kind.clone(),
                filter: Map::new(),
            });
            self.resolves += 1;
            let slice = host.resolve(&binding, &self.state);
            self.kind_items.insert(kind, Arc::new(slice));
            self.pools = None;
        }
    }

    /// The keys of the items that feed each item selection.
    fn pools(&self) -> Pools {
        let mut pools = Pools::new();
        for (name, feed) in self.feeds() {
            let none = Map::new();
            // The keys each list shows, in its order: what it filters out
            // is not there to select. `None` for one not a collection, or
            // still pending: not known.
            let shown = |slice: Option<&ModelSlice>, component, props| match slice {
                Some(ModelSlice::Collection { items }) => Some(crate::views::shown_keys(
                    component,
                    items,
                    &Props::new(props),
                )),
                _ => None,
            };
            let lists: Vec<Option<Vec<String>>> = match feed {
                Feed::Lists(instances) => instances
                    .iter()
                    .map(|instance| {
                        let slice = self.slices.get(&instance.id).map(Arc::as_ref);
                        shown(slice, instance.component.as_deref(), &instance.props)
                    })
                    .collect(),
                Feed::Kind(kind) => {
                    vec![shown(
                        self.kind_items.get(kind).map(Arc::as_ref),
                        None,
                        &none,
                    )]
                }
            };
            let entry = pools.entry(name).or_insert_with(|| None);
            for list in lists.into_iter().flatten() {
                let keys = entry.get_or_insert_with(Vec::new);
                let mut seen: BTreeSet<String> = keys.iter().cloned().collect();
                let fresh: Vec<String> = list
                    .into_iter()
                    .filter(|key| seen.insert(key.clone()))
                    .collect();
                keys.extend(fresh);
            }
        }
        pools
    }

    /// Mark the bindings that read a selection in `changed` to be resolved
    /// again, and clear the region selections that were on what they show.
    fn mark_dependents(&mut self, changed: &[String]) {
        let mut hit: Vec<String> = Vec::new();
        for instance in &self.instances {
            let depends = instance.binding.as_ref().is_some_and(|binding| {
                binding
                    .selections()
                    .iter()
                    .any(|name| changed.iter().any(|c| c == name))
            });
            if depends {
                hit.push(instance.id.clone());
            }
        }
        let regions: Vec<String> = self
            .spec
            .selections
            .iter()
            .filter(|(_, decl)| {
                decl.of.as_ref().is_some_and(|slot| {
                    hit.iter().any(|id| {
                        self.instances
                            .iter()
                            .any(|i| &i.id == id && i.slot.as_ref() == Some(slot))
                    })
                })
            })
            .map(|(name, _)| name.clone())
            .collect();
        for name in regions {
            self.state.selections.remove(&name);
        }
        self.stale.extend(hit);
    }
}

/// Prepare one spec component: its binding with aliases expanded, and the
/// problems this build has with it.
fn prepare(
    spec: &PanelSpec,
    catalog: &Catalog,
    registry: &Registry,
    id: String,
    header: bool,
    component: &panel_spec::ComponentInstance,
) -> Instance {
    let here = Where::new().panel(&spec.panel_id).component(&id);
    let mut fatal = None;
    let mut problems = Vec::new();
    if let Some(name) = &component.component {
        if catalog.component(name).is_none() {
            let near = catalog.near_components(name);
            fatal = Some(
                PanelError::new(
                    ErrorCode::UnknownComponent,
                    format!("there is no component {name:?}"),
                )
                .at(here.clone())
                .suggest(near),
            );
        } else if registry.view(name).is_none() {
            fatal = Some(
                PanelError::new(
                    ErrorCode::UnknownComponent,
                    format!("this build cannot draw {name} yet"),
                )
                .at(here.clone()),
            );
        }
    }
    let binding = component.bind.clone().and_then(|bind| {
        let mut bind = bind;
        for _ in 0..MAX_ALIASES {
            let Source::Named(name) = &bind.source else {
                return Some(bind);
            };
            match spec.bindings.get(name) {
                Some(named) => bind = named.clone(),
                None => {
                    let names: Vec<&str> = spec.bindings.keys().map(String::as_str).collect();
                    fatal.get_or_insert_with(|| {
                        PanelError::new(
                            ErrorCode::BindingUnresolvable,
                            format!("there is no named binding {name:?}"),
                        )
                        .at(here.clone().binding(name.clone()))
                        .suggest(panel_spec::suggest::near(name, &names))
                    });
                    return None;
                }
            }
        }
        fatal.get_or_insert_with(|| {
            PanelError::new(
                ErrorCode::BindingUnresolvable,
                "named bindings point at each other in a loop",
            )
            .at(here.clone())
        });
        None
    });
    let mut packs = Vec::new();
    for pack in &component.controllers {
        let problem = |code: ErrorCode, message: String| {
            PanelError::new(code, message).at(here.clone().pack(pack.id.clone()))
        };
        match catalog.pack(&pack.id) {
            None => problems.push(
                problem(
                    ErrorCode::UnknownPack,
                    format!("there is no pack {:?}", pack.id),
                )
                .suggest(catalog.near_packs(&pack.id)),
            ),
            Some(entry) => {
                let applies = component
                    .component
                    .as_deref()
                    .is_none_or(|name| entry.applies_to.includes(name));
                if !applies {
                    problems.push(problem(
                        ErrorCode::PackNotApplicable,
                        format!(
                            "{} does not apply to {}",
                            pack.id,
                            component.component.as_deref().unwrap_or("this")
                        ),
                    ));
                } else if registry.pack(&pack.id).is_none() {
                    problems.push(problem(
                        ErrorCode::UnknownPack,
                        format!("this build cannot run {} yet", pack.id),
                    ));
                } else {
                    packs.push(Attached {
                        pack: pack.clone(),
                        spec: entry.clone(),
                    });
                }
            }
        }
    }
    // A sound is played: one shown with no transport named gets one (live
    // run 10's Review panel showed its level's music with no Play).
    let played = component.component.as_deref() == Some(PLAYED);
    let transport = catalog
        .pack(TRANSPORT)
        .filter(|_| registry.pack(TRANSPORT).is_some());
    if let Some(entry) = transport.filter(|_| played)
        && !packs.iter().any(|attached| attached.spec.id == TRANSPORT)
    {
        packs.push(Attached {
            pack: PackRef::new(TRANSPORT),
            spec: entry.clone(),
        });
    }
    // A binding's extras (`cells_from: grid`) are props too; the
    // component's own props win.
    let mut props: Map<String, Value> = binding
        .iter()
        .flat_map(|binding| binding.props.clone())
        .collect();
    props.extend(component.props.clone());
    let linked = linked_binding(component.component.as_deref(), binding.as_ref());
    let heavy = binding.iter().any(|binding| {
        binding
            .transform
            .iter()
            .any(|step| catalog.transform(&step.id).is_some_and(|spec| spec.heavy))
    });
    Instance {
        id,
        slot: component.slot.clone(),
        header,
        component: component.component.clone(),
        binding,
        linked,
        props,
        packs,
        heavy,
        fatal,
        problems,
    }
}

/// The view a sound is shown in, which always has a transport.
const PLAYED: &str = "view.audio";
/// The pack that plays it.
const TRANSPORT: &str = "ctl.transport";

/// The item a tile map draws its tile set from, through its tile link
/// ([`tile_link`], once the item is resolved): the one its binding names.
/// `None` for any other component, or one not bound to one item.
pub(crate) fn linked_binding(
    component: Option<&str>,
    binding: Option<&Binding>,
) -> Option<ItemRef> {
    let Source::Item(from) = &binding?.source else {
        return None;
    };
    (component == Some("view.tile_grid")).then(|| from.clone())
}

/// The binding of the items `from`, a tile map's item resolved as `slice`,
/// links to through its tile link ([`crate::media::link_of`]: the
/// `tiles_via_link` prop, else the `tileset` ref its map's spec names):
/// its tile set, which its cells and palette are drawn from. `None` when
/// the slice is no item, or nothing names a link.
fn tile_link(from: &ItemRef, slice: &ModelSlice, props: &Map<String, Value>) -> Option<Binding> {
    let ModelSlice::Item { item } = slice else {
        return None;
    };
    let link = crate::media::link_of(item, &crate::view::Props::new(props))?;
    Some(Binding::new(Source::Linked {
        from: from.clone(),
        link,
    }))
}

#[cfg(test)]
mod tests;
