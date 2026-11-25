//! The view half of a component: [`ViewComponent`], what it is given
//! ([`ViewCx`], [`Props`], the [`ModelSlice`]) and what it reports back
//! ([`ViewResponse`]).
//!
//! A view renders a slice and nothing else: it never holds a store, and it
//! never decides what an interaction means. It reports what the user did
//! (a click on an item, an edited field, a drag) in its [`ViewResponse`];
//! the controller packs attached to the component turn that into
//! mutations, selections and requests. With no pack attached, a view is
//! read-only, and says nothing back.

use std::sync::Arc;

use egui::{Id, Rect, TextureId, Ui};
use panel_spec::raster::Raster;
use panel_spec::slice::{ModelSlice, Playback, Region};
use panel_spec::{Action, ActionState, EditPolicy, Origin, Pick};
use serde_json::{Map, Value};

use crate::theme::Theme;

/// What sort of surface a view leaves for the host to fill or overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceKind {
    /// A video's frames.
    Video,
    /// A 3D model's viewer.
    Model,
    /// A live view of the running product.
    Preview,
    /// A web page (the escape hatch).
    Web,
}

/// A frame a view asks the host for: a video's frame at a time, a 3D
/// model's thumbnail, a live preview's latest frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameRequest<'a> {
    /// What it is a frame of.
    pub kind: SurfaceKind,
    /// The item's key, or for a preview its command (or bound item).
    pub source: &'a str,
    /// The asset slot, for an item's file.
    pub slot: Option<&'a str>,
    /// Where the playhead is, for a video.
    pub position_ms: u64,
    /// Whether the playhead is moving (a video playing), so a host that
    /// plays it elsewhere can skip decoding frames nobody sees.
    pub playing: bool,
    /// The most pixels it needs on a side.
    pub max_side: u32,
}

/// A rectangle a view reserved for the host to draw into or put a native
/// surface over (a webview, a video player, a 3D viewer).
#[derive(Debug, Clone, PartialEq)]
pub struct SurfacePlacement {
    /// The component instance it belongs to (the panel fills this in).
    pub component: String,
    /// What goes there.
    pub kind: SurfaceKind,
    /// The item's key, a preview's command, or a web view's entry.
    pub source: String,
    /// The asset slot, for an item's file.
    pub slot: Option<String>,
    /// Where, in points.
    pub rect: Rect,
}

/// How long a timeline view's content runs, for the transport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeline {
    /// Its whole length.
    pub duration_ms: u64,
    /// One step (a frame), for stepping.
    pub step_ms: u64,
    /// Whether it plays round and round (a sprite's frames). One that
    /// doesn't (a sound, a video, clips in time) plays to its end and
    /// rests there; Play then starts it over.
    pub loops: bool,
}

/// A component's own, disposable view state (a fold, a sort, a pan, a
/// draft), kept in [`panel_spec::ViewState::components`] under its
/// instance id.
pub type ComponentState = Value;

/// What a host offers views, besides the slice: everything read-only, so a
/// view stays a pure function of what it is given.
pub trait ViewHost {
    /// The JSON Schema of `kind`'s fields, so forms and tables follow the
    /// schema. A kind with none is guessed from its items' own values.
    fn kind_schema(&self, _kind: &str) -> Option<Value> {
        None
    }

    /// The kind `kind` extends, if any (`file` for a script kind).
    fn kind_extends(&self, _kind: &str) -> Option<String> {
        None
    }

    /// The items of `kind` a ref field can point at, each marked whether a
    /// link that takes only the items matching `filter` (its
    /// [`panel_spec::schema::WHERE_MARK`]; empty for every one) takes it.
    /// The matching is the model's, not the host's to redo: the app's
    /// hosts hand it to their model snapshot's picks, which work it out
    /// once and share it.
    fn pickable(&self, _kind: &str, _filter: &Map<String, Value>) -> Arc<Vec<Pick>> {
        Arc::default()
    }

    /// Why a link whose `where` is `filter` doesn't take the item `key` of
    /// `kind`, for a held item its picker flags; `None` when it does, or
    /// the host can't say.
    fn pick_misfit(&self, _kind: &str, _filter: &Map<String, Value>, _key: &str) -> Option<String> {
        None
    }

    /// A texture for the picture in `slot` of item `item`, at most
    /// `max_side` pixels on a side, or `None` while there is none (not
    /// made, not decoded yet): views draw a placeholder then. The host
    /// owns decoding and uploading, off the frame.
    fn image(&self, _item: &str, _slot: &str, _max_side: u32) -> Option<TextureId> {
        None
    }

