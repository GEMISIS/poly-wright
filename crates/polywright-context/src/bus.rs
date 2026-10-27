//! Change notifications: after every applied change the store sends a
//! [`Changed`] to everyone [subscribed](Bus::subscribe), so open panels
//! re-resolve the bindings it touched (see
//! [`crate::query::Subscriptions`]).
//!
//! A project on disk has one bus per root in the process
//! ([`Bus::for_root`]), shared by every [`crate::Store`] over it and by the
//! free [`crate::store::apply`]; a store in memory has its own. Changes
//! made by another process (the context MCP server, a `git pull`) reach
//! it through [`crate::Store::reload_from_disk`], which a file watcher
//! feeds.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use serde::{Deserialize, Serialize};

/// What one change touched.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changed {
    /// The items it changed, by `kind/id`.
    pub keys: Vec<String>,
    /// The kinds it changed, or whose items it changed.
    pub kinds: Vec<String>,
    /// Its log entry; `None` for a change read from disk.
    pub seq: Option<u64>,
}

impl Changed {
    /// Whether it touched nothing at all.
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty() && self.kinds.is_empty() && self.seq.is_none()
    }
}

/// Where changes are announced.
#[derive(Debug, Default)]
pub struct Bus {
    /// Everyone listening.
    listeners: Mutex<Vec<Sender<Changed>>>,
}

impl Bus {
    /// A bus of its own, with no listeners.
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// The bus of the project at `root`, the same for every caller in the
    /// process; a new one of its own for `None`.
    pub fn for_root(root: Option<&Path>) -> Arc<Self> {
        static SHARED: OnceLock<Mutex<HashMap<PathBuf, Arc<Bus>>>> = OnceLock::new();
        let Some(root) = root else {
            return Self::new();
        };
        let mut shared = SHARED
            .get_or_init(Mutex::default)
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        Arc::clone(shared.entry(root.to_path_buf()).or_default())
    }

    /// Hear about every change from now on.
    pub fn subscribe(&self) -> Receiver<Changed> {
        let (sender, receiver) = channel();
        self.lock().push(sender);
        receiver
    }

    /// Announce `changed` to everyone still listening; nothing for an
    /// empty change.
    pub fn send(&self, changed: Changed) {
        if changed.is_empty() {
            return;
        }
        self.lock()
            .retain(|listener| listener.send(changed.clone()).is_ok());
    }

    /// How many are listening.
    pub fn listeners(&self) -> usize {
        self.lock().len()
    }

    /// The listeners, even after a panic elsewhere left them locked.
    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Sender<Changed>>> {
        self.listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listeners_hear_each_change_until_they_go() {
        let bus = Bus::new();
        let one = bus.subscribe();
        let two = bus.subscribe();
        bus.send(Changed::default());
        let change = Changed {
            keys: vec!["a/b".into()],
            ..Changed::default()
        };
        bus.send(change.clone());
        assert_eq!(one.try_recv().unwrap(), change);
        assert!(one.try_recv().is_err());
        drop(two);
        bus.send(change.clone());
        assert_eq!(bus.listeners(), 1);
        assert_eq!(one.try_recv().unwrap(), change);
    }

    #[test]
    fn a_project_on_disk_has_one_bus() {
        let root = Path::new("/tmp/one-bus");
        assert!(Arc::ptr_eq(
            &Bus::for_root(Some(root)),
            &Bus::for_root(Some(root))
        ));
        assert!(!Arc::ptr_eq(&Bus::for_root(None), &Bus::for_root(None)));
    }
}
