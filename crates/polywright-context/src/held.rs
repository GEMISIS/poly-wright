//! Held placements: an agent's proposed change to an item that changed
//! since the agent was fed it, which [`Store::apply`] held
//! ([`crate::Refusal::Held`]) rather than let it overwrite what changed.
//!
//! Before the conflict resolver is asked, code settles what it safely
//! can ([`Store::settle_held`]): a field-level three-way merge between the
//! item as the agent was fed it (its version then, read back from the
//! log), the item now, and the proposal. A change to a field nobody else
//! touched applies on the item as it is now, still behind a version guard,
//! so the item is checked again just before it lands; one the item already
//! has is done. Anything else is left open for the resolver, or the user.

use panel_spec::slice::Mutation;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::item::{ItemKey, ItemRecord};
use crate::log::Entry;
use crate::store::{Applied, Envelope, Refusal, Store};

/// A proposed change held because its item changed since it was fed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeldPlacement {
    /// The item, `kind/id`.
    pub key: String,
    /// The item's version when the agent was fed it.
    pub fed_version: u64,
    /// The proposal, as it was applied (its guard at `fed_version`).
    pub proposal: Envelope,
    /// The item now; `None` when it is gone.
    pub current: Option<ItemRecord>,
}

/// How a conflict code looked at came out.
#[derive(Debug, Clone, PartialEq)]
pub enum Settled<T> {
    /// It was safe, and is applied.
    Applied(Applied),
    /// Nothing was left to do: the item already has the change.
    Done,
    /// Code can't settle it safely: why, and the conflict, for the
    /// resolver.
    Open {
        /// Why, in a sentence.
        why: String,
        /// The conflict.
        conflict: T,
    },
}

impl<T> Settled<T> {
    /// Whether it is still open.
    pub fn is_open(&self) -> bool {
        matches!(self, Settled::Open { .. })
    }
}

/// What the three-way merge says about one proposal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Merge {
    /// What it changes nobody else changed: it applies as it is.
    Safe,
    /// The item already has it.
    Done,
    /// It touches what changed, or can't be told: why.
    Open(String),
}

impl HeldPlacement {
    /// The proposal held as `refusal` (a [`Refusal::Held`]) in `store`,
    /// with the item as it is now; `None` for any other refusal.
    pub fn from_refusal(store: &Store, proposal: Envelope, refusal: &Refusal) -> Option<Self> {
        let Refusal::Held { item, base, .. } = refusal else {
            return None;
        };
        let current = ItemKey::parse(item)
            .ok()
            .and_then(|key| store.backend().load_item(&key).ok().flatten());
        Some(Self {
            key: item.clone(),
            fed_version: *base,
            proposal,
            current,
        })
    }

    /// The item as the agent was fed it, from `store`'s log: the record
    /// at `fed_version` that some later change replaced (or the item now,
    /// when it is still at that version).
    pub fn fed(&self, store: &Store) -> Option<ItemRecord> {
        if let Some(current) = self
            .current
            .as_ref()
            .filter(|current| current.version == self.fed_version)
        {
            return Some(current.clone());
        }
        let entries = store.log().entries().ok()?;
        entries.iter().rev().find_map(|entry| match entry {
            Entry::Mutation(entry) => entry
                .inverse
                .iter()
                .filter_map(|prior| prior.item(&self.key))
                .find(|record| record.version == self.fed_version)
                .cloned(),
            _ => None,
        })
    }
}

