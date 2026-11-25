//! What a host gives a [`crate::PanelView`], and what the view gives back.
//!
//! The panel is sans-IO. The host resolves bindings to slices and keeps
//! them live ([`PanelHost`]); each frame the view returns a
//! [`FrameOutput`]: the mutation batches to apply (as the user, with the
//! panel as origin), the agent and run requests to dispatch, the errors to
//! show, and whether the view state changed (for the host to debounce into
//! the session file). The view never writes, dispatches or runs anything
//! itself.

use panel_spec::slice::{ModelSlice, Mutation, ViewState};
use panel_spec::{ActionKey, Binding, Origin, PanelError};

use crate::pack::{InvokeRequest, RunRequest};
use crate::view::{SurfacePlacement, ViewHost};

/// The host side of a panel: everything a view needs that is not in the
/// spec, behind one trait.
pub trait PanelHost: ViewHost {
    /// Resolve `binding` to a slice. `state` holds the selections the
    /// binding may name (`$asset`), each non-empty (an empty selection is
    /// answered by the panel with its empty state, without asking). A
    /// binding that cannot resolve answers `Empty` with a hint, or
    /// `Pending` while a transform runs.
    fn resolve(&self, binding: &Binding, state: &ViewState) -> ModelSlice;

    /// Where `key` went when it was merged into another item: the
    /// survivor. A selection on a merged item follows it. `None` when the
    /// item is simply gone.
    fn tombstone(&self, _key: &str) -> Option<String> {
        None
    }
}

/// One interaction's mutations, as one batch.
#[derive(Debug, Clone, PartialEq)]
pub struct Submission {
    /// Where it came from: this panel.
    pub origin: Origin,
    /// The component instance whose pack emitted it.
    pub component: String,
    /// The pack that emitted it.
    pub pack: String,
    /// The mutations, already checked against the pack's `emits`.
    pub mutations: Vec<Mutation>,
}

/// A person's press of Refresh on a binding whose heavy transform has not
/// produced anything yet.
#[derive(Debug, Clone, PartialEq)]
pub struct RefreshRequest {
    /// The component instance whose binding is pending.
    pub component: String,
    /// Its binding, with named bindings expanded; the host reads the
    /// selections it names from the view state.
    pub binding: Binding,
}

/// What one frame of a panel asks of its host.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FrameOutput {
    /// Mutation batches to apply, as the user.
    pub submissions: Vec<Submission>,
    /// Agents to ask, from a button press.
    pub invokes: Vec<InvokeRequest>,
    /// Commands to run (behind the host's approvals), from a button press.
    pub runs: Vec<RunRequest>,
    /// Buttons' work to stop (a Stop pressed beside a running button), by
    /// key.
    pub stops: Vec<ActionKey>,
    /// Agents (by id) and command items (by key) to check again whether
    /// they can run, from a press.
    pub rechecks: Vec<String>,
    /// Bindings with a heavy transform to start, from a Refresh press.
    pub refreshes: Vec<RefreshRequest>,
    /// Things the panel dropped or refused: a pack output outside its
    /// whitelist, a write to an undeclared selection.
    pub errors: Vec<PanelError>,
    /// The selections that changed this frame.
    pub selections_changed: Vec<String>,
    /// Items the user clicked in a view with nothing else to do on a
    /// click (no pack takes it), by key: the host opens what it can open
    /// of them (a task in its drawer, a file in its editor) and leaves the
    /// rest.
    pub opens: Vec<String>,
    /// Files of the project the user asked to open in the apps their
    /// types open with (a press of a file's Open button), by
    /// project-relative path. Only ever from a press.
    pub open_files: Vec<String>,
    /// Whether the view state changed, for the host to save (debounced).
    pub state_changed: bool,
    /// The rectangles views left this frame for the host to fill or put a
    /// native surface over (a webview, a video player, a live preview).
    pub surfaces: Vec<SurfacePlacement>,
    /// The sounds the timelines drawn this frame play, for the host to
    /// play the one whose playhead plays.
    pub sounds: Vec<SoundShown>,
    /// The gestures on timelines this frame that move their sound.
    pub presses: Vec<TimelinePress>,
}

/// A gesture on a timeline that moves its sound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelinePress {
    /// The component instance whose timeline it was.
    pub component: String,
    /// What it does to the sound.
    pub press: crate::playback::Press,
}

/// A timeline drawn this frame and the file whose sound it plays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundShown {
    /// The component instance that drew it; its playhead is the view
    /// state's [`ViewState::playback`] under this key.
    pub component: String,
    /// The item whose file it is.
    pub item: String,
    /// The slot the file is in, as the view addressed it.
    pub slot: String,
}

impl FrameOutput {
    /// Whether the frame asked for nothing.
    pub fn is_quiet(&self) -> bool {
        *self == Self::default()
    }

    /// Every mutation of every submission, in order.
    pub fn mutations(&self) -> Vec<&Mutation> {
        self.submissions
            .iter()
            .flat_map(|submission| submission.mutations.iter())
            .collect()
    }
}

#[cfg(test)]
mod tests;
