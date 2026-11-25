//! The worker protocol's panel half: what a panel on screen asks of the
//! project's panel host ([`PanelCommand`]) and what it is told back
//! ([`PanelEvent`]).
//!
//! The UI never touches the model store. Each frame a panel's view asks
//! its host for the slice each binding resolves to; the UI's host answers
//! from a cache, and for a binding it has no slice for (or only a stale
//! one) it sends [`PanelCommand::Resolve`] and shows the panel's pending
//! state (or the stale slice) meanwhile. The worker resolves through the
//! store, answers with [`PanelEvent::Slices`], remembers what each slice
//! depends on, and when the store's change bus says something it depends
//! on changed, resolves it again and pushes the new slice unasked.
//!
//! ```text
//!  UI (panel-egui PanelView)          worker (panel host)            store
//!  resolve(binding, state) ─miss─▶ Resolve{key, binding, state} ─▶ resolve
//!  Pending / stale slice      ◀──── Slices{key → slice} ◀────────────┘
//!                                   bus Changed ─▶ re-resolve deps ─▶ Slices
//!  FrameOutput.submissions ───────▶ Submit ─▶ Store::apply (user, panel)
//!                             ◀──── Refused / Created
//!  ctl.run / ctl.invoke press ────▶ Run / Invoke ─▶ runs, tasks
//!  button states              ◀──── Actions{panel, every key's state}
//!  Stop beside a button       ────▶ Stop{key} ─▶ run cancelled, task stopped
//! ```
//!
//! A button's work is keyed by [`ActionKey`]: the command item, or the
//! agent with the items and slot it works on. [`PanelEvent::Actions`]
//! says where each stands (waiting for approval, running, done, failed
//! with why, stopped), whenever one changes and when the panel opens.
//!
//! A slice's key is [`slice_key`]: the binding and the selections it
//! reads, so the UI and the worker name the same slice the same way.

use std::collections::BTreeMap;
use std::sync::Arc;

use panel_spec::slice::{ModelSlice, Mutation, Region, ViewState};
use panel_spec::spec::PanelSpec;
use panel_spec::{Action, ActionKey, Binding, EditPolicy, PanelError};
use serde_json::Value;

use super::{DecodedImage, PreviewSurfaces, TrackInfo};
pub use picks::Picks;

