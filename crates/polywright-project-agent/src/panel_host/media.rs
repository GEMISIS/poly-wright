//! Panels' media asks ([`PanelCommand::LoadPicture`], `LoadFrame`,
//! `LoadLayer`, `LoadTrack`), each decoded off the UI thread and answered
//! with its event.
//!
//! - **Bounded.** Decodes run in a [`Lane`] of [`MEDIA_JOBS`]: a gallery
//!   of two hundred sounds waits in its queue rather than taking the
//!   pool's threads from slices and approvals.
//! - **Coalesced.** An ask the same as one still being decoded (the same
//!   file at the same `sha256`, the same frame) joins it: one decode, and
//!   each panel that asked is answered.
//! - **Always answered.** A decode that fails answers with why; one that
//!   hits a bug answers with that too (and the user is told), so the UI
//!   never waits for an answer that won't come.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use polywright_core::worker::{DecodedImage, Event, PanelCommand, PanelEvent, TrackInfo};

use super::jobs::Lane;
use super::{lock, pictures, track};
use crate::service::Service;

/// How many media decodes run at once.
pub(crate) const MEDIA_JOBS: usize = 4;

/// Why an ask whose decode hit a bug has nothing.
pub(crate) const DECODE_BUG: &str = "PolyWright hit a bug reading this file.";

/// What a media ask asks for, whoever asked.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Ask {
    /// The picture in `slot` of `item`.
    Picture {
        item: String,
        slot: String,
        sha256: Option<String>,
    },
    /// The frame `at_ms` into the video in `slot` of `item`.
    Frame {
        item: String,
        slot: String,
        at_ms: u64,
        sha256: Option<String>,
    },
    /// The image layer `layer` of the working copy of `slot` of `item`.
    Layer {
        item: String,
        slot: String,
        layer: String,
    },
    /// The sound or video in `slot` of `item`.
    Track {
        item: String,
        slot: String,
        sha256: Option<String>,
    },
}

/// What a decode came to: pixels or a track (each ask answers with the
/// one it asks for), or why there are none.
type Loaded = (Result<DecodedImage, String>, Result<TrackInfo, String>);

impl Ask {
    /// The panel asking and what it asks, for a media command; the command
    /// back otherwise.
    pub(crate) fn of(command: PanelCommand) -> Result<(String, Self), PanelCommand> {
        match command {
            PanelCommand::LoadPicture {
                panel,
                item,
                slot,
                sha256,
            } => Ok((panel, Self::Picture { item, slot, sha256 })),
            PanelCommand::LoadFrame {
                panel,
                item,
                slot,
                at_ms,
                sha256,
            } => Ok((
                panel,
                Self::Frame {
                    item,
                    slot,
                    at_ms,
                    sha256,
                },
            )),
            PanelCommand::LoadLayer {
                panel,
                item,
                slot,
                layer,
            } => Ok((panel, Self::Layer { item, slot, layer })),
            PanelCommand::LoadTrack {
                panel,
                item,
                slot,
                sha256,
            } => Ok((panel, Self::Track { item, slot, sha256 })),
            other => Err(other),
        }
    }

    /// What a decode of it that hit a bug comes to.
    fn failed() -> Loaded {
        (Err(DECODE_BUG.to_owned()), Err(DECODE_BUG.to_owned()))
    }

    /// Its answer to `panel`.
    fn reply(&self, panel: String, (picture, track): Loaded) -> PanelEvent {
        let (item, slot) = match self {
            Self::Picture { item, slot, .. }
            | Self::Frame { item, slot, .. }
            | Self::Layer { item, slot, .. }
            | Self::Track { item, slot, .. } => (item.clone(), slot.clone()),
        };
        match self {
            Self::Picture { sha256, .. } => PanelEvent::Picture {
                panel,
                item,
                slot,
                sha256: sha256.clone(),
                picture,
            },
            Self::Frame { at_ms, sha256, .. } => PanelEvent::Frame {
                panel,
                item,
                slot,
                at_ms: *at_ms,
                sha256: sha256.clone(),
                picture,
            },
            Self::Layer { layer, .. } => PanelEvent::Layer {
                panel,
                item,
                slot,
                layer: layer.clone(),
                picture,
            },
            Self::Track { sha256, .. } => PanelEvent::Track {
                panel,
                item,
                slot,
                sha256: sha256.clone(),
                track,
            },
        }
    }
}

/// The media asks being decoded.
pub(crate) struct Media {
    /// Where decodes run.
    lane: Arc<Lane>,
    /// Each ask being decoded, with the panels waiting for it.
    asked: Mutex<BTreeMap<Ask, Vec<String>>>,
}

impl std::fmt::Debug for Media {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Media")
            .field("lane", &self.lane)
            .field("asked", &lock(&self.asked).len())
            .finish()
    }
}

impl Default for Media {
    fn default() -> Self {
        Self {
            lane: Lane::new("decoding a panel's media", MEDIA_JOBS),
            asked: Mutex::default(),
        }
    }
}

impl Media {
    /// Note that `panel` waits for `ask`: true when no decode of it is
    /// going yet, so one should start.
    fn join(&self, panel: String, ask: &Ask) -> bool {
        let mut asked = lock(&self.asked);
        let waiting = asked.entry(ask.clone()).or_default();
        let first = waiting.is_empty();
        if !waiting.contains(&panel) {
            waiting.push(panel);
        }
        first
    }

    /// The panels waiting for `ask`, which is decoded.
    fn done(&self, ask: &Ask) -> Vec<String> {
        lock(&self.asked).remove(ask).unwrap_or_default()
    }

    /// How many asks are being decoded, for tests.
    #[cfg(test)]
    pub(crate) fn asked(&self) -> usize {
        lock(&self.asked).len()
    }
}

impl Service {
    /// `panel` asks for `ask`: decoded in turn, or joined to the same
    /// decode going already.
    pub(crate) fn load_media(self: &Arc<Self>, panel: String, ask: Ask) {
        let media = &self.panels.media;
        if !media.join(panel, &ask) {
            return;
        }
        let service = Arc::clone(self);
        media
            .lane
            .run(&self.panels.jobs, move || service.media_loaded(&ask));
    }

    /// Decode `ask`, and answer every panel waiting for it, whatever came
    /// of it.
    fn media_loaded(&self, ask: &Ask) {
        let loaded = polywright_core::contain::catch(|| self.decode(ask)).unwrap_or_else(|panic| {
            self.hit_bug("decoding a panel's media", &panic);
            Ask::failed()
        });
        for panel in self.panels.media.done(ask) {
            self.emit(Event::Panel(ask.reply(panel, loaded.clone())));
        }
    }

    /// What decoding `ask` comes to.
    fn decode(&self, ask: &Ask) -> Loaded {
        let (root, model) = (&self.project.root, self.model());
        #[cfg(test)]
        if let Some(meanwhile) = lock(&self.panels.decoding).clone() {
            meanwhile();
        }
        match ask {
            Ask::Picture { item, slot, .. } => (pictures::load(root, model, item, slot), none()),
            Ask::Frame {
                item, slot, at_ms, ..
            } => (
                self.panels.frames.load(root, model, item, slot, *at_ms),
                none(),
            ),
            Ask::Layer { item, slot, layer } => (track::layer(model, item, slot, layer), none()),
            Ask::Track { item, slot, .. } => (none(), track::load(root, model, item, slot)),
        }
    }
}

/// What an ask that doesn't want it gets of the other half of [`Loaded`].
fn none<T>() -> Result<T, String> {
    Err(String::new())
}

#[cfg(test)]
mod tests;
