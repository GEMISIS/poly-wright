//! Panels, as the worker's panel host reports them: the checked panel
//! list, what views need of the model, each panel's approvals and runs,
//! and what arrived for the views (slices, pictures, refusals, creations)
//! until the project screen hands it on. History's timeline and the
//! outputs inbox arrive here too.
//!
//! The model store lives on the worker; nothing here reads it. The views
//! themselves (each panel's [`panel_egui::PanelView`] and its slice cache)
//! are the project screen's, since they hold egui textures.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use panel_spec::slice::ModelSlice;
use panel_spec::{Action, PanelError};
use polywright_core::ConversationId;
use polywright_core::inbox::InboxEntry;
use polywright_core::timeline::TimelineEntry;
use polywright_core::worker::{
    DecodedImage, HostedPanel, ModelSnapshot, PanelCommand, PanelEvent, PreviewSurfaces, RunAsk,
    TrackInfo,
};

/// What a media answer was asked about: the item, the slot, and the
/// part's fingerprint as the ask said it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AskedAt {
    /// The item's key.
    pub(crate) item: String,
    /// The asset slot.
    pub(crate) slot: String,
    /// The part's `sha256` it was asked at.
    pub(crate) sha256: Option<String>,
}

/// A picture for a panel: the panel, what was asked, the pixels or why
/// there are none.
pub(crate) type PictureArrival = (String, AskedAt, Result<DecodedImage, String>);

/// A video's still frame for a panel: the panel, what was asked, the time
/// asked, the pixels or why there are none.
pub(crate) type FrameArrival = (String, AskedAt, u64, Result<DecodedImage, String>);

/// A layer or a track for a panel, decoded or read on the worker.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum MediaArrival {
    /// An image layer of a working copy: item, slot, layer, the pixels.
    Layer(String, String, String, Result<DecodedImage, String>),
    /// A sound's or video's timeline: what was asked, what its file says.
    Track(AskedAt, Result<TrackInfo, String>),
}

/// News of a panel's slices, in the order the host sent it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SliceNews {
    /// Slices arrived, read at `generation`.
    Arrived {
        /// The host's count of model changes when they were read.
        generation: u64,
        /// Each slice by its key.
        slices: Vec<(String, ModelSlice)>,
    },
    /// The host no longer keeps these slices live.
    Untracked(Vec<String>),
}

/// An open live preview: the run it belongs to, and its surface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OpenPreview {
    /// The run it is the preview of.
    pub(crate) run: u64,
    /// Its surface id.
    pub(crate) surface: String,
}

/// What the shell knows about panels.
#[derive(Debug, Default)]
pub(crate) struct Panels {
    /// Every panel, as the worker last listed them.
    pub(crate) listed: Vec<HostedPanel>,
    /// What views need of the model besides slices.
    pub(crate) model: Arc<ModelSnapshot>,
    /// Runs waiting for the user's approval, by panel, oldest first.
    pub(crate) approvals: BTreeMap<String, Vec<RunAsk>>,
    /// Approvals answered that the worker has not closed yet.
    pub(crate) answering: BTreeSet<(String, u64)>,
    /// The panels asked to be updated that the worker has not listed
    /// again, or refused, yet.
    pub(crate) updating: BTreeSet<String>,
    /// Runs going, by panel, with their titles.
    pub(crate) running: BTreeMap<String, BTreeMap<u64, String>>,
    /// Where each panel's buttons' work stands, as the worker last said,
    /// each with when this window first saw it in that state.
    pub(crate) actions: BTreeMap<String, Vec<(Action, Instant)>>,
    /// What the store refused of each panel lately, newest last.
    pub(crate) refusals: BTreeMap<String, Vec<PanelError>>,
    /// History's timeline, newest first, once read.
    pub(crate) timeline: Option<Vec<TimelineEntry>>,
    /// The outputs inbox, once read.
    pub(crate) inbox: Option<Vec<InboxEntry>>,
    /// Whether the list changed since the screen last took it.
    changed: bool,
    /// Slice news not yet given to the views, by panel, oldest first.
    slices: Vec<(String, SliceNews)>,
    /// Creations not yet given to the views: panel, kind, key.
    created: Vec<(String, String, String)>,
    /// The panel a person asked for that was just made, until the window
    /// shows it.
    built: Option<String>,
    /// The panels refused something since the views last heard, so a
    /// creation they wait on may never come.
    refused: BTreeSet<String>,
    /// Pictures decoded, not yet uploaded.
    pictures: Vec<PictureArrival>,
    /// Videos' still frames decoded, not yet uploaded.
    frames: Vec<FrameArrival>,
    /// Whether the model snapshot changed since the screen last looked.
    model_changed: bool,
    /// Layers and tracks arrived, not yet given to the views, by panel.
    media: Vec<(String, MediaArrival)>,
    /// The project's live previews, once the worker shared them.
    pub(crate) surfaces: Option<PreviewSurfaces>,
    /// Each open preview, by panel and what it shows.
    pub(crate) previews: BTreeMap<(String, String), OpenPreview>,
    /// Project files changed since the web views last heard.
    files_changed: Vec<String>,
}