/// A request to the project's panel host, from a panel on screen.
#[derive(Debug, Clone, PartialEq)]
pub enum PanelCommand {
    /// Resolve these bindings of the panel; answered with
    /// [`PanelEvent::Slices`], and again whenever what they show changes.
    Resolve {
        /// The panel.
        panel: String,
        /// The bindings, each with the selections it reads.
        requests: Vec<SliceRequest>,
    },
    /// Start the heavy transform steps of these bindings that are missing
    /// or stale (a person's Refresh; nothing else starts them), then
    /// answer as [`PanelCommand::Resolve`] does, pending until they end.
    Refresh {
        /// The panel.
        panel: String,
        /// The bindings, each with the selections it reads.
        requests: Vec<SliceRequest>,
    },
    /// Apply one interaction's mutations as the user, from the panel.
    /// Refusals come back as [`PanelEvent::Refused`]; a creation as
    /// [`PanelEvent::Created`].
    Submit {
        /// The panel.
        panel: String,
        /// The component instance whose pack emitted them.
        component: String,
        /// The pack.
        pack: String,
        /// The mutations, already checked against the pack's `emits`.
        mutations: Vec<Mutation>,
    },
    /// The user pressed an agent button (`ctl.invoke`): start the agent on
    /// what the component is bound to.
    Invoke {
        /// The panel.
        panel: String,
        /// What to ask.
        ask: InvokeAsk,
    },
    /// The user pressed a run button (`ctl.run`): run the command item,
    /// behind the project's approvals.
    Run {
        /// The panel.
        panel: String,
        /// The `command` item's key.
        command: String,
    },
    /// The user answered a run's approval strip.
    Approve {
        /// The panel.
        panel: String,
        /// The run waiting.
        run: u64,
        /// The answer.
        verdict: RunVerdict,
    },
    /// The user stopped a run.
    Cancel {
        /// The panel.
        panel: String,
        /// The run.
        run: u64,
    },
    /// The user pressed Stop beside a button whose work is going (a
    /// command's run, waiting or running, or an agent's call): stop it.
    /// Its state goes to [`ActionState::Stopped`](panel_spec::ActionState).
    Stop {
        /// The panel.
        panel: String,
        /// The button's work.
        action: ActionKey,
    },
    /// The user asked whether `agents` can run now (Check again beside an
    /// agent or run button that can't): checked again, nothing started.
    CheckAgents {
        /// The panel.
        panel: String,
        /// The agents, by id, and the `command` items, by key.
        agents: Vec<String>,
    },
    /// The user asked for a panel, in their own words ("New panel", a
    /// suggested panel's Add, the chat's `/panel`): the panel builder
    /// arranges it from the project's kinds, with no turn of the Project
    /// Agent. Its task's card shows in the open conversation; when the
    /// panel is made, [`PanelEvent::Built`] says so, and when it can't
    /// be, a notice there says why in full. Only ever a person's gesture.
    Build {
        /// What the panel is for, as they wrote it.
        request: String,
        /// The panel to change, by id; `None` for a new panel.
        panel: Option<String>,
    },
    /// The user asked the Project Agent to fix the panel's problems.
    AskFix {
        /// The panel.
        panel: String,
        /// The problems, as the panel shows them.
        errors: Vec<PanelError>,
    },
    /// The user asked for a panel that can be updated
    /// ([`HostedPanel::can_update`]) to be: its arrangement is compiled
    /// again and saved as a new version of the panel, the one before kept
    /// to go back to. A panel that no longer compiles is left as it was,
    /// and why comes back as [`PanelEvent::Refused`].
    Recompile {
        /// The panel.
        panel: String,
    },
    /// The user edited an agent button's prompt template in the Spec
    /// drawer: checked, and saved into the panel's spec as a new version.
    /// Problems come back as [`PanelEvent::Refused`].
    EditPrompt {
        /// The panel.
        panel: String,
        /// The button's component instance: its slot, or `header[0]`.
        instance: String,
        /// Which of the instance's controllers the button is.
        pack: usize,
        /// The template, as the user wrote it.
        template: String,
    },
    /// The panel's view state changed: kept on this machine, written once
    /// changes settle.
    SaveViewState {
        /// The panel.
        panel: String,
        /// The whole state.
        state: ViewState,
    },
    /// Decode the picture in `slot` of `item`; answered with
    /// [`PanelEvent::Picture`].
    LoadPicture {
        /// The panel.
        panel: String,
        /// The item's key.
        item: String,
        /// The asset slot.
        slot: String,
        /// The part's `sha256` as the asking slice shows it, echoed in
        /// the answer so an answer to an older ask can be told apart.
        sha256: Option<String>,
    },
    /// Decode the frame shown `at_ms` into the video in `slot` of `item`
    /// (a poster, a scrub position, a thumbnail); answered with
    /// [`PanelEvent::Frame`].
    LoadFrame {
        /// The panel.
        panel: String,
        /// The item's key.
        item: String,
        /// The asset slot.
        slot: String,
        /// Where in the video, in milliseconds.
        at_ms: u64,
        /// The part's `sha256` as the asking slice shows it, echoed in
        /// the answer.
        sha256: Option<String>,
    },
    /// Decode the image layer `layer` of the working copy of `slot` of
    /// `item`; answered with [`PanelEvent::Layer`].
    LoadLayer {
        /// The panel.
        panel: String,
        /// The item's key.
        item: String,
        /// The asset slot.
        slot: String,
        /// The layer's id.
        layer: String,
    },
    /// Read the sound or video in `slot` of `item` for its length and
    /// loudness; answered with [`PanelEvent::Track`].
    LoadTrack {
        /// The panel.
        panel: String,
        /// The item's key.
        item: String,
        /// The asset slot.
        slot: String,
        /// The part's `sha256` as the asking slice shows it, echoed in
        /// the answer.
        sha256: Option<String>,
    },
    /// The user pressed the run button of a live preview
    /// (`view.preview_frame` with `ctl.run`): run the command item behind
    /// the project's approvals, with a live view its app renders into.
    Preview {
        /// The panel.
        panel: String,
        /// The `command` item's key.
        command: String,
        /// What the preview shows, as its view names it (its command, or
        /// the item it is bound to); echoed in [`PanelEvent::Preview`].
        source: String,
    },
    /// The user settled an open model conflict ([`ConflictCard`]) one of
    /// the ways it offers.
    Settle {
        /// The conflict's id.
        conflict: String,
        /// The option chosen ([`SettleOption::choice`]).
        choice: String,
    },
}

