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

use egui::{Id, TextureId, Ui};
use panel_spec::slice::{ModelSlice, Region};
use panel_spec::{EditPolicy, Origin};
use serde_json::{Map, Value};

use crate::theme::Theme;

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

    /// The items of `kind` a ref field can point at, as `(key, label)`.
    fn pickable(&self, _kind: &str) -> Vec<(String, String)> {
        Vec::new()
    }

    /// A texture for the picture in `slot` of item `item`, at most
    /// `max_side` pixels on a side, or `None` while there is none (not
    /// made, not decoded yet): views draw a placeholder then. The host
    /// owns decoding and uploading, off the frame.
    fn image(&self, _item: &str, _slot: &str, _max_side: u32) -> Option<TextureId> {
        None
    }

    /// The edit policy of `kind`'s items, for a control that has no item
    /// yet (a New button).
    fn kind_policy(&self, _kind: &str) -> EditPolicy {
        EditPolicy::Authored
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
    /// Drag to reorder is reported.
    pub reorder: bool,
    /// Pan and zoom are reported.
    pub navigate: bool,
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
    /// A drag to reorder, when it is wanted.
    pub reorder: Option<Reorder>,
    /// The pan the user dragged, in points, when navigation is wanted.
    pub pan: Option<[f32; 2]>,
    /// The zoom factor the user asked for this frame (1.0 is none).
    pub zoom: Option<f32>,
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
