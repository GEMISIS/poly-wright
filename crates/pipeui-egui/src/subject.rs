//! Editors bound to a subject: the record they edit, by key
//! ([`pipeui_core::wellknown::Subject`]).
//!
//! An editor's state (a form's draft, dirty and touched fields; a
//! document element's picture, map, cut or animation, and its undo) belongs to the
//! record it was made for. When the `subject` port names another record,
//! the state for the one it had is parked under that record's key and the
//! state parked for the new one comes back, or a fresh one: each record
//! shows its own edits, never another's, and a save goes to the record the
//! edits were made on. The parked states are kept while the panel is
//! shown, the most recent [`PARKED`] of them, and forms' drafts are saved
//! per key with the panel's UI state.

use pipeui_core::payload::Payload;
use pipeui_core::wellknown::{Subject, keys_of};

use crate::editor::animation::AnimationState;
use crate::editor::lanes::LanesState;
use crate::editor::raster::RasterState;
use crate::editor::tile_grid::GridState;
use crate::form::FormState;
use crate::view::ElemState;

/// The most records' states an editor keeps besides the open one; past
/// it, the oldest without unsaved edits go first.
pub const PARKED: usize = 32;

/// The kinds that edit a subject: with a `subject` piped to them and no
/// record open, they offer nothing to edit.
pub const EDITORS: [&str; 5] = ["form", "raster", "tile_grid", "lanes", "animation"];

/// What such an editor says while no record is open.
pub const NOTHING_OPEN: &str = "Nothing is open to edit yet: pick one first.";

/// One record's editor state, kept while another record is open.
#[derive(Debug, Default)]
pub(crate) struct Parked {
    /// A form's edits.
    pub form: Option<FormState>,
    /// A raster's picture and history.
    pub raster: Option<Box<RasterState>>,
    /// A tile grid's map and history.
    pub grid: Option<Box<GridState>>,
    /// A lanes element's cut and history.
    pub lanes: Option<Box<LanesState>>,
    /// An animation's document and history.
    pub animation: Option<Box<AnimationState>>,
}

impl Parked {
    /// Whether it holds nothing.
    fn is_empty(&self) -> bool {
        self.form.is_none()
            && self.raster.is_none()
            && self.grid.is_none()
            && self.lanes.is_none()
            && self.animation.is_none()
    }

    /// Whether it has edits not saved.
    pub fn dirty(&self) -> bool {
        self.form.as_ref().is_some_and(|form| form.dirty)
            || self.raster.as_ref().is_some_and(|raster| raster.dirty())
            || self.grid.as_ref().is_some_and(|grid| grid.dirty())
            || self.lanes.as_ref().is_some_and(|lanes| lanes.dirty())
            || self.animation.as_ref().is_some_and(|anim| anim.dirty())
    }
}

/// The subject `payload` reached an editor whose state is `state`: rebind
/// it to the record it names; forget the states kept for records the
/// subject no longer lists; and, for a form whose save of this record
/// came back as saved, call it clean.
pub(crate) fn arrived(state: &mut ElemState, payload: &Payload) {
    let value = payload.as_json().unwrap_or_default();
    let subject = Subject::of(&value);
    state.rebind(subject.as_ref().map(|subject| subject.key.clone()));
    if let Some(keys) = keys_of(&value) {
        state.parked.retain(|(key, _)| keys.contains(key));
    }
    if let (Some(form), Some(subject)) = (&mut state.form, &subject) {
        form.landed(&subject.fields());
    }
}

impl ElemState {
    /// The editor's subject is now the record `key` (or none): the state
    /// for the record it had is parked under that record's key, and the
    /// state parked for `key`, or a fresh one, is the editor's. A state
    /// made with no record open belongs to none and is dropped. Each state
    /// that comes back says its dirty and undo state again, as it is.
    pub fn rebind(&mut self, key: Option<String>) {
        if self.subject == key {
            return;
        }
        let outgoing = Parked {
            form: self.form.take(),
            raster: self.raster.take(),
            grid: self.grid.take(),
            lanes: self.lanes.take(),
            animation: self.animation.take(),
        };
        let had_form = outgoing.form.is_some();
        // A record closing leaves nothing to save or undo: say so.
        self.hush = key.is_none() && self.subject.is_some();
        if let Some(old) = self.subject.take().filter(|_| !outgoing.is_empty()) {
            self.park(old, outgoing);
        }
        let at = key
            .as_ref()
            .and_then(|key| self.parked.iter().position(|(parked, _)| parked == key));
        let incoming = at.map(|at| self.parked.remove(at).1).unwrap_or_default();
        self.form = incoming.form;
        self.raster = incoming.raster;
        self.grid = incoming.grid;
        self.lanes = incoming.lanes;
        self.animation = incoming.animation;
        if had_form || self.form.is_some() {
            self.form.get_or_insert_default().resend = true;
        }
        if let Some(raster) = &mut self.raster {
            raster.resend();
        }
        if let Some(grid) = &mut self.grid {
            grid.resend();
        }
        if let Some(lanes) = &mut self.lanes {
            lanes.resend();
        }
        if let Some(animation) = &mut self.animation {
            animation.resend();
        }
        self.subject = key;
    }

    /// Keep `state` as the record `key`'s, the latest; past [`PARKED`],
    /// the oldest clean state goes (the oldest of all when none is clean).
    pub fn park(&mut self, key: String, state: Parked) {
        self.parked.retain(|(parked, _)| *parked != key);
        self.parked.push((key, state));
        while self.parked.len() > PARKED {
            let clean = self.parked.iter().position(|(_, state)| !state.dirty());
            self.parked.remove(clean.unwrap_or(0));
        }
    }
}
