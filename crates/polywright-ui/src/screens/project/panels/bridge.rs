//! `ctl.web_bridge`: the controller pack between a `view.web` page and its
//! component, the window's own (it speaks to a webview), added to each
//! panel's registry beside the built-in packs.
//!
//! Each frame the pack is handed the component's resolved slice and keeps
//! it for the page (`pw.slice()`, and `pw.onChange` whenever it changes:
//! [`super::surfaces`] delivers it), serialized only when it changed.
//!
//! What the page proposes (`pw.propose(mutation)`) is never applied on its
//! own: a page runs whatever its author (often an agent) wrote, and the
//! window can't tell a click inside it from a script. Each proposal is
//! read (one that isn't a mutation, or that would change something the
//! component isn't bound to, is refused with why) and parked on the
//! panel's strip ("This page wants to make 2 changes"); only the user's
//! Apply hands the parked ones to the pack's output, where the panel
//! checks them against the `emits` the spec declared before they are
//! submitted as the user, from the panel. Discard drops them. A page that
//! floods is bounded: at most [`MAX_WAITING`] proposals wait to be read,
//! [`MAX_READ`] are read a frame, and [`MAX_PARKED`] wait on the user;
//! the rest are dropped and said so.
//!
//! ```text
//! page ── pw.propose ──▶ web host ──▶ BridgeState.proposals ──▶ WebBridge
//!   ▲                                         parked ◀── read, on the slice
//!   │                     strip: [Apply] ──▶ approved ──▶ WebBridge output
//!   └── slice port ◀── BridgeState.slices ◀── slice ───────────────┘
//!                       panel enforces emits ──▶ Submit (user, panel)
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};

use panel_egui::enforce::Bound;
use panel_egui::pack::{ControllerPack, PackCx, PackOutput};
use panel_egui::view::ViewResponse;
use panel_spec::hash::ContentHash;
use panel_spec::slice::{ModelSlice, Mutation, ViewState};
use panel_spec::{ErrorCode, PanelError, Where};
use panel_web::Payload;
use serde_json::Value;

/// The pack's id.
pub(crate) const WEB_BRIDGE: &str = "ctl.web_bridge";

/// The most proposals of one component that wait to be read.
pub(crate) const MAX_WAITING: usize = 32;
/// The most proposals of one component read in a frame.
pub(crate) const MAX_READ: usize = 8;
/// The most changes of one component parked for the user.
pub(crate) const MAX_PARKED: usize = 16;

/// A bridged component's slice, as its page gets it.
#[derive(Debug)]
struct Shared {
    /// The slice, to tell when it changed.
    slice: ModelSlice,
    /// It as JSON, serialized once per change.
    payload: Payload,
    /// The payload's fingerprint.
    hash: ContentHash,
}

/// What one panel's web bridges share with its web views.
#[derive(Debug, Default)]
pub(crate) struct BridgeState {
    /// The panel's id, for where a refusal happened.
    panel: String,
    /// Each bridged component's slice, by instance.
    slices: Mutex<BTreeMap<String, Shared>>,
    /// What each component's page proposed and the pack hasn't read yet.
    proposals: Mutex<BTreeMap<String, Vec<Value>>>,
    /// What each component's page proposed, read, waiting on the user.
    parked: Mutex<BTreeMap<String, Vec<Mutation>>>,
    /// The components whose parked changes the user applied.
    approved: Mutex<BTreeSet<String>>,
    /// Proposals refused before the panel saw them.
    problems: Mutex<Vec<PanelError>>,
}

impl BridgeState {
    /// The bridges of the panel `panel`.
    pub(crate) fn new(panel: &str) -> Self {
        Self {
            panel: panel.to_owned(),
            ..Self::default()
        }
    }

    /// The slice of the bridged component `instance` as its page gets it,
    /// with its fingerprint, when it has a bridge and was drawn.
    pub(crate) fn payload(&self, instance: &str) -> Option<(Payload, ContentHash)> {
        guard(&self.slices)
            .get(instance)
            .map(|shared| (shared.payload.clone(), shared.hash))
    }

    /// Whether the component `instance` has a bridge and was drawn.
    pub(crate) fn bridged(&self, instance: &str) -> bool {
        guard(&self.slices).contains_key(instance)
    }

    /// The page of `instance` proposed `value`: one mutation or a list.
    /// Past [`MAX_WAITING`] waiting, the rest are dropped and said so.
    pub(crate) fn propose(&self, instance: &str, value: Value) {
        let many = match value {
            Value::Array(many) => many,
            one => vec![one],
        };
        let mut proposals = guard(&self.proposals);
        let kept = proposals.entry(instance.to_owned()).or_default();
        let room = MAX_WAITING.saturating_sub(kept.len());
        let dropped = many.len().saturating_sub(room);
        kept.extend(many.into_iter().take(room));
        drop(proposals);
        if dropped > 0 {
            self.refuse(
                instance,
                format!("the page proposed too many changes at once, so {dropped} were dropped"),
            );
        }
    }

