//! The controller half of a component: [`ControllerPack`], what it is
//! given ([`PackCx`], the slice, the view's [`ViewResponse`]) and what it
//! returns ([`PackOutput`]).
//!
//! Packs run after the view renders, and they are for people only: agents
//! never use them. A pack never writes to a store, never starts a run and
//! never edits a selection directly. It returns mutations, selection
//! writes and requests, and the host checks each against the pack's catalog
//! entry (its `emits` whitelist, whether it may write a selection) before
//! anything leaves the panel.

use std::collections::BTreeMap;

use egui::{Id, Ui};
use panel_spec::slice::{
    ModelSlice, Mutation, MutationKind, Playback, Region, SelectionValue, SliceItem, ViewState,
};
use panel_spec::{ActionKey, Binding, EditPolicy, PackRef, PanelError, SelectionDecl};
use serde_json::{Map, Value};

use crate::theme::Theme;
use crate::view::{ViewHost, ViewNeeds, ViewResponse};

/// A request to ask an agent to work on what the panel shows. Never a
/// mutation: the host dispatches it (from this user gesture) and the
/// agent's outputs come back through the store.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct InvokeRequest {
    /// The agent to ask.
    pub agent: String,
    /// The prompt, rendered from the pack's template at the press.
    pub prompt: String,
    /// The template it was rendered from, as the spec wrote it.
    pub template: String,
    /// The keys of the items it works on: the pack's fixed `item` (a key,
    /// or what a `$selection` holds), else the items the component is
    /// bound to.
    pub items: Vec<String>,
    /// The one part of its item it fills, from the pack's `slot` param.
    pub slot: Option<String>,
    /// Whether the context is fixed: the pack names an `item`, or its
    /// component is bound to one. With a `slot`, the run is fed exactly
    /// `items` and may change only that part; without one, `items` is what
    /// it works from.
    pub only: bool,
    /// The region the agent should work on, when one is selected.
    pub region: Option<Region>,
    /// How much read-only surround to give around the region, as a
    /// fraction, from the pack's `halo` param.
    pub halo: Option<f64>,
    /// With a `slot` that keeps several pictures, which of them to draw,
    /// from the pack's `pieces` param: `remake` (each again, in place),
    /// `missing` (those whose file is gone) or `add` (one more).
    pub pieces: Option<String>,
    /// The keys of the items it copies for its agent, from the pack's
    /// `copy` param (a key, or what a `$selection` holds): source material
    /// for the run to place, never what it changes.
    pub copy: Vec<String>,
    /// What the user typed in the button's request box, trimmed, when the
    /// pack has an `input` param: their own words, which the prompt holds
    /// where its template says `{{input}}`. `None` for a button with no
    /// request box.
    pub typed: Option<String>,
}

impl InvokeRequest {
    /// The button's work it is, as the host's live states key it.
    pub fn key(&self) -> ActionKey {
        ActionKey::agent(&self.agent, self.items.clone(), self.slot.clone())
    }
}

/// A request to run a command item. Never run by the panel: the host
/// runs it behind its approvals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunRequest {
    /// The command item's key (the bound item, or the pack's `command`).
    pub command: String,
    /// The component instance whose button it is (the panel fills this
    /// in), so a live preview's run goes into its view.
    pub component: String,
}

/// A selection to write.
#[derive(Debug, Clone, PartialEq)]
pub struct SelectionWrite {
    /// The declared selection's name.
    pub name: String,
    /// What it becomes.
    pub value: SelectionValue,
}

/// A creation waiting for the host's confirmation, so its result can be
/// selected once it exists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingCreate {
    /// The kind asked for.
    pub kind: String,
    /// The selection to point at the new item, when the pack names one.
    pub select: Option<String>,
}

/// What a pack returns for one frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PackOutput {
    /// Mutations, one batch.
    pub mutations: Vec<Mutation>,
    /// Selections to write.
    pub selection_writes: Vec<SelectionWrite>,
    /// A request to ask an agent.
    pub invoke: Option<InvokeRequest>,
    /// A request to run a command.
    pub run: Option<RunRequest>,
    /// A creation to follow up once the host confirms it.
    pub pending_create: Option<PendingCreate>,
    /// Stop the button's work that is going (the Stop beside a running
    /// button), by its key.
    pub stop: Option<ActionKey>,
    /// Ask whether this agent (by id) or command item (by key) can run
    /// now: Check again beside a button that can't.
    pub recheck: Option<String>,
    /// What the pack refused to do itself, for the host's banner: a
    /// prompt template that names something the panel hasn't.
    pub errors: Vec<PanelError>,
    /// A gesture on the timeline that moves its sound (the transport's).
    pub press: Option<crate::playback::Press>,
}

impl PackOutput {
    /// Whether it asks for nothing.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// What of it only looks: the selections it writes and where its
    /// playback moves. What would change the project or start work (its
    /// mutations, a creation, an agent or run request, a stop, a check
    /// again) is left out, with the errors about them: a panel that is
    /// only looked at does none of it ([`crate::PanelView::set_look_only`]).
    pub fn looking(self) -> Self {
        Self {
            selection_writes: self.selection_writes,
            press: self.press,
            ..Self::default()
        }
    }
}

/// Whether the pack `spec` describes changes the project or starts work,
/// by its catalog entry: it emits mutations, or may ask an agent or run a
/// command. One that only selects, moves the view or plays does not.
pub fn acts(spec: &panel_spec::PackSpec) -> bool {
    !spec.emits.is_empty() || spec.emits_from_params || spec.may_invoke || spec.may_run
}