/// An open model conflict, for the badge and decision card on its item:
/// a working copy whose file changed under it, or an agent's change held
/// because its item changed since.
#[derive(Debug, Clone, PartialEq)]
pub struct ConflictCard {
    /// Its id.
    pub id: String,
    /// The item, `kind/id`.
    pub item: String,
    /// What it is, in a short sentence.
    pub title: String,
    /// Why it is still open.
    pub why: String,
    /// The ways to settle it.
    pub options: Vec<SettleOption>,
}

/// One way to settle a [`ConflictCard`].
#[derive(Debug, Clone, PartialEq)]
pub struct SettleOption {
    /// The choice, as [`PanelCommand::Settle`] names it.
    pub choice: String,
    /// Its button's label.
    pub label: String,
    /// What it loses, in a sentence.
    pub loses: String,
}

/// An item record kept as it is but badged: it does not load, or does
/// not fit its kind.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordBadge {
    /// The record's file, project-relative.
    pub path: String,
    /// The item it is named after.
    pub item: Option<String>,
    /// What is wrong.
    pub message: String,
}

/// One binding to resolve.
#[derive(Debug, Clone, PartialEq)]
pub struct SliceRequest {
    /// Its key ([`slice_key`]), echoed back with its slice.
    pub key: String,
    /// The binding, its named bindings expanded.
    pub binding: Binding,
    /// The view state it reads its selections from.
    pub state: ViewState,
}

/// What an agent button asks.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct InvokeAsk {
    /// The agent, by id.
    pub agent: String,
    /// The prompt, rendered from the button's template at the press.
    pub prompt: String,
    /// The template it was rendered from, as the panel's spec wrote it.
    pub template: String,
    /// The keys of the items it works on: the button's fixed `item`, or
    /// what the component is bound to.
    pub items: Vec<String>,
    /// The one part of its item it fills, when the button names a slot.
    pub slot: Option<String>,
    /// Whether the button fixes its context (an `item` param): the run is
    /// fed exactly `items` (and `slot`) and may change only them.
    pub only: bool,
    /// The region selected, when the agent should work on part of it.
    pub region: Option<Region>,
    /// How much read-only surround to give around the region.
    pub halo: Option<f64>,
    /// With a `slot` that keeps several pictures, which of them to draw
    /// (its `pieces` param): each again (the default), the missing, or one
    /// more.
    pub pieces: crate::kind::pieces::PiecesAsk,
    /// The keys of the items the button copies for its agent (its `copy`
    /// param): source material to place where the prompt says, never what
    /// the run changes.
    pub copy: Vec<String>,
    /// What the user typed in the button's request box, when it has one
    /// (its `input` param): their own words, which the prompt holds where
    /// its template says `{{input}}`, and which name the task.
    pub typed: Option<String>,
}

impl InvokeAsk {
    /// The button's work it is, as the panel's live states key it.
    pub fn key(&self) -> ActionKey {
        ActionKey::agent(&self.agent, self.items.clone(), self.slot.clone())
    }
}

/// The user's answer to a run's approval strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RunVerdict {
    /// Run it this once.
    Once,
    /// Run it, and don't ask again for this command in this panel until
    /// it changes (two-way commands only).
    Always,
    /// Don't run it.
    Deny,
}

