//! Shared test support and the end-to-end tests, which drive the service
//! through the UI's channel with fakes for every seam.

mod approvals;
mod bug_report;
mod capabilities;
mod control;
mod conversations;
mod creator;
mod decisions;
mod designer;
mod errors;
mod existing;
mod flow;
mod landing;
mod panel_files;
mod panels;
mod restart;
pub(crate) mod routing;
mod setup;
mod specialists;
pub(crate) mod support;
mod task_tools;
mod tasks;
mod unattended;
