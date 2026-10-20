//! A panel's own state written back (contract §17.8.1): what its controls
//! write into `.polywright/panels/<id>/state.json` (a trim, a time, a
//! choice) reaches the disk through the worker, so it survives a restart.
//!
//! Each write is fenced to the panel's own folder and to JSON. Writes to one
//! file are debounced: the first starts a wait of [`DEBOUNCE_MS`], later
//! ones replace the text waiting, and when the wait is over the latest text
//! is written, atomically.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use polywright_a2ui::web::is_panel_state;
use polywright_core::project_file;
use polywright_core::worker::Subject;

use crate::service::Service;

/// How long a panel's state waits for more changes before it is written,
/// in milliseconds.
pub(crate) const DEBOUNCE_MS: u64 = 400;

/// The panel state waiting to be written.
#[derive(Debug)]
pub(crate) struct StateWrites {
    /// The latest text of each file waiting, by path.
    waiting: Mutex<BTreeMap<String, String>>,
    /// How long a write waits, in milliseconds.
    pub(crate) debounce_ms: AtomicU64,
}

impl Default for StateWrites {
    fn default() -> Self {
        Self {
            waiting: Mutex::default(),
            debounce_ms: AtomicU64::new(DEBOUNCE_MS),
        }
    }
}

impl Service {
    /// SavePanelState: write `text` to the panel `view`'s state file `path`
    /// once its changes settle; refuse a file outside its folder, or text
    /// that is not JSON.
    pub(crate) fn save_panel_state(self: &Arc<Self>, view: String, path: String, text: String) {
        if !is_panel_state(&path, &view) {
            let why = format!(
                "A panel writes back only JSON in its own folder, .polywright/panels/{view}/; \
                 {path} isn't."
            );
            return self.refuse(Subject::View(view), why);
        }
        if let Err(error) = serde_json::from_str::<serde_json::Value>(&text) {
            let why = format!("{path} wasn't written: it isn't JSON ({error}).");
            return self.refuse(Subject::View(view), why);
        }
        let first = {
            let mut waiting = self
                .state_writes
                .waiting
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            waiting.insert(path.clone(), text).is_none()
        };
        if !first {
            return;
        }
        let wait = self.state_writes.debounce_ms.load(Ordering::SeqCst);
        self.spawn(Box::new(move |service| {
            std::thread::sleep(Duration::from_millis(wait));
            let text = service
                .state_writes
                .waiting
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&path);
            let written =
                text.map(|text| project_file::write(&service.project.root, &path, &text, false));
            if let Some(Err(why)) = written {
                tracing::warn!(%why, %path, "a panel's state could not be written");
                service.refuse(Subject::View(view), why);
            }
        }));
    }
}

#[cfg(test)]
mod tests;