/// News from the project's panel host.
#[derive(Debug, Clone, PartialEq)]
pub enum PanelEvent {
    /// Every panel of the workspace, checked: on project open, and
    /// whenever a panel file, the workspace or the model's kinds change.
    Listed(Vec<HostedPanel>),
    /// Slices for a panel's bindings, asked for or changed.
    Slices {
        /// The panel.
        panel: String,
        /// Each slice by its key.
        slices: Vec<(String, ModelSlice)>,
        /// How new they are: the host's count of model changes when they
        /// were read. It never goes down, so a slice that arrives with a
        /// lower generation than the one kept for its key is older and is
        /// dropped; an equal one replaces it.
        generation: u64,
    },
    /// The host no longer keeps these slices of a panel live (it keeps at
    /// most so many, the oldest asked for go first, or the panel's spec
    /// changed): a cached copy won't be updated, so it should be dropped
    /// and asked for again when it is needed.
    Untracked {
        /// The panel.
        panel: String,
        /// The slices' keys.
        keys: Vec<String>,
    },
    /// What views need of the model besides slices.
    Model(Arc<ModelSnapshot>),
    /// The store refused some of a panel's mutations, or the host could
    /// not do what it asked.
    Refused {
        /// The panel.
        panel: String,
        /// Why, each agent-legible.
        errors: Vec<PanelError>,
    },
    /// The host did what a panel asked, and has something to say of it:
    /// what a copy left out. Unlike [`PanelEvent::Refused`], nothing the
    /// panel waits on is given up.
    Noted {
        /// The panel.
        panel: String,
        /// What it has to say, each a note.
        notes: Vec<PanelError>,
    },
    /// A panel's create, or its copy into a new item, made an item.
    Created {
        /// The panel.
        panel: String,
        /// The kind.
        kind: String,
        /// The new item's key.
        key: String,
    },
    /// The panel a person asked for ([`PanelCommand::Build`]) was made, or
    /// changed: it is listed, and is the one to show them.
    Built {
        /// The panel.
        panel: String,
    },
    /// A run waits for the user's approval.
    Approval {
        /// The panel.
        panel: String,
        /// What to ask.
        ask: RunAsk,
    },
    /// A run's approval was answered or is no longer waited on.
    ApprovalClosed {
        /// The panel.
        panel: String,
        /// The run.
        run: u64,
    },
    /// Where every button's work on a panel stands: each command run and
    /// agent call its buttons started that is waiting, going, or ended
    /// lately, keyed by command or agent and context. The whole set, which
    /// replaces the one before: sent whenever one changes, and when the
    /// panel opens (rebuilt from the runs going and the tasks its buttons
    /// started, those still running and those that ended while it was
    /// closed).
    Actions {
        /// The panel.
        panel: String,
        /// Each button's work.
        actions: Vec<Action>,
    },
    /// A run started or ended.
    Running {
        /// The panel.
        panel: String,
        /// The run.
        run: u64,
        /// Its title.
        title: String,
        /// Whether it is still going.
        going: bool,
    },
    /// The answer to a [`PanelCommand::LoadPicture`].
    Picture {
        /// The panel.
        panel: String,
        /// The item's key.
        item: String,
        /// The asset slot.
        slot: String,
        /// The `sha256` it was asked at, as the ask said it.
        sha256: Option<String>,
        /// The pixels, or why there are none (a failed or crashed decode
        /// answers too).
        picture: Result<DecodedImage, String>,
    },
    /// The answer to a [`PanelCommand::LoadFrame`].
    Frame {
        /// The panel.
        panel: String,
        /// The item's key.
        item: String,
        /// The asset slot.
        slot: String,
        /// Where in the video it was asked for, in milliseconds.
        at_ms: u64,
        /// The `sha256` it was asked at, as the ask said it.
        sha256: Option<String>,
        /// The pixels, or why there are none (a failed or crashed decode
        /// answers too).
        picture: Result<DecodedImage, String>,
    },
    /// The answer to a [`PanelCommand::LoadLayer`].
    Layer {
        /// The panel.
        panel: String,
        /// The item's key.
        item: String,
        /// The asset slot.
        slot: String,
        /// The layer's id.
        layer: String,
        /// The pixels, or why there are none.
        picture: Result<DecodedImage, String>,
    },
    /// The answer to a [`PanelCommand::LoadTrack`].
    Track {
        /// The panel.
        panel: String,
        /// The item's key.
        item: String,
        /// The asset slot.
        slot: String,
        /// The `sha256` it was asked at, as the ask said it.
        sha256: Option<String>,
        /// What its file says, or why it couldn't be read (a failed or
        /// crashed read answers too).
        track: Result<TrackInfo, String>,
    },
    /// The project's live previews, sent once, when the first opens.
    Surfaces(PreviewSurfaces),
    /// A live preview opened (its surface) or closed (`None`).
    Preview {
        /// The panel.
        panel: String,
        /// The run it is the preview of: a close removes the panel's
        /// preview only when it is this run's.
        run: u64,
        /// What it shows, as [`PanelCommand::Preview`] named it.
        source: String,
        /// Its surface id in [`PreviewSurfaces`], while it is open.
        surface: Option<String>,
    },
    /// Project files changed on disk (relative to the root,
    /// `/`-separated): web views showing them reload.
    FilesChanged(Vec<String>),
}

