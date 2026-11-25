//! What a design's model must handle beyond text, and nothing more.
//!
//! A stage needs a type when a region it sees is *for* that type. A region
//! that takes whatever comes ([`catch_all`]: `*/*`, or the media of more
//! than [`CATCH_ALL_FAMILIES`] families, such as an `attachments` region
//! listing `image/*`, `audio/*`, `video/*` and `model/*`) is a landing place,
//! not a need: it makes no stage need a model that reads all of them.
//!
//! The needs a design keeps ([`own_needs`]) are only those its stages read
//! or make: a declared read no stage's regions take is dropped, and so is
//! one the kinds it consumes already say (their regions bring it, and a
//! dispatch routes on those), as the agent creator's prompt asks. A
//! declared need survives when a stage reads or makes it, and stands for
//! that stage's family (`audio/mpeg` for music, over the stage's
//! `audio/*`), keeping its purpose.

use leviath_core::mime::MimeRegistry;
use polywright_core::specialist::needs_a_model;
use serde_json::Value;

use super::strings;

/// The most media families a region may take and still be for them.
pub(crate) const CATCH_ALL_FAMILIES: usize = 2;

/// Whether a region taking `accepts` takes whatever comes: `*/*`, or the
/// media of more than [`CATCH_ALL_FAMILIES`] families.
pub(crate) fn catch_all(accepts: &[String], registry: &MimeRegistry) -> bool {
    let mut families: Vec<&str> = Vec::new();
    for pattern in accepts {
        let family = pattern.split('/').next().unwrap_or_default().trim();
        if family == "*" {
            return true;
        }
        if needs_a_model(pattern, registry) && !families.contains(&family) {
            families.push(family);
        }
    }
    families.len() > CATCH_ALL_FAMILIES
}

/// The types `region` makes a stage that sees it need a model for: what it
/// takes beyond text, or nothing when it takes whatever comes.
pub(crate) fn region_media(region: &Value, registry: &MimeRegistry) -> Vec<String> {
    let accepts = strings(region.get("accepts"));
    if catch_all(&accepts, registry) {
        return Vec::new();
    }
    accepts
        .into_iter()
        .filter(|pattern| needs_a_model(pattern, registry))
        .collect()
}

#[cfg(test)]
mod tests;
