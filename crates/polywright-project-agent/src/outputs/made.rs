//! A part kept because it holds to its contract, held to what its spec
//! asks of one an agent made now ([`files::review_made`]).
//!
//! A contract says what every reader of a file needs. A map can hold to
//! all of it and still be a floor and four markers (the live runs of
//! 2026-11-19 and 2026-11-24): how full it is, whether every kind of
//! thing is placed, and whether each stands where its kind does are asked
//! only of a map an agent laid out, by the values its spec gives (`fill`,
//! an entity's `placed`).
//!
//! The file is kept either way: it reads and draws, and the user sees what
//! was made. What it lacks is a [`Finding`] like any other, so it goes back
//! to the part's agent through the same repair loop ([`crate::mend`]),
//! told the numbers, and ends, when it can't be put right, in the same
//! report to whoever asked, which names the item's field that sets the
//! value.
//!
//! A picture is held the same way to being a picture of its own: one that
//! came back as a piece like it the task was handed, again, is kept and
//! found ([`super::alike`]).

use leviath_core::mime::sha256_hex;
use panel_spec::contract::FileFacts;
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::contracts::files;

use super::Landing;
use crate::mend::Finding;

/// What `facts`, the file `bytes` kept as `record`'s part `slot` (the item
/// `key`), lacks of what its spec asks of a part made now: a finding for
/// its agent to put right, `None` when it lacks nothing. What is found,
/// and what is only said of the file, is noted on `landing`.
pub(super) fn review(
    landing: &Landing<'_>,
    record: &ItemRecord,
    (key, slot): (&ItemKey, &str),
    (facts, bytes): (&FileFacts, &[u8]),
) -> Option<Finding> {
    let load = |key: &ItemKey| landing.load(key).ok().flatten();
    let made = files::review_made(&landing.catalog, record, slot, facts, &load);
    let named = format!("{key}'s {slot}");
    let mut said = landing.said.borrow_mut();
    said.extend(made.notes.iter().map(|note| format!("{named}: {note}")));
    // A picture is held to being one of its own, not a sibling the task
    // was handed again.
    let lacks = match made.lacks.is_empty() {
        true => super::alike::copies(landing, (key, slot), bytes),
        false => made.lacks,
    };
    if lacks.is_empty() {
        return None;
    }
    said.push(format!(
        "{named} was kept, and goes back to its agent for what it lacks:\n{}",
        crate::data_parts::said(&named, &lacks)
    ));
    Some(Finding {
        item: key.clone(),
        slot: slot.to_owned(),
        errors: lacks,
        file: None,
        sha256: Some(sha256_hex(bytes)),
    })
}