/// One panel, as the host loaded and checked it.
#[derive(Debug, Clone, PartialEq)]
pub struct HostedPanel {
    /// The panel's id.
    pub id: String,
    /// Its title.
    pub title: String,
    /// Its spec, when it parsed.
    pub spec: Option<Arc<PanelSpec>>,
    /// What its check found: a parse error, or the validation errors.
    pub errors: Vec<PanelError>,
    /// Its view state, as last saved on this machine.
    pub saved: Option<ViewState>,
    /// Whether it can be updated: it was compiled from an arrangement the
    /// project keeps, by an older compiler than this build's, so compiling
    /// it again would draw it as panels are drawn now. Only said; nothing
    /// compiles it again until a person asks ([`PanelCommand::Recompile`]).
    pub can_update: bool,
}

impl HostedPanel {
    /// Whether it can't be shown as it is: it did not parse, or its check
    /// found problems.
    pub fn failed(&self) -> bool {
        self.spec.is_none() || !self.errors.is_empty()
    }
}

/// What views need of the model besides slices: each kind's field schema
/// and edit policy, and the items a ref field can point at.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ModelSnapshot {
    /// Each kind, by id.
    pub kinds: BTreeMap<String, KindView>,
    /// Each kind's items a link's picker may offer, and which of them a
    /// link takes ([`Picks::picks`]).
    pub pickable: Picks,
    /// The model conflicts still open, each badged on its item until it
    /// is settled.
    pub conflicts: Vec<ConflictCard>,
    /// The item records that are kept but do not load or fit.
    pub problems: Vec<RecordBadge>,
    /// The agents that can't run now, by id, each with why (no model the
    /// user set up handles what it works with, the task runner is not
    /// reachable), and the `command` items, by key (`command/<id>`), whose
    /// program isn't there. One not listed can run, or was not checked yet.
    pub unavailable: BTreeMap<String, String>,
}

/// One kind, as views see it.
#[derive(Debug, Clone, PartialEq)]
pub struct KindView {
    /// Its fields' JSON Schema, when it has one.
    pub schema: Option<Value>,
    /// What edits its items allow.
    pub policy: EditPolicy,
    /// The kind it extends, if any (`file` for a script kind), so a view
    /// treats its items as that kind's too.
    pub extends: Option<String>,
}

