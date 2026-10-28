//! `ctl.web_bridge`: the controller pack between a `view.web` page and its
//! component, the window's own (it speaks to a webview), added to each
//! panel's registry beside the built-in packs.
//!
//! Each frame the pack is handed the component's resolved slice and keeps
//! it, as JSON, for the page (`pw.slice()`, and `pw.onChange` whenever it
//! changes: [`super::web_surfaces`] delivers it). What the page proposed
//! since (`pw.propose(mutation)`) comes back as the pack's mutations, so
//! the panel checks each against the `emits` the spec declared for the
//! pack before it is submitted like any other pack's: as the user, from
//! the panel. A proposal that isn't a mutation is refused with why.
//!
//! ```text
//! page ── pw.propose ──▶ web host ──▶ BridgeState.proposals ──▶ WebBridge
//!   ▲                                                              │
//!   └── slice port ◀── BridgeState.slices ◀── slice ───────────────┘
//!                       panel enforces emits ──▶ Submit (user, panel)
//! ```

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};

use panel_egui::pack::{ControllerPack, PackCx, PackOutput};
use panel_egui::view::ViewResponse;
use panel_spec::slice::{ModelSlice, Mutation, ViewState};
use panel_spec::{ErrorCode, PanelError, Where};
use serde_json::Value;

/// The pack's id.
pub(crate) const WEB_BRIDGE: &str = "ctl.web_bridge";

/// What one panel's web bridges share with its web views.
#[derive(Debug, Default)]
pub(crate) struct BridgeState {
    /// The panel's id, for where a refusal happened.
    panel: String,
    /// Each bridged component's slice, as JSON, by instance.
    slices: Mutex<BTreeMap<String, Value>>,
    /// What each component's page proposed and the pack hasn't taken yet.
    proposals: Mutex<BTreeMap<String, Vec<Value>>>,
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

    /// The slice of the bridged component `instance`, as JSON, when it has
    /// a bridge and was drawn.
    pub(crate) fn slice(&self, instance: &str) -> Option<Value> {
        guard(&self.slices).get(instance).cloned()
    }

    /// The page of `instance` proposed `value`: one mutation or a list.
    pub(crate) fn propose(&self, instance: &str, value: Value) {
        let mut proposals = guard(&self.proposals);
        let kept = proposals.entry(instance.to_owned()).or_default();
        match value {
            Value::Array(many) => kept.extend(many),
            one => kept.push(one),
        }
    }

    /// Whether some proposal waits for its pack.
    pub(crate) fn has_proposals(&self) -> bool {
        guard(&self.proposals)
            .values()
            .any(|waiting| !waiting.is_empty())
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
        let json = serde_json::to_value(slice).unwrap_or(Value::Null);
        guard(&shared.slices).insert(cx.instance.to_owned(), json);
        let proposed = guard(&shared.proposals)
            .remove(cx.instance)
            .unwrap_or_default();
        let mut out = PackOutput::default();
        for value in proposed {
            match serde_json::from_value::<Mutation>(value) {
                Ok(mutation) => out.mutations.push(mutation),
                Err(error) => {
                    let at = Where::new()
                        .panel(shared.panel.clone())
                        .component(cx.instance)
                        .pack(WEB_BRIDGE);
                    let refused = PanelError::new(
                        ErrorCode::SchemaViolation,
                        format!("the page proposed something that isn't a mutation: {error}"),
                    )
                    .at(at);
                    guard(&shared.problems).push(refused);
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests;
