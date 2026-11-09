//! What Leviath has installed, read once for each command and kept for the
//! Project Agent's turns.
//!
//! A command (listing the agents, an agent's page, a dispatch, a save)
//! reads Leviath once and works from that read: a read younger than
//! [`COMMAND_AGE`] is the same command's. The first read starts when the
//! project's session opens, once its setup finds Leviath serving
//! ([`Service::first_leviath_read`]): reading is never a change. The first
//! turn that needs the list waits for that read, up to [`FIRST_WAIT`] and
//! never longer, and a list still unread then is told to the Project Agent
//! as not loaded yet, never as none (live run C's first turn said no
//! installed agent existed); so is one asked for before the setup's probe
//! said whether Leviath keeps blueprints at all. A read that failed, with
//! no list read before it, is told as unreadable ([`Installed`]). Every later turn never waits on Leviath: it
//! takes the last list read, and when that is older than [`TURN_AGE`] (or
//! there is none) it asks for a fresh one in the background, for the turn
//! after. Saving, replacing or removing an agent, and installing or
//! updating a built-in, make the next read a fresh one
//! ([`Service::forget_leviath`]), so a change is seen at once; one made
//! outside PolyWright shows within [`TURN_AGE`].

use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use polywright_backend::BlueprintAgent;
use polywright_core::saved_agents;
use polywright_core::setup::BackendStatus;

use crate::service::Service;

/// How long a read serves the command that made it.
pub(crate) const COMMAND_AGE: Duration = Duration::from_secs(2);

/// How old a list a turn takes may be before it asks for a fresh one.
pub(crate) const TURN_AGE: Duration = Duration::from_secs(30);

/// The longest the first turn that needs the list waits for the first
/// read.
pub(crate) const FIRST_WAIT: Duration = Duration::from_millis(1_500);

/// The last list of installed agents read.
#[derive(Debug, Default)]
pub(crate) struct Known {
    /// Every installed agent but PolyWright's own built-ins.
    pub(crate) agents: Vec<BlueprintAgent>,
    /// When it was read; `None` when it is to be read afresh.
    pub(crate) read_at: Option<Instant>,
    /// Whether a background read is on its way.
    pub(crate) refreshing: bool,
    /// Whether a list was ever read: until then what is installed is not
    /// known.
    pub(crate) loaded: bool,
    /// Whether a turn has waited for the first read already: only the
    /// first does.
    pub(crate) waited: bool,
    /// Whether the last read failed.
    pub(crate) failed: bool,
}

/// What a turn is told of the agents installed in Leviath.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Installed {
    /// The last list read: empty too for a backend that keeps no
    /// blueprints, of which nothing is said.
    Listed(Vec<BlueprintAgent>),
    /// Not read yet, or not known yet whether there is anything to read.
    NotLoaded,
    /// Its read failed, and no list was read before.
    Unreadable,
}

impl Installed {
    /// The agents listed; none when they aren't known.
    pub(crate) fn listed(&self) -> &[BlueprintAgent] {
        match self {
            Installed::Listed(agents) => agents,
            _ => &[],
        }
    }
}

/// The last list, shared with the background read that refreshes it, and
/// the signal a read ending gives the turn waiting on it.
#[derive(Debug, Default)]
pub(crate) struct Shared {
    /// The last list.
    pub(crate) known: Mutex<Known>,
    /// Signalled whenever a read ends, read or not.
    ended: Condvar,
}

/// The last list, shared.
pub(crate) type Listing = Arc<Shared>;

/// `listing`'s list, locked.
fn lock(listing: &Listing) -> std::sync::MutexGuard<'_, Known> {
    listing.known.lock().unwrap_or_else(PoisonError::into_inner)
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
    known.loaded = true;
    known.failed = false;
    agents
}

/// Note in `listing` that a read failed.
fn failed(listing: &Listing) {
    lock(listing).failed = true;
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
                failed(&self.leviath_listing);
                Vec::new()
            }
        }
    }

    /// Start the first read of what Leviath has installed, in the
    /// background, when the project's session opens and Leviath keeps
    /// blueprints; nothing when a list was read or a read is on its way.
    pub(crate) fn first_leviath_read(&self) {
        if !self.backend.keeps_blueprints() {
            return;
        }
        let mut known = lock(&self.leviath_listing);
        if !known.loaded {
            self.refresh(&mut known);
        }
    }

    /// Ask for a fresh list in the background, unless a read is on its way
    /// (`known` says).
    fn refresh(&self, known: &mut Known) {
        if known.refreshing {
            return;
        }
        known.refreshing = true;
        let (backend, listing) = (Arc::clone(&self.backend), Arc::clone(&self.leviath_listing));
        self.runtime.spawn(async move {
            match backend.installed_agents().await {
                Ok(listed) => {
                    keep(&listing, listed);
                }
                Err(_) => failed(&listing),
            }
            lock(&listing).refreshing = false;
            listing.ended.notify_all();
        });
    }

    /// The installed agents a turn is told of: the last list read, a fresh
    /// one asked for in the background when it is old. Only the first turn
    /// that asks before any list was read waits for the read, up to
    /// [`FIRST_WAIT`]. Not loaded while no list was read, or while the
    /// setup's probe hasn't said whether Leviath keeps blueprints (the
    /// first read starts once it has); unreadable when the read failed.
    /// Empty for a backend that keeps no blueprints.
    pub(crate) fn turn_leviath_agents(&self) -> Installed {
        if !self.backend.keeps_blueprints() {
            return match self.last_backend() {
                BackendStatus::Unknown => Installed::NotLoaded,
                _ => Installed::Listed(Vec::new()),
            };
        }
        let mut known = lock(&self.leviath_listing);
        if known.read_at.is_none_or(|at| at.elapsed() >= TURN_AGE) {
            self.refresh(&mut known);
        }
        if !known.loaded && !known.waited {
            known.waited = true;
            let ended = &self.leviath_listing.ended;
            let waited = ended.wait_timeout_while(known, FIRST_WAIT, |known| known.refreshing);
            known = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
        match (known.loaded, known.failed) {
            (true, _) => Installed::Listed(known.agents.clone()),
            (false, true) => Installed::Unreadable,
            (false, false) => Installed::NotLoaded,
        }
    }

    /// Make the next read of what Leviath has installed a fresh one, after
    /// PolyWright changed it.
    pub(crate) fn forget_leviath(&self) {
        lock(&self.leviath_listing).read_at = None;
    }
}