/// The three-way merge of `proposal` between `fed` (the item as the agent
/// saw it) and `current` (the item now).
pub(crate) fn merge(
    fed: Option<&ItemRecord>,
    current: Option<&ItemRecord>,
    proposal: &Mutation,
) -> Merge {
    let Some(current) = current else {
        return Merge::Open("the item was removed since".to_owned());
    };
    let unknown = || Merge::Open("the version it was proposed against is no longer known".into());
    match proposal {
        Mutation::SetField { path, value, .. } => {
            let now = field(current, path);
            if now.as_ref() == Some(value) {
                return Merge::Done;
            }
            let Some(fed) = fed else {
                return unknown();
            };
            match field(fed, path) == now {
                true => Merge::Safe,
                false => Merge::Open(format!("{path} changed since, to another value")),
            }
        }
        Mutation::AddLink { link, to, .. } | Mutation::RemoveLink { link, to, .. } => {
            let has = current
                .refs
                .iter()
                .any(|r| r.name == *link && r.key().to_string() == *to);
            match (has, matches!(proposal, Mutation::AddLink { .. })) {
                (true, true) | (false, false) => Merge::Done,
                _ => Merge::Safe,
            }
        }
        Mutation::Annotate { .. } => Merge::Safe,
        Mutation::SetAsset { slot, path, .. } => {
            let part = |record: &ItemRecord| {
                record
                    .parts
                    .iter()
                    .find(|part| part.slot == *slot)
                    .map(|part| (part.path.to_string(), part.blob.sha256.clone()))
            };
            let now = part(current);
            if now.as_ref().is_some_and(|(at, _)| at == path) {
                return Merge::Done;
            }
            let Some(fed) = fed else {
                return unknown();
            };
            match part(fed) == now {
                true => Merge::Safe,
                false => Merge::Open(format!("its {slot} file changed since")),
            }
        }
        Mutation::AddEditLayer { slot, .. } => {
            let Some(fed) = fed else {
                return unknown();
            };
            let sha = |record: &ItemRecord| {
                record
                    .parts
                    .iter()
                    .find(|part| part.slot == *slot)
                    .map(|part| part.blob.sha256.clone())
            };
            match sha(fed) == sha(current) {
                true => Merge::Safe,
                false => Merge::Open(format!("its {slot} file changed since the layer was made")),
            }
        }
        other => Merge::Open(format!(
            "a {:?} on an item that changed can't be merged by itself",
            other.kind()
        )),
    }
}

/// The field at the JSON Pointer `path` of `record`.
fn field(record: &ItemRecord, path: &str) -> Option<Value> {
    Value::Object(record.fields.clone()).pointer(path).cloned()
}

impl Store {
    /// Settle `held` by code when it is safe (see `merge`): applied on
    /// the item as it is now, guarded by its version, so a change in the
    /// meantime leaves it open; done when the item already has it; else
    /// open for the resolver, with the item as it is now.
    pub fn settle_held(&self, mut held: HeldPlacement) -> Settled<HeldPlacement> {
        held.current = ItemKey::parse(&held.key)
            .ok()
            .and_then(|key| self.backend().load_item(&key).ok().flatten());
        let fed = held.fed(self);
        let verdict = merge(fed.as_ref(), held.current.as_ref(), &held.proposal.mutation);
        let why = match verdict {
            Merge::Done => return Settled::Done,
            Merge::Open(why) => why,
            Merge::Safe => {
                let version = held.current.as_ref().map_or(0, |c| c.version);
                let envelope = held.proposal.clone().base(version);
                match self.apply(envelope) {
                    Ok(applied) => return Settled::Applied(applied),
                    Err(refusal) => refusal.to_string(),
                }
            }
        };
        Settled::Open {
            why,
            conflict: held,
        }
    }

    /// [`Store::settle_held`] for each of `held`, in order.
    pub fn settle_all_held(&self, held: Vec<HeldPlacement>) -> Vec<Settled<HeldPlacement>> {
        held.into_iter().map(|one| self.settle_held(one)).collect()
    }

    /// Apply `held`'s proposal over the item as it is now, whatever changed
    /// since: the user's choice to keep the agent's, so accepted
    /// ([`Envelope::accepted`]).
    pub fn force_held(&self, held: &HeldPlacement) -> Result<Applied, Refusal> {
        let mut envelope = held.proposal.clone().accepted();
        envelope.base_version = None;
        self.apply(envelope)
    }
}

#[cfg(test)]
mod tests;
