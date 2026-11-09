//! What Leviath has installed, read once for each command and kept for the
//! Project Agent's turns.
//!
//! A command (listing the agents, an agent's page, a dispatch, a save)
//! reads Leviath once and works from that read: a read younger than
//! [`COMMAND_AGE`] is the same command's. A turn never waits on Leviath:
//! it takes the last list read, and when that is older than [`TURN_AGE`]
//! (or there is none) it asks for a fresh one in the background, for the
//! turn after. Saving, replacing or removing an agent, and installing or
//! updating a built-in, make the next read a fresh one
//! ([`Service::forget_leviath`]), so a change is seen at once; one made
//! outside PolyWright shows within [`TURN_AGE`].

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use polywright_backend::BlueprintAgent;
use polywright_core::saved_agents;

use crate::service::Service;

/// How long a read serves the command that made it.
pub(crate) const COMMAND_AGE: Duration = Duration::from_secs(2);

/// How old a list a turn takes may be before it asks for a fresh one.
pub(crate) const TURN_AGE: Duration = Duration::from_secs(30);

/// The last list of installed agents read.
#[derive(Debug, Default)]
pub(crate) struct Known {
    /// Every installed agent but PolyWright's own built-ins.
    pub(crate) agents: Vec<BlueprintAgent>,
    /// When it was read; `None` when it is to be read afresh.
    pub(crate) read_at: Option<Instant>,
    /// Whether a background read is on its way.
    pub(crate) refreshing: bool,
}

/// The last list, shared with the background read that refreshes it.
pub(crate) type Listing = Arc<Mutex<Known>>;

/// `listing`, locked.
fn lock(listing: &Listing) -> std::sync::MutexGuard<'_, Known> {
    listing.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `agents` without PolyWright's own built-ins, kept in `listing` as read
/// now.
fn keep(listing: &Listing, agents: Vec<BlueprintAgent>) -> Vec<BlueprintAgent> {
    let agents: Vec<BlueprintAgent> = agents
        .into_iter()
        .filter(|agent| !saved_agents::is_built_in(&agent.name))
        .collect();
    let mut known = lock(listing);
    known.agents = agents.clone();
    known.read_at = Some(Instant::now());
    agents
}

impl Service {
    /// Every blueprint installed in Leviath but PolyWright's own built-ins,
    /// for a command: the read this command already made, else a fresh
    /// one. None for a backend that keeps no blueprints, or when Leviath
    /// can't be read.
    pub(crate) fn leviath_agents(&self) -> Vec<BlueprintAgent> {
        if !self.backend.keeps_blueprints() {
            return Vec::new();
        }
        {
            let known = lock(&self.leviath_listing);
            if known.read_at.is_some_and(|at| at.elapsed() < COMMAND_AGE) {
                return known.agents.clone();
            }
        }
        match self.runtime.block_on(self.backend.installed_agents()) {
            Ok(listed) => keep(&self.leviath_listing, listed),
            Err(error) => {
                tracing::warn!(%error, "the agents installed in Leviath could not be read");
                Vec::new()
            }
        }
    }

    /// The installed agents a turn is told of, without waiting: the last
    /// list read, a fresh one asked for in the background when it is old.
    pub(crate) fn turn_leviath_agents(&self) -> Vec<BlueprintAgent> {
        if !self.backend.keeps_blueprints() {
            return Vec::new();
        }
        let mut known = lock(&self.leviath_listing);
        let stale = known.read_at.is_none_or(|at| at.elapsed() >= TURN_AGE);
        if stale && !known.refreshing {
            known.refreshing = true;
            let (backend, listing) = (Arc::clone(&self.backend), Arc::clone(&self.leviath_listing));
            self.runtime.spawn(async move {
                let read = backend.installed_agents().await;
                if let Ok(listed) = read {
                    keep(&listing, listed);
                }
                lock(&listing).refreshing = false;
            });
        }
        known.agents.clone()
    }

    /// Make the next read of what Leviath has installed a fresh one, after
    /// PolyWright changed it.
    pub(crate) fn forget_leviath(&self) {
        lock(&self.leviath_listing).read_at = None;
    }
}