    /// Whether some proposal waits to be read.
    pub(crate) fn has_proposals(&self) -> bool {
        guard(&self.proposals)
            .values()
            .any(|waiting| !waiting.is_empty())
    }

    /// Each component's changes waiting on the user, by instance.
    pub(crate) fn parked(&self) -> BTreeMap<String, Vec<Mutation>> {
        guard(&self.parked).clone()
    }

    /// The user applied the changes `instance`'s page proposed: they go
    /// out at the pack's next frame.
    pub(crate) fn approve(&self, instance: &str) {
        guard(&self.approved).insert(instance.to_owned());
    }

    /// The user discarded the changes `instance`'s page proposed.
    pub(crate) fn discard(&self, instance: &str) {
        guard(&self.parked).remove(instance);
        guard(&self.approved).remove(instance);
    }

    /// Refuse something of `instance`'s page, saying why.
    fn refuse(&self, instance: &str, why: String) {
        let at = Where::new()
            .panel(self.panel.clone())
            .component(instance)
            .pack(WEB_BRIDGE);
        let refused = PanelError::new(ErrorCode::SchemaViolation, why).at(at);
        guard(&self.problems).push(refused);
    }

    /// Read up to [`MAX_READ`] of `instance`'s waiting proposals against
    /// what it shows: a mutation on it is parked for the user, anything
    /// else refused.
    fn read(&self, instance: &str, bound: Bound<'_>) {
        let proposed: Vec<Value> = {
            let mut proposals = guard(&self.proposals);
            let waiting = proposals.entry(instance.to_owned()).or_default();
            let read = waiting.len().min(MAX_READ);
            waiting.drain(..read).collect()
        };
        for value in proposed {
            match serde_json::from_value::<Mutation>(value) {
                Ok(mutation) if bound.covers(&mutation) => {
                    let mut parked = guard(&self.parked);
                    let kept = parked.entry(instance.to_owned()).or_default();
                    if kept.len() < MAX_PARKED {
                        kept.push(mutation);
                        continue;
                    }
                    drop(parked);
                    self.refuse(
                        instance,
                        format!(
                            "the page already waits on {MAX_PARKED} changes, so another was dropped"
                        ),
                    );
                }
                Ok(mutation) => self.refuse(
                    instance,
                    format!(
                        "the page may only change what it is bound to, so its change to {} was dropped",
                        mutation.subject()
                    ),
                ),
                Err(error) => self.refuse(
                    instance,
                    format!("the page proposed something that isn't a mutation: {error}"),
                ),
            }
        }
    }

    /// The proposals refused since the last call.
    pub(crate) fn take_problems(&self) -> Vec<PanelError> {
        std::mem::take(&mut *guard(&self.problems))
    }
}

/// `mutex`'s value, even after a panic elsewhere. Only the window's thread
/// touches the bridge (the pack in its frame, the web host as it fills the
/// views), so the lock is always free and taking it never waits.
fn guard<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.try_lock() {
        Ok(held) => held,
        Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
        Err(TryLockError::WouldBlock) => panic!("the web bridge is only used from the window"),
    }
}

/// The pack, for one panel's bridges.
pub(crate) struct WebBridge {
    /// What it shares with the panel's web views.
    pub(crate) state: Arc<BridgeState>,
}

impl ControllerPack for WebBridge {
    fn id(&self) -> &'static str {
        WEB_BRIDGE
    }

    fn handle_input(
        &self,
        cx: &PackCx<'_>,
        _state: &mut ViewState,
        slice: &ModelSlice,
        _response: &ViewResponse,
    ) -> PackOutput {
        let shared = &self.state;
        {
            let mut slices = guard(&shared.slices);
            let same = slices
                .get(cx.instance)
                .is_some_and(|kept| kept.slice == *slice);
            if !same {
                let json = serde_json::to_value(slice).unwrap_or(Value::Null);
                let payload = Payload::json(&json);
                let hash = payload.hash();
                let kept = Shared {
                    slice: slice.clone(),
                    payload,
                    hash,
                };
                slices.insert(cx.instance.to_owned(), kept);
            }
        }
        let bound = Bound {
            slice,
            binding: cx.binding,
        };
        shared.read(cx.instance, bound);
        let mut out = PackOutput::default();
        if guard(&shared.approved).remove(cx.instance) {
            out.mutations = guard(&shared.parked)
                .remove(cx.instance)
                .unwrap_or_default();
        }
        out
    }
}

#[cfg(test)]
mod tests;
