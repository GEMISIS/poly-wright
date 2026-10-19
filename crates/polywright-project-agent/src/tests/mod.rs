//! Shared test support and the end-to-end tests, which drive the service
//! through the UI's channel with fakes for every seam.

mod changes;
mod control;
mod conversations;
mod creator;
mod decisions;
mod errors;
mod existing;
mod flow;
mod not_yet;
mod panels;
mod restart;
mod setup;
pub(crate) mod support;
mod tasks;