    /// Why the picture in `slot` of item `item` could not be loaded, in the
    /// worker's words, when it was asked for and failed (not while it is
    /// still on its way): views say so rather than wait on it for good.
    /// Only looks: asking never starts a load ([`ViewHost::image`] does).
    fn image_failure(&self, _item: &str, _slot: &str) -> Option<String> {
        None
    }

    /// The edit policy of `kind`'s items, for a control that has no item
    /// yet (a New button).
    fn kind_policy(&self, _kind: &str) -> EditPolicy {
        EditPolicy::Authored
    }

    /// The decoded pixels of the file in `slot` of `item`, for a canvas
    /// that composites a working copy's layers over it. `None` while there
    /// are none: the canvas then shows [`ViewHost::image`] as it is.
    fn raster(&self, _item: &str, _slot: &str) -> Option<Arc<Raster>> {
        None
    }

    /// The decoded pixels of the image layer `layer` of that working copy.
    fn layer_raster(&self, _item: &str, _slot: &str, _layer: &str) -> Option<Arc<Raster>> {
        None
    }

    /// The picture's true size in pixels, `[width, height]` (a texture may
    /// be scaled down to fit the GPU). `None` falls back to the raster's
    /// size, then the texture's.
    fn image_size(&self, _item: &str, _slot: &str) -> Option<[u32; 2]> {
        None
    }

    /// The loudness of the sound in `slot` of `item` in `buckets` equal
    /// spans, each 0 to 1, or `None` while it is not analyzed.
    fn waveform(&self, _item: &str, _slot: &str, _buckets: usize) -> Option<Vec<f32>> {
        None
    }

    /// How long the sound or video in `slot` of `item` runs.
    fn duration_ms(&self, _item: &str, _slot: &str) -> Option<u64> {
        None
    }

    /// What the host hears of the sound the component instance `instance`
    /// plays ([`ViewResponse::sound`]): where it is while it plays, or
    /// where it stopped when it stopped of itself (at its end, or for
    /// another sound). `None` when no sound plays for it: its playhead
    /// keeps the clock.
    fn heard(&self, _instance: &str) -> Option<crate::playback::Heard> {
        None
    }

    /// Why the sound the component instance `instance` plays can't be
    /// heard (there is no sound output), said beside its transport.
    fn playback_note(&self, _instance: &str) -> Option<String> {
        None
    }

    /// A frame for a surface view: a video's frame, a model's thumbnail, a
    /// preview's latest frame. `None` draws a placeholder.
    fn frame(&self, _request: &FrameRequest<'_>) -> Option<TextureId> {
        None
    }

    /// Whether the video in `slot` of `item` can't be shown at all: none
    /// of its frames was ever decoded and nothing else plays it (no web
    /// view over it), so there is nothing to play or scrub. A video that
    /// showed a frame, or that a live web view plays, is not failed.
    fn frames_failed(&self, _item: &str, _slot: &str) -> bool {
        false
    }

    /// Where the panel's buttons' work stands: each command run and agent
    /// call that is starting, waiting, going, or ended a moment ago (an
    /// ended one is shown briefly, then dropped). A button finds its own
    /// by its key; status views and badges read them too. Lent, not
    /// copied: a run going carries what it printed, and views read the
    /// list every frame.
    fn actions(&self) -> &[Action] {
        &[]
    }

    /// Where the agent `agent` stands, by its newest task wherever it was
    /// started (a panel's button, the conversation): going, waiting on the
    /// user, or how it last ended (a failure about items the panel shows
    /// none of is another panel's, and left out); `None` when it has done
    /// nothing yet, or the host doesn't know.
    fn agent_state(&self, _agent: &str) -> Option<ActionState> {
        None
    }

    /// The title of the agent `agent`'s newest task, whose state
    /// [`ViewHost::agent_state`] is, so a badge can say which work it is
    /// about; `None` when it has none, or the host doesn't know.
    fn agent_last_task(&self, _agent: &str) -> Option<String> {
        None
    }

    /// Why the agent `agent` can't run now (no model the user set up
    /// handles what it works with), as the worker last checked; `None`
    /// when it can, or the host doesn't know.
    fn agent_unavailable(&self, _agent: &str) -> Option<String> {
        None
    }

