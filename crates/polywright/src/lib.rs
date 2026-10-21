//! The `polywright` binary's library half: the command line and everything
//! `main.rs` wires together, kept here so it can be tested.
//!
//! [`run_from`] is the whole program: it parses the arguments, configures
//! logging, and either opens the window (in a process of its own, so the
//! terminal is free at once: see [`detach`]), prints a project summary or a setup
//! report, stores an API key, holds a conversation in the terminal, or
//! checks an app's live view client ([`surface_test`]). Every
//! piece of real I/O it needs comes in through [`Host`], so tests drive it
//! with in-memory streams, a fake environment, a recording GUI launcher and
//! a scripted service, and the binary passes the real ones. [`parts`]
//! assembles the real service from the constructors `main.rs` passes in, and
//! [`services`] runs each service on a thread the process waits for before
//! it exits, so the backend always shuts down (and Leviath's sidecar with
//! it). [`gpu`] shares the window's GPU with live app views.

pub mod audio_out;
pub mod chat;
pub mod cli;
pub mod crash;
pub mod detach;
pub mod env;
pub mod gpu;
pub mod headless;
pub mod info;
pub mod key;
pub mod launcher;
pub mod logging;
pub mod notify;
pub mod panel_shot;
pub mod parts;
pub mod profile;
pub mod report;
mod run;
pub mod services;
pub mod setup;
pub mod surface_test;

#[cfg(test)]
#[path = "fakes_tests.rs"]
mod fakes;

pub use env::{Env, SystemEnv};
pub use headless::{Doorbell, POLL_INTERVAL, ServiceRequest};
pub use run::{EXIT_FAILURE, EXIT_OK, EXIT_USAGE, Host, UsageError, run_from};
pub use services::{SHUTDOWN_TIMEOUT, ServiceThreads};
