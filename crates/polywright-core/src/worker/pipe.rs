//! The worker protocol's pipeui half: what the UI asks of a project's
//! pipeui driver ([`PipeCommand`]) and what it is told back
//! ([`PipePanel`], [`DecodedImage`]).

use std::sync::Arc;

use pipeui_core::compile::Compiled;
use pipeui_core::diag::{Diagnostic, Report};
use pipeui_core::engine::{ElementEvent, RunId};
use pipeui_core::payload::Payload;

use crate::panel::PanelStorage;

/// A request to the project's pipeui driver, from a panel on screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PipeCommand {
    /// An element emitted: a click, an edit, a submit.
    Element {
        /// The panel.
        panel: String,
        /// What the element emitted.
        event: ElementEvent,
    },
    /// The panel came on screen or left it.
    Visible {
        /// The panel.
        panel: String,
        /// Whether it is on screen now.
        visible: bool,
    },
    /// The user answered a command's approval strip.
    Approve {
        /// The panel.
        panel: String,
        /// The run awaiting approval.
        run: RunId,
        /// The answer.
        verdict: PipeVerdict,
    },
    /// The user cancelled a run.
    Cancel {
        /// The panel.
        panel: String,
        /// The run.
        run: RunId,
    },
    /// The user asked the Project Agent to fix a panel's problem.
    AskFix {
        /// The panel.
        panel: String,
        /// The node the problem is on.
        node: String,
        /// The problem.
        diagnostic: Diagnostic,
    },
    /// A panel's UI-only state changed (open tabs, drafts): kept on this
    /// machine, written once the changes settle.
    SaveUiState {
        /// The panel.
        panel: String,
        /// The whole state.
        state: serde_json::Value,
    },
    /// Decode an image to RGBA for an `image` element; answered with
    /// [`super::Event::PipeImage`].
    DecodeImage {
        /// The panel.
        panel: String,
        /// The renderer's key for the image, echoed back.
        key: String,
        /// Where the image comes from.
        source: ImageSource,
    },
}

/// The user's answer to a command's approval strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PipeVerdict {
    /// Run it this once.
    Once,
    /// Run it, and don't ask again for this command in this panel (two-way
    /// commands only).
    Always,
    /// Don't run it.
    Deny,
}

/// Where an image to decode comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageSource {
    /// A project file, relative to the project root.
    File(String),
    /// Bytes a pipe delivered.
    Bytes(Payload),
}

/// One pipeui panel, as the worker loaded and compiled it.
#[derive(Debug, Clone, PartialEq)]
pub struct PipePanel {
    /// The panel's id (its file's stem).
    pub id: String,
    /// What its tab shows.
    pub title: String,
    /// What it is for.
    pub description: String,
    /// Where its file lives.
    pub storage: PanelStorage,
    /// Whether the user accepted it (it runs live) or it is a proposal (it
    /// runs in preview).
    pub accepted: bool,
    /// Its graph, when it compiled.
    pub compiled: Option<Arc<Compiled>>,
    /// What the compiler found.
    pub report: Report,
    /// Its UI-only state, as last saved.
    pub ui_state: Option<serde_json::Value>,
}

/// An image decoded to RGBA on the worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedImage {
    /// Its width in pixels.
    pub width: u32,
    /// Its height in pixels.
    pub height: u32,
    /// Its pixels, four bytes each, row by row.
    pub rgba: Arc<[u8]>,
}
