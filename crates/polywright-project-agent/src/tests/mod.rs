//! Shared test support and the end-to-end tests, which drive the service
//! through the UI's channel with fakes for every seam.

mod approvals;
mod bug_report;
mod capabilities;
mod changes;
mod control;
mod conversations;
mod creator;
mod decisions;
pub(crate) mod designer;
mod editor;
mod errors;
mod existing;
mod flow;
pub(crate) mod lander;
mod panel_files;
mod panels;
mod restart;
pub(crate) mod routing;
mod setup;
mod specialists;
pub(crate) mod support;
mod task_messages;
pub(crate) mod task_tools;
mod tasks;
mod unattended;