/// How long a button shows how its work ended (done, failed, stopped)
/// before it is ready again.
pub(crate) const BRIEF: Duration = Duration::from_secs(4);

/// The most refusals a panel keeps showing.
pub(crate) const MAX_REFUSALS: usize = 5;

impl Panels {
    /// The panel `id`, if it is listed.
    pub(crate) fn get(&self, id: &str) -> Option<&HostedPanel> {
        self.listed.iter().find(|panel| panel.id == id)
    }

    /// Whether the panel `id` is listed and can't be shown as it is.
    pub(crate) fn failed(&self, id: &str) -> bool {
        self.get(id).is_some_and(HostedPanel::failed)
    }

    /// Keep `said` for the panel `panel`'s banner, the newest
    /// [`MAX_REFUSALS`] of what it was told.
    fn say(&mut self, panel: String, said: Vec<panel_spec::PanelError>) {
        let kept = self.refusals.entry(panel).or_default();
        kept.extend(said);
        let over = kept.len().saturating_sub(MAX_REFUSALS);
        kept.drain(..over);
    }

    /// The panel host said something.
    pub(crate) fn apply(&mut self, event: PanelEvent) {
        match event {
            PanelEvent::Listed(panels) => {
                let ids: BTreeSet<&str> = panels.iter().map(|panel| panel.id.as_str()).collect();
                self.approvals.retain(|id, _| ids.contains(id.as_str()));
                self.refusals.retain(|id, _| ids.contains(id.as_str()));
                self.running.retain(|id, _| ids.contains(id.as_str()));
                self.actions.retain(|id, _| ids.contains(id.as_str()));
                self.answering.retain(|(id, _)| ids.contains(id.as_str()));
                // A panel listed again was updated, or can't be.
                self.updating.clear();
                self.listed = panels;
                self.changed = true;
            }
            PanelEvent::Slices {
                panel,
                slices,
                generation,
            } => self
                .slices
                .push((panel, SliceNews::Arrived { generation, slices })),
            PanelEvent::Untracked { panel, keys } => {
                self.slices.push((panel, SliceNews::Untracked(keys)));
            }
            PanelEvent::Model(snapshot) => {
                self.model = snapshot;
                self.model_changed = true;
            }
            PanelEvent::Refused { panel, errors } => {
                self.updating.remove(&panel);
                self.refused.insert(panel.clone());
                self.say(panel, errors);
            }
            // Said where a refusal is, but nothing was refused: what the
            // panel waits on (a copy to select) still comes.
            PanelEvent::Noted { panel, notes } => self.say(panel, notes),
            PanelEvent::Created { panel, kind, key } => self.created.push((panel, kind, key)),
            PanelEvent::Built { panel } => self.built = Some(panel),
            PanelEvent::Approval { panel, ask } => {
                let waiting = self.approvals.entry(panel).or_default();
                waiting.retain(|known| known.run != ask.run);
                waiting.push(ask);
            }
            PanelEvent::ApprovalClosed { panel, run } => {
                self.answering.remove(&(panel.clone(), run));
                if let Some(waiting) = self.approvals.get_mut(&panel) {
                    waiting.retain(|known| known.run != run);
                    if waiting.is_empty() {
                        self.approvals.remove(&panel);
                    }
                }
            }
            PanelEvent::Actions { panel, actions } => {
                let before = self.actions.remove(&panel).unwrap_or_default();
                let now = Instant::now();
                let seen = actions
                    .into_iter()
                    .map(|action| {
                        let known = before.iter().find(|(known, _)| {
                            known.key == action.key && known.state == action.state
                        });
                        let at = known.map_or(now, |(_, at)| *at);
                        (action, at)
                    })
                    .collect();
                self.actions.insert(panel, seen);
            }
            PanelEvent::Running {
                panel,
                run,
                title,
                going,
            } => {
                let runs = self.running.entry(panel.clone()).or_default();
                match going {
                    true => {
                        runs.insert(run, title);
                    }
                    false => {
                        runs.remove(&run);
                        if runs.is_empty() {
                            self.running.remove(&panel);
                        }
                    }
                }
            }
            PanelEvent::Picture {
                panel,
                item,
                slot,
                sha256,
                picture,
            } => {
                let asked = AskedAt { item, slot, sha256 };
                self.pictures.push((panel, asked, picture));
            }
            PanelEvent::Frame {
                panel,
                item,
                slot,
                at_ms,
                sha256,
                picture,
            } => {
                let asked = AskedAt { item, slot, sha256 };
                self.frames.push((panel, asked, at_ms, picture));
            }
            PanelEvent::Layer {
                panel,
                item,
                slot,
                layer,
                picture,
            } => {
                let arrival = MediaArrival::Layer(item, slot, layer, picture);
                self.media.push((panel, arrival));
            }
            PanelEvent::Track {
                panel,
                item,
                slot,
                sha256,
                track,
            } => {
                let asked = AskedAt { item, slot, sha256 };
                self.media.push((panel, MediaArrival::Track(asked, track)));
            }
            PanelEvent::Surfaces(surfaces) => self.surfaces = Some(surfaces),
            PanelEvent::Preview {
                panel,
                run,
                source,
                surface,
            } => match surface {
                Some(surface) => {
                    let open = OpenPreview { run, surface };
                    self.previews.insert((panel, source), open);
                }
                // A run's end closes its own preview, never a later run's.
                None => {
                    let at = (panel, source);
                    if self.previews.get(&at).is_some_and(|open| open.run == run) {
                        self.previews.remove(&at);
                    }
                }
            },
            PanelEvent::FilesChanged(files) => self.files_changed.extend(files),
        }
    }

