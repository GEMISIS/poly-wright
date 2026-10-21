//! Crash restarts (`restart: on_crash`): a live app whose run crashed
//! runs again after a backoff, under the same approval, at most
//! [`MAX_RESTARTS`] times in [`WINDOW_MS`].

use super::Engine;
use crate::doc::Restart;

/// The most restarts in any [`WINDOW_MS`].
const MAX_RESTARTS: usize = 3;

/// The window the restarts are counted in.
const WINDOW_MS: u64 = 60_000;

/// The first restart's delay; each later one in the window doubles it.
const FIRST_DELAY_MS: u64 = 1_000;

impl Engine {
    /// `node`'s run crashed: schedule its restart when its command asks
    /// for one, or say why it won't restart. Nothing happens when a queued
    /// run already started. (A preview never runs, so never restarts.)
    pub(super) fn crashed(&mut self, node: &str) {
        let now = self.now_ms;
        let state = self.command(node);
        let on_crash = state
            .def
            .surface
            .as_ref()
            .is_some_and(|surface| surface.restart == Restart::OnCrash);
        if !on_crash || state.run.is_some() {
            return;
        }
        state
            .restarts
            .retain(|at| now.saturating_sub(*at) < WINDOW_MS);
        let recent = state.restarts.len();
        if recent >= MAX_RESTARTS {
            let crashes = recent + 1;
            let message = format!(
                "the app crashed {crashes} times in a minute, so it wasn't restarted; \
                 press Run to start it again"
            );
            return self.issue(node, message);
        }
        state.restart_at = Some(now.saturating_add(FIRST_DELAY_MS << recent));
    }

    /// Start every restart that is due.
    pub(super) fn restart_due(&mut self) {
        let now = self.now_ms;
        let due: Vec<String> = self
            .commands
            .iter()
            .filter(|(_, state)| state.restart_at.is_some_and(|at| at <= now))
            .map(|(id, _)| id.clone())
            .collect();
        for node in due {
            let state = self.command(&node);
            state.restart_at = None;
            state.restarts.push(now);
            self.start(&node, true);
        }
    }

    /// When the next restart is due.
    pub(super) fn next_restart(&self) -> Option<u64> {
        self.commands
            .values()
            .filter_map(|state| state.restart_at)
            .min()
    }
}
