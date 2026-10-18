//! PolyWright's built-in agents.
//!
//! The Project Agent and the Project Creator run on PolyWright's own
//! reasoner; the specialists (coder, investigator, scaffolder) are Leviath run
//! graphs sent inline, so nothing is installed into the user's Leviath.

use polywright_backend::AgentCatalog;

/// Every built-in agent.
pub fn catalog() -> AgentCatalog {
    unimplemented!("work package D implements the catalog")
}