    /// Why the command item `command` (by key, `command/<id>`) can't run
    /// now (the program it names isn't installed, say), as the worker last
    /// checked; `None` when it can, or the host doesn't know.
    fn command_unavailable(&self, _command: &str) -> Option<String> {
        None
    }
}

/// What the attached controller packs ask of a view, so a view with none
/// stays read-only and draws no handles.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ViewNeeds {
    /// Edits are reported: fields and text become inputs.
    pub edits: bool,
    /// Which fields may be edited; `None` is all of them.
    pub edit_fields: Option<Vec<String>>,
    /// The text field a document's pack edits, when it names one: the
    /// document shows and edits it, whatever its own `field` prop says.
    pub text_field: Option<String>,
    /// Drag to reorder is reported.
    pub reorder: bool,
    /// Pan and zoom are reported.
    pub navigate: bool,
    /// Painting is reported: strokes and taps in the picture's pixels.
    pub paint: bool,
    /// Dragging out a region is reported, in the view's selector shape.
    pub region: bool,
    /// Painting cells is reported.
    pub cells: bool,
    /// The playhead can be moved (a click on the timeline seeks).
    pub transport: bool,
    /// A click on an item is taken (it is picked): items look clickable.
    pub pick: bool,
    /// Each item's own menu (a right click on its row or card) offers to
    /// duplicate it, and the choice is reported.
    pub duplicate: bool,
}

/// What a view is given besides the slice.
pub struct ViewCx<'a> {
    /// The look.
    pub theme: &'a Theme,
    /// What the host offers.
    pub host: &'a dyn ViewHost,
    /// An id unique to this instance, for egui state.
    pub id: Id,
    /// What the attached packs need.
    pub needs: &'a ViewNeeds,
    /// The keys currently selected in a selection this component writes,
    /// to highlight.
    pub selected: &'a [String],
    /// The hint shown when there is nothing to show.
    pub empty_hint: &'a str,
    /// The region selected in the selection this component's region pack
    /// writes, to draw over it.
    pub region: Option<&'a Region>,
    /// Where its playhead is now (advancing while it plays).
    pub playback: Playback,
    /// The items its binding's item links to, resolved beside its own
    /// slice, for a view that draws from them (a tile map's tile set,
    /// through `tiles_via_link`); `None` when it asks for none.
    pub linked: Option<&'a ModelSlice>,
    /// Whether it is alone in a pane with an end and should take the
    /// room's height (a list running to the pane's bottom); else it takes
    /// what it needs and shares the room with what is beside it.
    pub fill: bool,
    /// Whether it is alone in a pane with an end, its packs' controls (if
    /// any) under it: a view that sizes itself to the room (a tile map)
    /// fits the pane, leaving them room under it.
    pub alone: bool,
    /// The height its pane has on the panel's first screen, less what
    /// stands around the view in it (its card, its controls): the room a
    /// view that fits its pane (a diagram choosing which way it flows)
    /// should fit when it can. It comes from the room, the split's ratio
    /// and the natural heights beside it, never from what this view needed
    /// last frame, so a choice made from it settles. `None` in the flow of
    /// a page, or when the room has no end.
    pub screen: Option<f32>,
    /// The kind its binding lists or holds, as the binding says it (a kind
    /// query, or a selection declared with a kind): the same whatever the
    /// rows are, and when there are none.
    pub kind: Option<&'a str>,
}

/// How many kinds [`kind_is`] follows up an `extends` chain.
const MAX_EXTENDS: usize = 8;

/// Whether `kind` is `core` or extends it, as `host` knows the kinds.
pub fn kind_is(host: &dyn ViewHost, kind: &str, core: &str) -> bool {
    let mut at = kind.to_owned();
    for _ in 0..MAX_EXTENDS {
        if at == core {
            return true;
        }
        match host.kind_extends(&at) {
            Some(parent) => at = parent,
            None => return false,
        }
    }
    false
}

/// Where egui's memory keeps the least height a view said it needs, under
/// its instance's id.
const LEAST_HEIGHT: &str = "least height";

/// Where egui's memory keeps the height a view said must show whole,
/// under its instance's id.
const WHOLE_HEIGHT: &str = "whole height";

/// Where egui's memory keeps the least width a view said it needs, under
/// its instance's id.
const LEAST_WIDTH: &str = "least width";

