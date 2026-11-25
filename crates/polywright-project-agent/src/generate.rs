//! The end of a new project's setup: its panels, then that setting up is
//! over.
//!
//! Each kind the user accepted gets the panel every kind has
//! ([`Service::own_panels`]); nothing else makes panels while a project is
//! set up. The Panels step is said ([`Service::finish_generation`]) and
//! then [`polywright_core::worker::Event::CreationFinished`], so the
//! project always opens.
//!
//! What the model designer is told of the proposal the user accepted
//! ([`starting_request`]) is worded here too.

use std::sync::Arc;

use polywright_backend::tools::ProposeProjectArgs;
use polywright_core::ConversationId;
use polywright_core::panel::PanelStorage;
use polywright_core::worker::{CreationStep, StepState};

use crate::service::Service;

/// The retired panel designer's task at creation: still how its fence
/// knows a run of one ([`crate::fence`]).
pub(crate) const DESIGN_TASK: &str = "Design and build the starting panels for this new \
    project: the panels the user will reach for while doing its work, chosen by what the project \
    is. Each workflow stage that makes or changes one of its kinds gets an editor of those \
    items, which starts the agent that makes them; the rest show where its work stands, what is \
    scheduled, the files it keeps or how it fits together, from the docs and data files you \
    write for them. Buttons run the project's own declared commands.";

/// How the request about a new project starts.
pub(crate) const STARTING_REQUEST: &str = "The starting panels for this new project.";

/// How the proposal the user accepted starts, in the starting request.
pub(crate) const ACCEPTED_LEAD: &str = "The proposal the user accepted:";

impl Service {
    /// Report how the panels of the setup in `id` ended, then that setting
    /// the project up is over.
    pub(crate) fn finish_generation(
        self: &Arc<Self>,
        id: &ConversationId,
        state: StepState,
        detail: Option<String>,
    ) {
        self.progress(CreationStep::Panels, state, detail);
        self.finish_creation(id.clone());
    }
}

/// `storage` as the panel designer's `storage` input says it.
pub(crate) fn storage_word(storage: PanelStorage) -> &'static str {
    match storage {
        PanelStorage::Committed => "committed",
        PanelStorage::Local => "local",
    }
}

/// What is asked about a new project: its starting panels, and the
/// proposal the user accepted, which says what the project will be before
/// its files do.
pub(crate) fn starting_request(args: &ProposeProjectArgs) -> String {
    let mut request = format!(
        "{STARTING_REQUEST}\n\n{ACCEPTED_LEAD}\nName: {}\nDescription: {}\n\
         Kind: {}\nTools: {}\nWhy: {}",
        args.name,
        args.description,
        args.kind,
        args.tools.join(", "),
        args.rationale
    );
    if !args.starting_setup.trim().is_empty() {
        request.push_str(&format!("\nStarting setup: {}", args.starting_setup.trim()));
    }
    request
}

/// "1 panel", "3 panels".
pub(crate) fn panels_label(count: usize) -> String {
    match count {
        1 => "1 panel".to_string(),
        count => format!("{count} panels"),
    }
}

#[cfg(test)]
mod tests;
