//! A request the user said no to stays answered.
//!
//! A capability request the user declines or dismisses is remembered for
//! the session, with the catalog as it stood. A request that would open on
//! its own afterwards for the same need (an agent's stage waiting for a
//! model, the Project Agent's or the setup's check) does not, until the
//! catalog changes: the user is not asked again for what they turned down.
//! Asking for it themselves (Find a model for…) asks again, and forgets
//! the no. A dispatch waiting for the model is still asked for: it cannot
//! run otherwise, and the user is told why it did not.
//!
//! The same need is the same content made for the same purpose: a request
//! for "audio/* for sound_effect" is the one declined as "audio/wav for
//! sound_effect", whatever either reads.

use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hash, Hasher};

use polywright_core::capability::{ContentNeed, Direction};

use crate::service::Service;

/// A request the user said no to: what it asked for, and the catalog then.
#[derive(Debug, Clone)]
pub(crate) struct Declined {
    /// What it asked a model to handle.
    needs: Vec<ContentNeed>,
    /// The catalog when the user said no ([`Service::catalog_print`]).
    catalog: u64,
}

impl Service {
    /// The user said no to a request for `needs`.
    pub(crate) fn remember_declined(&self, needs: Vec<ContentNeed>) {
        let catalog = self.catalog_print();
        self.state().declined.push(Declined { needs, catalog });
    }

    /// Whether the user said no to `needs`, and nothing they can reach has
    /// changed since.
    pub(crate) fn was_declined(&self, needs: &[ContentNeed]) -> bool {
        let catalog = self.catalog_print();
        self.state()
            .declined
            .iter()
            .any(|declined| declined.catalog == catalog && same_need(&declined.needs, needs))
    }

    /// The user asked for `needs` themselves: their no to it is over.
    pub(crate) fn forget_declined(&self, needs: &[ContentNeed]) {
        let mut state = self.state();
        state
            .declined
            .retain(|declined| !same_need(&declined.needs, needs));
    }

    /// A fingerprint of what the user can reach, as Leviath last said: the
    /// models set up, with what each takes and makes, and the providers set
    /// up. Nothing read yet is a catalog of its own.
    fn catalog_print(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        if let Some(snapshot) = self.cached_snapshot() {
            let (models, providers, _) = snapshot.as_ref();
            let models: BTreeSet<_> = models
                .iter()
                .filter(|model| model.configured)
                .map(|model| {
                    let route = (&model.provider, &model.model);
                    (route, &model.input_types, &model.output_types)
                })
                .collect();
            let providers: BTreeSet<_> = providers
                .iter()
                .filter(|provider| provider.configured)
                .map(|provider| &provider.id)
                .collect();
            (models, providers).hash(&mut hasher);
        }
        hasher.finish()
    }
}

/// Whether `asked` is the need `declined` was: every type it makes is one
/// `declined` makes, the same kind of media for the same purpose. A need
/// that makes nothing is the same only as exactly the same reads.
pub(crate) fn same_need(declined: &[ContentNeed], asked: &[ContentNeed]) -> bool {
    let makes = |needs: &[ContentNeed]| -> Vec<(String, Option<String>)> {
        needs
            .iter()
            .filter(|need| need.direction == Direction::Write)
            .map(|need| {
                let kind = need.mime.split('/').next().unwrap_or_default();
                (kind.to_ascii_lowercase(), need.purpose.clone())
            })
            .collect()
    };
    let (before, now) = (makes(declined), makes(asked));
    if now.is_empty() {
        let key = |need: &ContentNeed| (need.mime.clone(), need.direction == Direction::Read);
        let (a, b): (BTreeSet<_>, BTreeSet<_>) = (
            declined.iter().map(key).collect(),
            asked.iter().map(key).collect(),
        );
        return before.is_empty() && a == b;
    }
    now.iter().all(|made| before.contains(made))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn need(mime: &str, direction: Direction, purpose: Option<&str>) -> ContentNeed {
        ContentNeed {
            mime: mime.to_string(),
            direction,
            why: String::new(),
            purpose: purpose.map(str::to_string),
        }
    }

    #[test]
    fn a_no_before_any_catalog_was_read_holds_until_it_is_forgotten() {
        let unit = crate::tests::support::Rig::new(Vec::new()).unit();
        let asked = [need("audio/wav", Direction::Write, Some("music"))];
        assert!(!unit.service.was_declined(&asked));
        unit.service.remember_declined(asked.to_vec());
        assert!(
            unit.service.was_declined(&asked),
            "nothing read is one catalog"
        );
        unit.service.forget_declined(&asked);
        assert!(!unit.service.was_declined(&asked));
    }

    #[test]
    fn the_same_need_makes_the_same_media_for_the_same_purpose() {
        let effects = |mime: &str| need(mime, Direction::Write, Some("sound_effect"));
        let declined = [effects("audio/wav")];
        // What the live setup asked for again, reading pictures besides.
        let again = [need("image/*", Direction::Read, None), effects("audio/*")];
        assert!(same_need(&declined, &again));
        assert!(same_need(&declined, &[effects("AUDIO/mpeg")]));
        // Music is another need, and so is making pictures as well.
        let music = need("audio/*", Direction::Write, Some("music"));
        assert!(!same_need(&declined, &[music]));
        let both = [
            effects("audio/*"),
            need("image/png", Direction::Write, None),
        ];
        assert!(!same_need(&declined, &both));
        // A need that only reads is the same only as exactly those reads.
        let reads = [need("model/stl", Direction::Read, None)];
        assert!(same_need(&reads, &reads));
        assert!(!same_need(&declined, &reads));
        assert!(!same_need(
            &reads,
            &[need("model/obj", Direction::Read, None)]
        ));
    }
}