/// A run waiting for approval.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunAsk {
    /// The run.
    pub run: u64,
    /// The `command` item's key.
    pub command: String,
    /// What it is called.
    pub title: String,
    /// What it runs.
    pub argv: Vec<String>,
    /// What runs before it, in order, in the same run: approved with it.
    pub before: Vec<Vec<String>>,
    /// The folder it runs in, relative to the project root (the root
    /// when `None`).
    pub cwd: Option<String>,
    /// Variables added to its environment.
    pub env: BTreeMap<String, String>,
    /// How long it may run, in seconds (no limit when `None`).
    pub timeout_s: Option<u64>,
    /// The project files its argv names whose contents "Always allow" is
    /// pinned to (a script it runs), relative to the root.
    pub scripts: Vec<String>,
    /// Its category's name (`check`, `deploy`).
    pub category: String,
    /// Whether it can be always allowed (two-way commands only).
    pub can_remember: bool,
    /// The conversation whose user asked for it (the Project Agent's
    /// `run_job`), `None` for a press: its approval shows in that
    /// conversation, and only there, as well as on its panel, and an answer
    /// in either place closes both.
    pub asked_in: Option<crate::ConversationId>,
    /// The title of the panel whose run it is, as the panel list names it.
    pub panel_title: String,
}

impl RunAsk {
    /// What it asks, as every approval of it says: `Run “Tests”?`.
    pub fn question(&self) -> String {
        format!("Run “{}”?", self.title)
    }

    /// Where and how it runs, in one line under its approval: what runs
    /// before it (approved with it), its folder, the names of the
    /// variables it adds (never their values), its time limit, and the
    /// scripts "Always allow" is pinned to. `None` when it runs at the
    /// root with nothing else to say.
    pub fn context(&self) -> Option<String> {
        let mut parts = Vec::new();
        if !self.before.is_empty() {
            let steps: Vec<String> = self.before.iter().map(|argv| argv.join(" ")).collect();
            parts.push(format!("first runs {}", steps.join(", then ")));
        }
        if let Some(cwd) = &self.cwd {
            parts.push(format!("in {cwd}"));
        }
        if !self.env.is_empty() {
            let names: Vec<&str> = self.env.keys().map(String::as_str).collect();
            parts.push(format!("sets {}", names.join(", ")));
        }
        if let Some(seconds) = self.timeout_s {
            parts.push(format!("stops after {seconds}s"));
        }
        if !self.scripts.is_empty() {
            parts.push(format!("runs {}", self.scripts.join(", ")));
        }
        (!parts.is_empty()).then(|| parts.join(" · "))
    }

    /// What "Always allow" keeps, for an approval asked in the
    /// conversation of a run of the panel named `panel` ("the Play
    /// panel"): it covers that panel's Run button, never a run asked for in
    /// the conversation. `None` when it can't be always allowed.
    pub fn remembers(&self, panel: &str) -> Option<String> {
        self.can_remember.then(|| {
            format!(
                "Always allow lets its button on {panel} run it without asking. Asked for \
                 here, it asks each time."
            )
        })
    }
}

/// The key a slice is known by: the binding and the selections it reads,
/// as canonical JSON. The UI asks with it and the worker answers with it,
/// so a slice is cached once per binding and selection.
pub fn slice_key(binding: &Binding, state: &ViewState) -> String {
    let mut selections = serde_json::Map::new();
    for name in binding.selections() {
        if let Some(value) = state.selections.get(name) {
            let value = serde_json::to_value(value).unwrap_or_default();
            selections.insert(name.to_owned(), value);
        }
    }
    let key = serde_json::json!([binding.to_value(), selections]);
    key.to_string()
}

/// `state` cut down to the selections `binding` reads, for a request.
pub fn selections_for(binding: &Binding, state: &ViewState) -> ViewState {
    let mut out = ViewState::default();
    for name in binding.selections() {
        if let Some(value) = state.selections.get(name) {
            out.selections.insert(name.to_owned(), value.clone());
        }
    }
    out
}

mod picks;

#[cfg(test)]
mod tests {
    use panel_spec::{ItemRef, Source};

    use super::*;

    fn selected(asset: &str) -> ViewState {
        let mut state = ViewState::default();
        state.select("asset", vec![asset.to_owned()]);
        state.select("other", vec!["x/y".to_owned()]);
        state.scroll.insert("main".to_owned(), [0.0, 4.0]);
        state
    }