    /// What the panel `panel`'s buttons show at `now`: every action still
    /// going, and those that ended within [`BRIEF`] of when this window
    /// first saw them end; with how long until the next of those goes, so
    /// the window repaints then.
    pub(crate) fn shown_actions(
        &self,
        panel: &str,
        now: Instant,
    ) -> (Vec<Action>, Option<Duration>) {
        let mut next: Option<Duration> = None;
        let mut shown = Vec::new();
        for (action, seen) in self.actions.get(panel).into_iter().flatten() {
            let left = BRIEF.saturating_sub(now.saturating_duration_since(*seen));
            if action.state.is_live() {
                shown.push(action.clone());
            } else if !left.is_zero() {
                shown.push(action.clone());
                next = Some(next.map_or(left, |next| next.min(left)));
            }
        }
        (shown, next)
    }

    /// The runs the user asked for in the conversation `conversation` that
    /// wait for their approval ([`RunAsk::asked_in`]), each with its panel,
    /// in the order they were asked; none with no conversation. They are
    /// the panels' own: the conversation shows the same approvals, so an
    /// answer in either place closes both.
    pub(crate) fn chat_approvals(
        &self,
        conversation: Option<&ConversationId>,
    ) -> Vec<(&str, &RunAsk)> {
        let mut asks: Vec<(&str, &RunAsk)> = self
            .approvals
            .iter()
            .flat_map(|(panel, asks)| asks.iter().map(move |ask| (panel.as_str(), ask)))
            .filter(|(_, ask)| conversation.is_some() && ask.asked_in.as_ref() == conversation)
            .collect();
        asks.sort_by_key(|(_, ask)| ask.run);
        asks
    }

    /// Show the pending state of `command`: an answered approval shows as
    /// answering until the worker closes it, and a panel asked to be
    /// updated as updating until it is listed again.
    pub(crate) fn sent(&mut self, command: &PanelCommand) {
        match command {
            PanelCommand::Approve { panel, run, .. } => {
                self.answering.insert((panel.clone(), *run));
            }
            PanelCommand::Recompile { panel } => {
                self.updating.insert(panel.clone());
            }
            _ => {}
        }
    }

    /// The user dismissed the panel `panel`'s refusals.
    pub(crate) fn dismiss(&mut self, panel: &str) {
        self.refusals.remove(panel);
    }

    /// Whether the panel list changed since the last call.
    pub(crate) fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// Whether the model snapshot changed since the last call.
    pub(crate) fn take_model_changed(&mut self) -> bool {
        std::mem::take(&mut self.model_changed)
    }

    /// The slice news since the last call, oldest first.
    pub(crate) fn take_slices(&mut self) -> Vec<(String, SliceNews)> {
        std::mem::take(&mut self.slices)
    }

    /// The creations since the last call.
    pub(crate) fn take_created(&mut self) -> Vec<(String, String, String)> {
        std::mem::take(&mut self.created)
    }

    /// The panel a person asked for that was made since the last call:
    /// the one to show them.
    pub(crate) fn take_built(&mut self) -> Option<String> {
        self.built.take()
    }

    /// The panels refused something since the last call.
    pub(crate) fn take_refused(&mut self) -> BTreeSet<String> {
        std::mem::take(&mut self.refused)
    }

    /// The layers and tracks since the last call.
    pub(crate) fn take_media(&mut self) -> Vec<(String, MediaArrival)> {
        std::mem::take(&mut self.media)
    }

    /// The project files changed since the last call.
    pub(crate) fn take_files_changed(&mut self) -> Vec<String> {
        std::mem::take(&mut self.files_changed)
    }

    /// The pictures since the last call.
    pub(crate) fn take_pictures(&mut self) -> Vec<PictureArrival> {
        std::mem::take(&mut self.pictures)
    }

    /// The videos' still frames since the last call.
    pub(crate) fn take_frames(&mut self) -> Vec<FrameArrival> {
        std::mem::take(&mut self.frames)
    }
}

#[cfg(test)]
mod tests;
