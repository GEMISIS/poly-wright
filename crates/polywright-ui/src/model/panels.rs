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

use panel_spec::PanelError;
use panel_spec::slice::ModelSlice;
use polywright_core::inbox::InboxEntry;
use polywright_core::timeline::TimelineEntry;
use polywright_core::worker::{
    DecodedImage, HostedPanel, ModelSnapshot, PanelCommand, PanelEvent, PreviewSurfaces, RunAsk,
    TrackInfo,
};

/// A picture for a panel: the panel, the item, the slot, the pixels or why
/// there are none.
pub(crate) type PictureArrival = (String, String, String, Result<DecodedImage, String>);

/// A video's still frame for a panel: the panel, the item, the slot, the
/// time asked, the pixels or why there are none.
pub(crate) type FrameArrival = (String, String, String, u64, Result<DecodedImage, String>);

/// A layer or a track for a panel, decoded or read on the worker.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum MediaArrival {
    /// An image layer of a working copy: item, slot, layer, the pixels.
    Layer(String, String, String, Result<DecodedImage, String>),
    /// A sound's or video's timeline: item, slot, what its file says.
    Track(String, String, Result<TrackInfo, String>),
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
    /// Runs going, by panel, with their titles.
    pub(crate) running: BTreeMap<String, BTreeMap<u64, String>>,
    /// What the store refused of each panel lately, newest last.
    pub(crate) refusals: BTreeMap<String, Vec<PanelError>>,
    /// History's timeline, newest first, once read.
    pub(crate) timeline: Option<Vec<TimelineEntry>>,
    /// The outputs inbox, once read.
    pub(crate) inbox: Option<Vec<InboxEntry>>,
    /// Whether the list changed since the screen last took it.
    changed: bool,
    /// Slices not yet given to the views, by panel.
    slices: Vec<(String, Vec<(String, ModelSlice)>)>,
    /// Creations not yet given to the views: panel, kind, key.
    created: Vec<(String, String, String)>,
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
    /// Each open preview's surface, by panel and what it shows.
    pub(crate) previews: BTreeMap<(String, String), String>,
    /// Project files changed since the web views last heard.
    files_changed: Vec<String>,
}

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

    /// The panel host said something.
    pub(crate) fn apply(&mut self, event: PanelEvent) {
        match event {
            PanelEvent::Listed(panels) => {
                let ids: BTreeSet<&str> = panels.iter().map(|panel| panel.id.as_str()).collect();
                self.approvals.retain(|id, _| ids.contains(id.as_str()));
                self.refusals.retain(|id, _| ids.contains(id.as_str()));
                self.running.retain(|id, _| ids.contains(id.as_str()));
                self.answering.retain(|(id, _)| ids.contains(id.as_str()));
                self.listed = panels;
                self.changed = true;
            }
            PanelEvent::Slices { panel, slices, .. } => self.slices.push((panel, slices)),
            // Handled by the UI's own fix (dropping the cached copies).
            PanelEvent::Untracked { .. } => {}
            PanelEvent::Model(snapshot) => {
                self.model = snapshot;
                self.model_changed = true;
            }
            PanelEvent::Refused { panel, errors } => {
                let kept = self.refusals.entry(panel).or_default();
                kept.extend(errors);
                let over = kept.len().saturating_sub(MAX_REFUSALS);
                kept.drain(..over);
            }
            PanelEvent::Created { panel, kind, key } => self.created.push((panel, kind, key)),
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
                picture,
                ..
            } => self.pictures.push((panel, item, slot, picture)),
            PanelEvent::Frame {
                panel,
                item,
                slot,
                at_ms,
                picture,
                ..
            } => self.frames.push((panel, item, slot, at_ms, picture)),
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
                track,
                ..
            } => self
                .media
                .push((panel, MediaArrival::Track(item, slot, track))),
            PanelEvent::Surfaces(surfaces) => self.surfaces = Some(surfaces),
            PanelEvent::Preview {
                panel,
                source,
                surface,
                ..
            } => match surface {
                Some(surface) => {
                    self.previews.insert((panel, source), surface);
                }
                None => {
                    self.previews.remove(&(panel, source));
                }
            },
            PanelEvent::FilesChanged(files) => self.files_changed.extend(files),
        }
    }

    /// Show the pending state of `command`: an answered approval shows as
    /// answering until the worker closes it.
    pub(crate) fn sent(&mut self, command: &PanelCommand) {
        if let PanelCommand::Approve { panel, run, .. } = command {
            self.answering.insert((panel.clone(), *run));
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

    /// The slices since the last call.
    pub(crate) fn take_slices(&mut self) -> Vec<(String, Vec<(String, ModelSlice)>)> {
        std::mem::take(&mut self.slices)
    }

    /// The creations since the last call.
    pub(crate) fn take_created(&mut self) -> Vec<(String, String, String)> {
        std::mem::take(&mut self.created)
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
