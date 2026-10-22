//! Shared test support and the end-to-end tests, which drive the service
//! through the UI's channel with fakes for every seam.

mod agents;
mod any_kind;
mod approvals;
mod asking;
mod budget;
mod bug_report;
mod capabilities;
mod control;
mod conversations;
mod creator;
mod decisions;
pub(crate) mod designer;
mod editor;
mod errors;
mod evidence;
mod existing;
mod flow;
mod kind_agents;
pub(crate) mod kinds;
pub(crate) mod lander;
mod landing;
mod media_routing;
mod panel_files;
mod panels;
pub(crate) mod records;
mod restart;
mod resume;
pub(crate) mod routing;
mod setup;
mod specialists;
mod starting;
pub(crate) mod support;
mod task_messages;
pub(crate) mod task_tools;
mod tasks;
mod unattended;
