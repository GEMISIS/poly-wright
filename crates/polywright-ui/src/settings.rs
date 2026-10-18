//! The user's shell settings, persisted through eframe's storage.
//!
//! Only what the shell itself owns lives here. Settings the worker keeps,
//! such as the autonomy level, are shown from its setup report.

use serde::{Deserialize, Serialize};

/// The storage key every setting is saved under, as one value.
pub(crate) const SETTINGS_KEY: &str = "polywright.settings";

/// The volume sound starts at before the user picks one.
pub(crate) const DEFAULT_VOLUME: f32 = 0.6;

/// Sound preferences that survive a restart.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Settings {
    /// Whether sound cues play at all.
    pub(crate) sound_enabled: bool,
    /// How loud cues play, from 0 (silent) to 1 (full).
    pub(crate) volume: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            sound_enabled: true,
            volume: DEFAULT_VOLUME,
        }
    }
}

impl Settings {
    /// The settings saved in `storage`, or the defaults when there are none
    /// or they cannot be read.
    pub(crate) fn load(storage: Option<&dyn eframe::Storage>) -> Self {
        storage
            .and_then(|storage| eframe::get_value::<Self>(storage, SETTINGS_KEY))
            .unwrap_or_default()
            .sanitized()
    }

    /// Write the settings to `storage`.
    pub(crate) fn save(&self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, SETTINGS_KEY, self);
    }

    /// The same settings with the volume forced into `0..=1`, so a hand-edited
    /// or corrupted file can never blast the speakers.
    fn sanitized(self) -> Self {
        let volume = if self.volume.is_finite() {
            self.volume.clamp(0.0, 1.0)
        } else {
            DEFAULT_VOLUME
        };
        Self { volume, ..self }
    }
}

#[cfg(test)]
mod tests;