/// Say that the view drawing with `cx` needs at least `height` over its
/// pane's pinned controls (a canvas: what stands over its picture, the
/// least picture and the row under it), for the pane to be sized by it
/// next frame; drawn again when it changed.
pub fn keep_least_height(ui: &Ui, cx: &ViewCx<'_>, height: f32) {
    keep(ui, cx.id.with(LEAST_HEIGHT), height);
    let pass = ui.ctx().cumulative_pass_nr();
    ui.data_mut(|data| data.insert_temp(cx.id.with(SAID_IN), pass));
}

/// Where egui's memory keeps the pass a view last said its least height
/// in: one that says none in a pass (an empty list, a canvas with nothing
/// picked) has a natural height in it.
const SAID_IN: &str = "least height said in";

/// Say that the top `height` of the view drawing with `cx` must show
/// whole (a sprite's notice, with its pointer and fix): the room it
/// scrolls in over its pane's pinned controls is never less, the pane
/// scrolling the controls under it instead. `0` when nothing must.
pub fn keep_whole_height(ui: &Ui, cx: &ViewCx<'_>, height: f32) {
    keep(ui, cx.id.with(WHOLE_HEIGHT), height);
}

/// Say that the view drawing with `cx` needs at least `width` to show
/// whole (a table: its lead column and every other at its narrowest), for
/// the split it is beside to size its pane by it next frame; drawn again
/// when it changed.
pub fn keep_least_width(ui: &Ui, cx: &ViewCx<'_>, width: f32) {
    keep(ui, cx.id.with(LEAST_WIDTH), width);
}

/// Keep `least` at `id` for the next frame, drawing again (the layout
/// not settled) when it moved.
pub(crate) fn keep(ui: &Ui, id: Id, least: f32) {
    let known: Option<f32> = ui.data(|data| data.get_temp(id));
    if known.is_none_or(|known| (known - least).abs() > 0.5) {
        ui.data_mut(|data| data.insert_temp(id, least));
        crate::cutoff::moved(ui);
    }
}

/// The height of the top of the view of the instance `id` that last said
/// it must show whole (see [`keep_whole_height`]).
pub fn whole_height(ui: &Ui, id: Id) -> f32 {
    ui.data(|data| data.get_temp(id.with(WHOLE_HEIGHT)))
        .unwrap_or(0.0)
}

/// The least height the view of the instance `id` said it needs, when it
/// said one in this pass: a view that grows says it every time it draws.
pub fn least_height(ui: &Ui, id: Id) -> Option<f32> {
    let pass = ui.ctx().cumulative_pass_nr();
    let said: Option<u64> = ui.data(|data| data.get_temp(id.with(SAID_IN)));
    said.filter(|said| *said == pass)?;
    ui.data(|data| data.get_temp(id.with(LEAST_HEIGHT)))
}

/// The least width the view of the instance `id` last said it needs.
pub fn least_width(ui: &Ui, id: Id) -> Option<f32> {
    ui.data(|data| data.get_temp(id.with(LEAST_WIDTH)))
}

/// Where a view's own state holds the panel's picked tiles: item key ->
/// the place (from 0) of the tile of its set that is picked, the one a
/// canvas shows and a gallery rings. The panel keeps one map for all its
/// views (under [`SHARED_PICKS`] in its view state) and hands each view
/// it here while it draws, so picking a tile in one shows it in the
/// others.
pub const PICKED: &str = "picked";

/// Where the panel's view state keeps the picked tiles between frames.
pub const SHARED_PICKS: &str = "$picked";

/// The place of the picked tile of `item`'s set, in a view's `state`
/// ([`PICKED`]); the first until one is picked.
pub fn picked(state: &Value, item: &str) -> usize {
    picked_at(state, item).unwrap_or_default()
}

/// The place of the picked tile of `item`'s set, in a view's `state`
/// ([`PICKED`]); `None` until one is picked.
pub fn picked_at(state: &Value, item: &str) -> Option<usize> {
    state
        .get(PICKED)
        .and_then(|picks| picks.get(item))
        .and_then(Value::as_u64)
        .map(|at| at as usize)
}

/// Where a view's own state holds the panel's picked frames of animated
/// parts: `item@slot` ([`frame_key`]) -> `{"state": name, "frame": n}`
/// (the frame from 0, absent when only the state is picked). The panel
/// keeps one map for all its views (under [`SHARED_FRAMES`]) and hands
/// each view it here while it draws, as it does [`PICKED`]: a state picked
/// in an animation's tabs rings its cells on the raw sheet, and a cell
/// clicked on the sheet plays its state.
pub const FRAMES: &str = "frames";