    #[test]
    fn a_runs_approval_says_what_it_runs_where_and_what_always_keeps() {
        let mut ask = RunAsk {
            run: 1,
            command: "command/build".to_owned(),
            title: "Build".to_owned(),
            argv: vec!["make".to_owned()],
            before: Vec::new(),
            cwd: None,
            env: BTreeMap::new(),
            timeout_s: None,
            scripts: Vec::new(),
            category: "make".to_owned(),
            can_remember: true,
            asked_in: None,
            panel_title: "Play".to_owned(),
        };
        assert_eq!(ask.question(), "Run “Build”?");
        assert_eq!(ask.context(), None);
        assert_eq!(
            ask.remembers("the Play panel").as_deref(),
            Some(
                "Always allow lets its button on the Play panel run it without asking. Asked \
                 for here, it asks each time."
            )
        );
        ask.before = vec![vec!["make".to_owned(), "deps".to_owned()]];
        ask.cwd = Some("app".to_owned());
        ask.env = BTreeMap::from([("TOKEN".to_owned(), "secret".to_owned())]);
        ask.timeout_s = Some(30);
        ask.scripts = vec!["build.sh".to_owned()];
        assert_eq!(
            ask.context().as_deref(),
            Some("first runs make deps · in app · sets TOKEN · stops after 30s · runs build.sh")
        );
        ask.can_remember = false;
        assert_eq!(ask.remembers("the Play panel"), None);
    }

    #[test]
    fn a_slice_is_keyed_by_its_binding_and_the_selections_it_reads() {
        let bound = Binding::new(Source::Item(ItemRef::parse("$asset")));
        let a = slice_key(&bound, &selected("brand/a"));
        let b = slice_key(&bound, &selected("brand/b"));
        assert_ne!(a, b);
        assert_ne!(
            slice_key(&bound, &ViewState::default()),
            a,
            "nothing selected"
        );
        // Scroll and other selections are not part of it.
        let mut moved = selected("brand/a");
        moved.scroll.clear();
        moved.selections.remove("other");
        assert_eq!(slice_key(&bound, &moved), a);
        let cut = selections_for(&bound, &selected("brand/a"));
        assert_eq!(
            cut.selections.keys().collect::<Vec<_>>(),
            [&"asset".to_owned()]
        );
        assert!(cut.scroll.is_empty());
        // A binding that reads no selection has one key, whatever is
        // selected; an empty selection is left out.
        let fixed = Binding::new(Source::Items {
            kind: "brand".to_owned(),
            filter: serde_json::Map::new(),
        });
        assert_eq!(
            slice_key(&fixed, &selected("brand/a")),
            slice_key(&fixed, &ViewState::default())
        );
        assert_eq!(
            selections_for(&bound, &ViewState::default()),
            ViewState::default()
        );
    }

    #[test]
    fn a_panel_fails_without_a_spec_or_with_problems() {
        let mut panel = HostedPanel {
            id: "a".to_owned(),
            title: "A".to_owned(),
            spec: None,
            errors: Vec::new(),
            saved: None,
            can_update: false,
        };
        assert!(panel.failed());
        let spec = panel_spec::parse_panel("panel_id: a\ntitle: A\nlayout: main\n").unwrap();
        panel.spec = Some(Arc::new(spec));
        assert!(!panel.failed());
        panel.errors.push(PanelError::new(
            panel_spec::ErrorCode::UnknownComponent,
            "no such component",
        ));
        assert!(panel.failed());
    }

    #[test]
    fn an_ask_is_keyed_by_its_agent_items_and_slot() {
        let ask = InvokeAsk {
            agent: "artist".to_owned(),
            items: vec!["sprite/frog".to_owned()],
            slot: Some("sheet".to_owned()),
            only: true,
            ..InvokeAsk::default()
        };
        assert_eq!(
            ask.key(),
            ActionKey::agent(
                "artist",
                vec!["sprite/frog".to_owned()],
                Some("sheet".into())
            )
        );
    }
}