/// What a pack is given besides the slice.
pub struct PackCx<'a> {
    /// The look.
    pub theme: &'a Theme,
    /// What the host offers.
    pub host: &'a dyn ViewHost,
    /// The component instance's id, which scopes the pack's state.
    pub instance: &'a str,
    /// An id unique to this pack on this instance, for egui state.
    pub id: Id,
    /// The pack as the spec attached it, with its params.
    pub attached: &'a PackRef,
    /// The panel's declared selections.
    pub decls: &'a BTreeMap<String, SelectionDecl>,
    /// The component's binding (named bindings expanded), for a pack that
    /// edits what it points through (the sprite whose frames are shown).
    pub binding: Option<&'a Binding>,
    /// The component's props, its binding's extras among them (the
    /// component's own win), for a pack that reads what the view is told
    /// (a tile map's link and part).
    pub props: &'a Map<String, Value>,
    /// Where the component's playhead is now.
    pub playback: Playback,
    /// The items the component's binding's item links to, as its view
    /// has them ([`crate::ViewCx::linked`]).
    pub linked: Option<&'a ModelSlice>,
    /// The rest of the panel, for a pack that reads beyond its component
    /// when pressed (an agent button's prompt names a selection or a
    /// sibling).
    pub scope: &'a dyn Scope,
}

/// What a pack may look up across the whole panel, lazily, at a press.
pub trait Scope {
    /// The item `key`, as some slice of the panel holds it, or as the host
    /// resolves it now.
    fn item(&self, key: &str) -> Option<SliceItem>;

    /// The slice the component in `slot` last resolved to.
    fn slot(&self, slot: &str) -> Option<ModelSlice>;

    /// Every component slot of the spec, in spec order (header entries
    /// have none).
    fn slots(&self) -> Vec<String>;
}

/// The scope of a pack drawn outside a panel (a test): nothing beyond its
/// own slice.
pub struct NoScope;

impl Scope for NoScope {
    fn item(&self, _key: &str) -> Option<SliceItem> {
        None
    }

    fn slot(&self, _slot: &str) -> Option<ModelSlice> {
        None
    }

    fn slots(&self) -> Vec<String> {
        Vec::new()
    }
}

impl PackCx<'_> {
    /// This pack's own persisted state (a draft, a prompt), a JSON map
    /// under the instance and pack ids in the view state.
    pub fn state_key(&self) -> String {
        format!("{}/{}", self.instance, self.attached.id)
    }
}

/// The reason an item's edit policy refuses `kind`, in words, or `None`
/// when it permits it. Disabled controls show this beside them.
pub fn refusal(policy: EditPolicy, kind: MutationKind, what: &str) -> Option<String> {
    if policy.permits(kind) {
        return None;
    }
    Some(match policy {
        EditPolicy::Derived => format!("{what} is derived: change what it is made from instead"),
        EditPolicy::Referenced => format!("{what} points at something outside: edit it there"),
        // An authored item permits everything, so this is a locked one.
        EditPolicy::Locked | EditPolicy::Authored => format!("{what} is locked"),
    })
}

/// The slice's items' keys and the first one's kind, for what a pack
/// names: `("Brand asset", keys)`.
pub fn bound_items(slice: &ModelSlice) -> Vec<String> {
    match slice {
        ModelSlice::Item { item } | ModelSlice::Asset { item, .. } => vec![item.key.clone()],
        ModelSlice::Collection { items } => items.iter().map(|item| item.key.clone()).collect(),
        ModelSlice::Field { item, .. } => vec![item.clone()],
        ModelSlice::Empty { .. }
        | ModelSlice::Pending
        | ModelSlice::Log { .. }
        | ModelSlice::Value { .. } => Vec::new(),
    }
}

/// The edit policy and a name for the item a slice is about, for a pack
/// that edits it: the item's policy and its kind, or `None` for a slice
/// with no single item.
pub fn single_item(slice: &ModelSlice) -> Option<(&panel_spec::slice::SliceItem, EditPolicy)> {
    match slice {
        ModelSlice::Item { item } | ModelSlice::Asset { item, .. } => Some((item, item.policy)),
        _ => None,
    }
}

/// A controller pack's behavior.
pub trait ControllerPack: Send + Sync {
    /// The catalog id, such as `ctl.select`.
    fn id(&self) -> &'static str;

    /// Tell the view what this pack needs of it (edits, reordering,
    /// navigation).
    fn configure(&self, _attached: &PackRef, _needs: &mut ViewNeeds) {}

    /// Whether [`ControllerPack::affordances`] draws anything for `slice`,
    /// so a strip is only made when some pack has controls (or a reason)
    /// to show.
    fn has_affordances(&self, _cx: &PackCx<'_>, _slice: &ModelSlice) -> bool {
        false
    }

    /// Draw this pack's own controls (a button, a prompt box), a disabled
    /// one with its reason, and return what pressing them asks for.
    fn affordances(
        &self,
        _ui: &mut Ui,
        _cx: &PackCx<'_>,
        _state: &mut ViewState,
        _slice: &ModelSlice,
    ) -> PackOutput {
        PackOutput::default()
    }

    /// Turn what the view reported into what the pack emits.
    fn handle_input(
        &self,
        _cx: &PackCx<'_>,
        _state: &mut ViewState,
        _slice: &ModelSlice,
        _response: &ViewResponse,
    ) -> PackOutput {
        PackOutput::default()
    }
}

/// The pack that does nothing, for an id the registry has no pack for: an
/// attached pack is checked when the panel is prepared, so this is only
/// what a lookup falls back to.
pub struct NoPack;

impl ControllerPack for NoPack {
    fn id(&self) -> &'static str {
        ""
    }
}

#[cfg(test)]
mod tests;
