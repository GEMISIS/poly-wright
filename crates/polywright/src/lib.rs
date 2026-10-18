//! The `polywright` binary's library half: the command line and everything
//! `main.rs` wires together, kept here so it can be tested.
//!
//! [`run_from`] is the whole program: it parses the arguments, configures
//! logging, and either prints a project summary or opens the window. Every
//! piece of real I/O it needs comes in through [`Host`], so tests drive it with
//! in-memory writers, a fake environment and a recording GUI launcher, and the
//! binary passes the real ones.

pub mod audio_out;
pub mod cli;
pub mod env;
pub mod info;
pub mod logging;
mod run;

pub use env::{Env, SystemEnv};
pub use run::{EXIT_FAILURE, EXIT_OK, EXIT_USAGE, Host, run_from};