/// Where the panel's view state keeps the picked frames between frames.
pub const SHARED_FRAMES: &str = "$frames";

/// The views' shared maps: where the panel keeps each between frames, and
/// where a view's own state holds it while it draws.
pub const SHARED: [(&str, &str); 2] = [(SHARED_PICKS, PICKED), (SHARED_FRAMES, FRAMES)];

/// A state, and maybe one of its frames, picked of an animated part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FramePick {
    /// The state, such as `walk`.
    pub state: String,
    /// Its frame, from 0, when one is picked.
    pub frame: Option<usize>,
}

/// The key the picked frames of `item`'s animated part `slot` are kept
/// by: `item@slot`, the slot without a file's place (`sprite#2` is
/// `sprite`), so every view of the part shares it.
pub fn frame_key(item: &str, slot: &str) -> String {
    let (slot, _) = panel_spec::slice::split_slot(slot);
    format!("{item}@{slot}")
}

/// What is picked of the animated part `key` ([`frame_key`]), in a view's
/// `state` ([`FRAMES`]).
pub fn frame_picked(state: &Value, key: &str) -> Option<FramePick> {
    let pick = state.get(FRAMES)?.get(key)?;
    Some(FramePick {
        state: pick.get("state")?.as_str()?.to_owned(),
        frame: pick
            .get("frame")
            .and_then(Value::as_u64)
            .map(|n| n as usize),
    })
}

/// Pick `pick` of the animated part `key`, in a view's `state`.
pub fn pick_frame(state: &mut Value, key: &str, pick: &FramePick) {
    let mut view = state.as_object().cloned().unwrap_or_default();
    let mut picks = view
        .get(FRAMES)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut value = Map::new();
    value.insert("state".to_owned(), Value::String(pick.state.clone()));
    if let Some(frame) = pick.frame {
        value.insert("frame".to_owned(), Value::from(frame));
    }
    picks.insert(key.to_owned(), Value::Object(value));
    view.insert(FRAMES.to_owned(), Value::Object(picks));
    *state = Value::Object(view);
}

/// Pick the tile at `place` of `item`'s set, in a view's `state`.
pub fn pick(state: &mut Value, item: &str, place: usize) {
    let mut view = state.as_object().cloned().unwrap_or_default();
    let mut picks = view
        .get(PICKED)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    picks.insert(item.to_owned(), Value::from(place));
    view.insert(PICKED.to_owned(), Value::Object(picks));
    *state = Value::Object(view);
}

/// A component instance's `props:` map, with typed readers.
#[derive(Debug, Clone, Copy)]
pub struct Props<'a> {
    map: &'a Map<String, Value>,
}

impl<'a> Props<'a> {
    /// The props in `map`.
    pub fn new(map: &'a Map<String, Value>) -> Self {
        Self { map }
    }

    /// A prop as it is written, of any type.
    pub fn value(&self, name: &str) -> Option<&'a Value> {
        self.map.get(name)
    }

    /// A text prop.
    pub fn str(&self, name: &str) -> Option<&'a str> {
        self.map.get(name).and_then(Value::as_str)
    }

    /// A list-of-texts prop; empty when absent.
    pub fn strings(&self, name: &str) -> Vec<String> {
        self.map
            .get(name)
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// A number prop.
    pub fn f64(&self, name: &str) -> Option<f64> {
        self.map.get(name).and_then(Value::as_f64)
    }
}

/// One field the user edited, as a view reports it.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldEdit {
    /// The item's key.
    pub item: String,
    /// The field's JSON Pointer.
    pub path: String,
    /// Its new value.
    pub value: Value,
}

/// A thing placed on a tile map that the user dragged to another cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkerMove {
    /// Where the map's part holds it: `/flies/2`.
    pub pointer: String,
    /// The cell it was dropped on, `[row, column]`.
    pub to: [u32; 2],
}

/// A project file's text the user edited, as a view reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEdit {
    /// The file's item, `file/<path>`.
    pub item: String,
    /// Its new text.
    pub text: String,
    /// The SHA-256 of the file the edit started from.
    pub base_sha256: String,
}

/// A drag to reorder: `key` was dropped at position `to`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reorder {
    /// The item moved.
    pub key: String,
    /// Where it was dropped, as an index among the items shown.
    pub to: usize,
}

