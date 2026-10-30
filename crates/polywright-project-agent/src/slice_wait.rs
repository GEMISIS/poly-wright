//! A slice's media piece that no model can make is held before it runs.
//!
//! Its need is the media its item's slot takes, for the purpose the slot
//! says, or the piece's words and its item's say (a "sound effect"). When
//! no model the user can reach makes it, running the piece's agent spends
//! money on nothing: it can only say it was blocked. So it is held at once,
//! with the real cause: the user said no to connecting one
//! ([`crate::declined`]), or a request for one is open and waits for them.

use polywright_backend::tools::SliceMedia;
use polywright_core::capability::purposes;
use polywright_core::capability::resolve::{Scope, StageNeed};
use polywright_core::item::ItemKey;
use polywright_core::specialist::needs_a_model;
use serde_json::Value;

use crate::declined::same_need;
use crate::designing::waits;
use crate::service::Service;

/// Why a piece waits for a request still open.
pub(crate) const WAITING: &str = "waiting for a model";

impl Service {
    /// Why `media`, a slice's piece, is held before it runs: no model makes
    /// what it needs. `None` runs it: a model makes it, or its need isn't
    /// known. A need nobody has asked for yet is asked for now, in the
    /// setup's conversation, and the piece waits for it.
    pub(crate) fn media_unmade(&self, media: &SliceMedia) -> Option<String> {
        let need = self.media_need(media)?;
        let snapshot = self.snapshot().ok()?;
        let routed = self.route_stages(std::slice::from_ref(&need), Scope::Agent, &snapshot);
        let status = routed.first().and_then(|routed| waits(&routed.pick))?;
        let content = need.content();
        let purpose = need.purpose.clone().unwrap_or_default().replace('_', " ");
        let kind = need.writes[0]
            .split('/')
            .next()
            .unwrap_or_default()
            .to_string();
        if self.was_declined(&content) {
            return Some(format!(
                "no model makes {purpose} {kind} yet (you declined connecting one)"
            ));
        }
        let asked = self
            .state()
            .capabilities
            .values()
            .any(|open| same_need(&open.needs, &content));
        if !asked && let Some(home) = self.creation_record().and_then(|record| record.agent) {
            let for_what = format!("{} ({})", media.item, media.slot.trim());
            self.raise(&home, for_what, content, status, None);
        }
        Some(WAITING.to_string())
    }

    /// What `media` needs a model to make: the media its item's slot takes,
    /// for the slot's purpose, else the one its words and its item's say.
    fn media_need(&self, media: &SliceMedia) -> Option<StageNeed> {
        let key = ItemKey::parse(&media.item).ok()?;
        let (catalog, registry) = self.kinds().ok()?;
        let kind = catalog.get(key.kind.as_str())?;
        let slot = kind
            .parts
            .iter()
            .find(|slot| slot.name == media.slot.trim())?;
        let mime = slot
            .accepts
            .iter()
            .find(|pattern| needs_a_model(pattern, &registry))?;
        let mut words = media.what.clone();
        if let Some(item) = self.store.load_item(&key).ok().flatten() {
            for value in item.fields.values() {
                if let Value::String(text) = value {
                    words.push(' ');
                    words.push_str(text);
                }
            }
        }
        // What the kind and its slot say it is comes before the piece's
        // words: live run 8's sound effects ("Springy boing on jump") said
        // nothing, so they ran on no model made for them.
        let kind_words = format!("{} {} {}", kind.name, kind.description, slot.description);
        let purpose = slot
            .purpose
            .clone()
            .or_else(|| one_purpose(mime, &kind_words))
            .or_else(|| purposes::infer(mime, &words))?;
        Some(StageNeed {
            stage: media.slot.trim().to_string(),
            writes: vec![mime.clone()],
            purpose: Some(purpose),
            ..StageNeed::default()
        })
    }
}

/// The one purpose `words` say the media `mime` is for; `None` when they
/// say none, or several.
fn one_purpose(mime: &str, words: &str) -> Option<String> {
    let mut said = purposes::infer_all(mime, words);
    match said.len() {
        1 => said.pop(),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
