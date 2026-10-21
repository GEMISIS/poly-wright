//! pipeui panels, as the worker reports them: the panel list, each panel's
//! approvals waiting for the user and the problems found while running,
//! and what arrived for the views (updates, decoded images, changed files,
//! what a panel asked to open) until the project screen hands it on.
//!
//! The engines run on the worker; nothing here runs a panel. The views
//! themselves (each panel's element tree and UI state) are the project
//! screen's, since they hold egui textures.

use std::collections::{BTreeMap, BTreeSet};

use pipeui_core::diag::Report;
use pipeui_core::driver::DriverEvent;
use pipeui_core::engine::{RunId, Update};
use pipeui_core::host::ApprovalRequest;
use pipeui_core::open::OpenRequest;
use polywright_core::worker::{DecodedImage, PipeCommand, PipePanel, PipeSurfaces};

use super::alerts::Alert;

/// A decoded image for a panel: the panel, the renderer's key, the pixels
/// or why there are none.
pub(crate) type ImageArrival = (String, String, Result<DecodedImage, String>);

/// What the shell knows about pipeui panels.
#[derive(Debug, Default)]
pub(crate) struct Pipes {
    /// Every pipeui panel, as the worker last listed them.
    pub(crate) panels: Vec<PipePanel>,
    /// Commands waiting for the user's approval, by panel, oldest first.
    pub(crate) approvals: BTreeMap<String, Vec<ApprovalRequest>>,
    /// Approvals the user answered that the worker has not closed yet.
    pub(crate) answering: BTreeSet<(String, RunId)>,
    /// The problems found while running, by panel.
    pub(crate) reports: BTreeMap<String, Report>,
    /// Whether the list changed since the screen last took it.
    listed: bool,
    /// Updates not yet given to the views, in order.
    updates: Vec<(String, Vec<Update>)>,
    /// Images decoded, not yet uploaded.
    images: Vec<ImageArrival>,
    /// Project files that changed, not yet handed to the web host.
    files: Vec<String>,
    /// What panels asked to open, by panel, not yet opened.
    opens: Vec<(String, OpenRequest)>,
    /// The project's live app views, once its pipeui started: what an
    /// `live_view` draws from and sends its input to.
    pub(crate) surfaces: Option<PipeSurfaces>,
}

impl Pipes {
    /// The panel `id`, if it is listed.
    pub(crate) fn get(&self, id: &str) -> Option<&PipePanel> {
        self.panels.iter().find(|panel| panel.id == id)
    }

    /// Whether the panel `id` is listed and does not compile.
    pub(crate) fn failed(&self, id: &str) -> bool {
        self.get(id).is_some_and(|panel| panel.compiled.is_none())
    }

    /// The worker listed every panel. Approvals and reports of panels gone
    /// are forgotten.
    pub(crate) fn listed(&mut self, panels: Vec<PipePanel>) {
        let ids: BTreeSet<&str> = panels.iter().map(|panel| panel.id.as_str()).collect();
        self.approvals.retain(|id, _| ids.contains(id.as_str()));
        self.reports.retain(|id, _| ids.contains(id.as_str()));
        self.answering.retain(|(id, _)| ids.contains(id.as_str()));
        self.panels = panels;
        self.listed = true;
    }

    /// The driver said something; an alert it deserves goes to `alerts`.
    pub(crate) fn driver(&mut self, event: DriverEvent, alerts: &mut Vec<Alert>) {
        match event {
            DriverEvent::Updates { panel, updates } => self.updates.push((panel, updates)),
            DriverEvent::Approval { panel, request } => {
                let waiting = self.approvals.entry(panel).or_default();
                waiting.retain(|known| known.run != request.run);
                waiting.push(request);
            }
            DriverEvent::ApprovalClosed { panel, run } => {
                self.answering.remove(&(panel.clone(), run));
                if let Some(waiting) = self.approvals.get_mut(&panel) {
                    waiting.retain(|known| known.run != run);
                    if waiting.is_empty() {
                        self.approvals.remove(&panel);
                    }
                }
            }
            DriverEvent::Diagnostics { panel, report } => {
                self.reports.insert(panel, report);
            }
            DriverEvent::Notify { title, body, .. } => {
                alerts.push(Alert::PanelNotify { title, body });
            }
            // The worker posts an agent sink's message itself.
            DriverEvent::Agent { .. } => {}
            DriverEvent::Open { panel, request, .. } => self.opens.push((panel, request)),
        }
    }

    /// An image the screen asked for was decoded, or could not be.
    pub(crate) fn image(&mut self, arrival: ImageArrival) {
        self.images.push(arrival);
    }

    /// Project files changed.
    pub(crate) fn files_changed(&mut self, paths: Vec<String>) {
        self.files.extend(paths);
    }

    /// Show the pending state of `command`: an answered approval shows as
    /// answering until the worker closes it.
    pub(crate) fn sent(&mut self, command: &PipeCommand) {
        if let PipeCommand::Approve { panel, run, .. } = command {
            self.answering.insert((panel.clone(), *run));
        }
    }

    /// Whether the panel list changed since the last call.
    pub(crate) fn take_listed(&mut self) -> bool {
        std::mem::take(&mut self.listed)
    }

    /// The updates since the last call.
    pub(crate) fn take_updates(&mut self) -> Vec<(String, Vec<Update>)> {
        std::mem::take(&mut self.updates)
    }

    /// The decoded images since the last call.
    pub(crate) fn take_images(&mut self) -> Vec<ImageArrival> {
        std::mem::take(&mut self.images)
    }

    /// The changed files since the last call.
    pub(crate) fn take_files(&mut self) -> Vec<String> {
        std::mem::take(&mut self.files)
    }

    /// What panels asked to open since the last call, by panel.
    pub(crate) fn take_opens(&mut self) -> Vec<(String, OpenRequest)> {
        std::mem::take(&mut self.opens)
    }
}

#[cfg(test)]
pub(crate) mod tests;