/// What a view reports of one frame, for packs to act on.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ViewResponse {
    /// The key of the item (or node, or tile) clicked.
    pub clicked: Option<String>,
    /// The key under the pointer.
    pub hovered: Option<String>,
    /// A region the user dragged out, in the component's selector shape.
    pub region: Option<Region>,
    /// Fields edited, when edits are wanted.
    pub edits: Vec<FieldEdit>,
    /// Project files' text edited, when edits are wanted.
    pub file_edits: Vec<FileEdit>,
    /// A drag to reorder, when it is wanted.
    pub reorder: Option<Reorder>,
    /// The key of the item whose own menu was asked to duplicate it, when
    /// that is wanted.
    pub duplicate: Option<String>,
    /// The pan the user dragged, in points, when navigation is wanted.
    pub pan: Option<[f32; 2]>,
    /// The zoom factor the user asked for this frame (1.0 is none).
    pub zoom: Option<f32>,
    /// The pan and zoom to keep, exactly, when navigation is wanted: a
    /// chart zoomed by a pinch, or to show all of it (which may go under
    /// the least zoom a factor is kept to).
    pub view: Option<([f32; 2], f32)>,
    /// The user asked to fit the content again (no pan, no zoom).
    pub fit: bool,
    /// A finished paint stroke, the pointer's path in the picture's
    /// pixels, when painting is wanted.
    pub stroke: Option<Vec<[i64; 2]>>,
    /// A click on the picture, in its pixels, when painting is wanted.
    pub tap: Option<[i64; 2]>,
    /// A finished paint gesture's cells `[row, column]`, in the order it
    /// passed them (one, for a click), when cells are wanted: reported
    /// once, when the gesture ends.
    pub cells: Vec<[u32; 2]>,
    /// A thing on a tile map dragged to another cell, when cells are
    /// wanted: reported once, when the drag ends.
    pub marker: Option<MarkerMove>,
    /// The fix of a part that can't be shown was pressed (a tile map not
    /// made, or not held to its contract, started over empty), when cells
    /// are wanted: the pack that paints writes it.
    pub fix: bool,
    /// Where the user asked the playhead to go, when transport is wanted.
    pub seek: Option<u64>,
    /// How long the content runs, from a timeline view, for the transport.
    pub timeline: Option<Timeline>,
    /// The file whose sound the timeline plays, as its item and slot: a
    /// sound, or a video's soundtrack. The host plays it while the
    /// playhead plays.
    pub sound: Option<(String, String)>,
    /// An item dragged to a new place in time or space: its position
    /// field's new value, when arranging is wanted.
    pub placed: Option<FieldEdit>,
    /// A rectangle left for the host (a webview, a video player).
    pub surface: Option<SurfacePlacement>,
    /// A file of the project the user asked to open in the app its type
    /// opens with (a press of a file's Open button), by its
    /// project-relative path: the host opens it.
    pub open_file: Option<String>,
    /// What the view shows has nothing for the controls that act on it to
    /// act on (a picture that couldn't be loaded: no zoom, no brush; a
    /// video with no frames to play): the panel withholds those packs'
    /// controls from the next frame, and stops a playhead that was
    /// playing. Said fresh each time the view draws.
    pub inert: bool,
}

impl ViewResponse {
    /// Whether the user did anything a pack could act on.
    pub fn is_idle(&self) -> bool {
        *self == Self::default()
    }
}

/// A catalog component's renderer.
pub trait ViewComponent: Send + Sync {
    /// The catalog id, such as `view.table`.
    fn id(&self) -> &'static str;

    /// Draw `slice` into `ui`, never wider than the room it has, and
    /// report what the user did. `state` is this instance's own view state.
    fn render(
        &self,
        ui: &mut Ui,
        cx: &ViewCx<'_>,
        slice: &ModelSlice,
        props: &Props<'_>,
        state: &mut ComponentState,
    ) -> ViewResponse;
}

/// The view that draws nothing, for an id the registry has no view for: a
/// component is checked when the panel is prepared, so this is only what a
/// lookup falls back to.
pub struct NoView;

impl ViewComponent for NoView {
    fn id(&self) -> &'static str {
        ""
    }

    fn render(
        &self,
        _ui: &mut Ui,
        _cx: &ViewCx<'_>,
        _slice: &ModelSlice,
        _props: &Props<'_>,
        _state: &mut ComponentState,
    ) -> ViewResponse {
        ViewResponse::default()
    }
}

/// Where a panel's mutations came from: the panel, by id.
pub fn panel_origin(panel_id: &str) -> Origin {
    Origin::Panel {
        id: panel_id.to_owned(),
    }
}

#[cfg(test)]
mod tests;
