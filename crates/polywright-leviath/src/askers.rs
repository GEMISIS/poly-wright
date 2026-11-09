//! Which sub-agent run asked each question a task reported: written by the
//! task's [`crate::events::Tracker`] as it reports and settles them, read by
//! the backend when the user answers, so the answer reaches the run that is
//! waiting. One map, shared, never copied.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The run below a task's that asked each open question, by the question's
/// id. Clones share one map.
#[derive(Debug, Clone, Default)]
pub struct Askers(Arc<Mutex<BTreeMap<String, String>>>);

impl Askers {
    /// The map, whatever a panicked holder left.
    fn map(&self) -> MutexGuard<'_, BTreeMap<String, String>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The run that asked question `id`; `None` for the task's own run's
    /// questions, and for one settled or never asked.
    pub fn get(&self, id: &str) -> Option<String> {
        self.map().get(id).cloned()
    }

    /// Note that `run` asked question `id`.
    pub fn insert(&self, id: &str, run: &str) {
        self.map().insert(id.to_string(), run.to_string());
    }

    /// Forget question `id`, settled.
    pub fn remove(&self, id: &str) {
        self.map().remove(id);
    }
}

impl PartialEq for Askers {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || *self.map() == *other.map()
    }
}

impl Eq for Askers {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clones_share_one_map_and_equal_maps_are_equal() {
        let askers = Askers::default();
        let shared = askers.clone();
        askers.insert("q1", "r2");
        assert_eq!(shared.get("q1").as_deref(), Some("r2"));
        assert_eq!(askers, shared);
        let other = Askers::default();
        assert_ne!(askers, other);
        other.insert("q1", "r2");
        assert_eq!(askers, other);
        shared.remove("q1");
        assert_eq!(askers.get("q1"), None);
    }
}
