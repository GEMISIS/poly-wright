//! A dispatch refused for its item: a part whose spec the item hasn't
//! completed, or an item not saved yet, in words that say what to do,
//! which field to fill and where, or to save the item first ([`words`]).
//!
//! A part's spec is the contract's defaults under the kind's values under
//! the item's own fields ([`polywright_core::kind::contracts`]). Live run
//! 2026-11-10: Draw sheet on a tile set with no tiles came back as a raw
//! `MutationNotPermitted` naming `/tiles`; a gap is now an
//! [`Unplanned::Gap`], said as [`Refused`] with the fields to fill. An
//! agent saved in the old format once had such a gap planned first by a
//! run of its own; those agents no longer run ([`crate::agent_convert`]).

use std::fmt;

use panel_spec::contract::{self, ContractError};
use polywright_core::item::ItemKey;
use polywright_core::kind::KindCatalog;

pub(crate) mod words;

/// What a dispatch whose part's spec isn't complete is told, in an
/// agent's words: each problem, and that the spec is the item's fields to
/// fill. It begins with [`INCOMPLETE`].
pub(crate) fn spec_problem(slot: &str, errors: &[ContractError]) -> String {
    format!(
        "the {slot} {INCOMPLETE}, so it can't be made: fill the item's spec fields first.\n{}",
        contract::lines(errors)
    )
}

/// What every [`spec_problem`] says after the slot's name.
pub(crate) const INCOMPLETE: &str = "part's spec isn't complete";

/// A part whose spec the item hasn't completed: the item, the slot and
/// every problem the contract found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SpecGap {
    /// The item.
    pub(crate) item: ItemKey,
    /// The part's slot.
    pub(crate) slot: String,
    /// Every problem, with its pointer into the spec.
    pub(crate) errors: Vec<ContractError>,
}

/// Why a dispatch's item plan couldn't be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Unplanned {
    /// A part it fills has a spec its item hasn't completed.
    Gap(SpecGap),
    /// Anything else, in words.
    Said(String),
}

impl Unplanned {
    /// The gap in `item`'s `slot`, `errors` its problems.
    pub(crate) fn gap(item: &ItemKey, slot: &str, errors: Vec<ContractError>) -> Self {
        Self::Gap(SpecGap {
            item: item.clone(),
            slot: slot.to_owned(),
            errors,
        })
    }

    /// [`Unplanned::gap`] when the dispatch aims at an item; aimed at
    /// none of `kind`, there is no item to plan for or fill, and it is said
    /// as that on `catalog`'s kinds ([`words::unaimed`]).
    pub(crate) fn gap_of(
        catalog: &KindCatalog,
        (kind, item): (&str, Option<&ItemKey>),
        slot: &str,
        errors: Vec<ContractError>,
    ) -> Self {
        match item {
            Some(item) => Self::gap(item, slot, errors),
            None => Self::Said(words::unaimed(catalog, kind, slot, &errors)),
        }
    }
}

impl From<String> for Unplanned {
    fn from(text: String) -> Self {
        Self::Said(text)
    }
}

/// Why a dispatch didn't start, in words, for a panel to say
/// ([`Service::press_refusal`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Refused {
    /// The refusal: a sentence, its detail behind Details.
    pub(crate) said: String,
}

impl From<String> for Refused {
    fn from(said: String) -> Self {
        Self { said }
    }
}

impl From<Refused> for String {
    fn from(refused: Refused) -> Self {
        refused.said
    }
}

impl fmt::Display for Unplanned {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gap(gap) => f.write_str(&spec_problem(&gap.slot, &gap.errors)),
            Self::Said(text) => f.write_str(text),
        }
    }
}

#[cfg(test)]
mod tests;
