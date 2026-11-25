//! What an asset address (`slot` or `slot#n`) means for an item's parts.
//!
//! One implementation, used by the panel's slice ([`crate::slice`]) and by
//! the worker that loads the files a panel asks for, so the address a view
//! sends and the file the worker opens are always the same file:
//!
//! - `slot#n` is the slot's `n`th part (from 1), whatever its type.
//! - A bare `slot` is the part a view of that slot shows: for a picture,
//!   the sheet the slot's JSON index names, else its first picture; for
//!   any other type, its first part of that type; else the slot's first.
//!
//! A view that shows a part of a type the bare slot does not mean (a sound
//! kept beside a cover picture) sends the part's own `slot#n`
//! ([`crate::slice::SliceItem::address_of_part`]), so what the worker opens
//! never depends on the order of the types.
//!
//! What counts as a JSON index, and how large one may be, is defined here
//! too ([`is_inline_json`]), for both sides.

use crate::slice::{MEDIA, split_slot};

/// The largest JSON part whose content a slice carries, and so the
/// largest an index is read from, in bytes: a tile layout or a small
/// table, not a data dump.
pub const MAX_INLINE_JSON: u64 = 256 * 1024;

/// Whether a part of media type `mime` and `size` bytes is JSON whose
/// content is read (a sprite's index among it): `application/json` or a
/// `+json` type, in any case, of at most [`MAX_INLINE_JSON`] bytes.
pub fn is_inline_json(mime: &str, size: u64) -> bool {
    let mime = mime.to_ascii_lowercase();
    (mime == "application/json" || mime.ends_with("+json")) && size <= MAX_INLINE_JSON
}

/// The most of a text part's content a slice carries, from its start, in
/// bytes ([`crate::slice::SlicePart::head`]): enough for its first lines.
pub const TEXT_HEAD: usize = 8 * 1024;

/// How long each page of a paged document (a PDF) lasts when the document
/// is read as a timeline, in milliseconds: its length then says how many
/// pages it has, and its frame at `n * PAGE_MS` is its page `n`, the
/// first being 0. A whole second, so every page falls on a step of any
/// playhead. What reads a video's length and frames reads a document's
/// pages the same way.
pub const PAGE_MS: u64 = 1_000;

/// The media types of the files read as tables: comma-separated and
/// tab-separated values.
pub const TABLE_TYPES: [&str; 2] = ["text/csv", "text/tab-separated-values"];

/// The most of a table file's content a slice carries, from its start,
/// in bytes: enough for a few thousand rows, as much as a JSON part
/// whose content is read ([`MAX_INLINE_JSON`]).
pub const TABLE_HEAD: usize = 256 * 1024;

/// Whether a part of media type `mime` is a file read as a table (one of
/// [`TABLE_TYPES`], in any case, whatever parameters follow it).
pub fn is_table(mime: &str) -> bool {
    let essence = mime.split(';').next().unwrap_or_default().trim();
    TABLE_TYPES
        .iter()
        .any(|known| essence.eq_ignore_ascii_case(known))
}

/// How much of a text part of media type `mime` a slice carries, from its
/// start, in bytes: [`TABLE_HEAD`] of a table file, whose rows a view
/// shows, [`TEXT_HEAD`] of any other.
pub fn head_limit(mime: &str) -> usize {
    match is_table(mime) {
        true => TABLE_HEAD,
        false => TEXT_HEAD,
    }
}

/// Whether a part of media type `mime` is text whose start a slice
/// carries: `text/*`, or JSON, YAML, TOML or CSV by its subtype, in any
/// case.
pub fn is_text(mime: &str) -> bool {
    let mime = mime.to_ascii_lowercase();
    let essence = mime.split(';').next().unwrap_or_default().trim();
    let Some((family, subtype)) = essence.split_once('/') else {
        return false;
    };
    let format = subtype.rsplit(['+', '-', '.']).next().unwrap_or_default();
    family == "text" || matches!(format, "json" | "yaml" | "toml" | "csv")
}

/// What is known of one part of an item, in the item's part order: enough
/// to place an address without caring where the parts came from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Facts<'a> {
    /// The part's slot.
    pub slot: &'a str,
    /// Its media type, when known.
    pub mime: Option<&'a str>,
    /// Its file's name, without its folder, when it has a file.
    pub file: Option<&'a str>,
    /// For a JSON index, the file name of the sheet it names.
    pub sheet: Option<&'a str>,
}

/// An item's parts, as many as there are and what is known of each, asked
/// for as it is needed (nothing is built per call).
#[derive(Clone, Copy)]
pub struct Parts<F> {
    /// How many there are.
    len: usize,
    /// What is known of the part at a place.
    at: F,
}

impl<'a, F: Fn(usize) -> Facts<'a>> Parts<F> {
    /// `len` parts, each known by `at`.
    pub fn new(len: usize, at: F) -> Self {
        Self { len, at }
    }

    /// The places of the parts in `slot`, in order.
    fn in_slot<'s>(&'s self, slot: &'s str) -> impl Iterator<Item = usize> + 's {
        (0..self.len).filter(move |at| (self.at)(*at).slot == slot)
    }
}

/// Where among `parts` the file `address` names is, for a view that shows
/// files of a type starting with `mime`: see the module's rules. `None`
/// when the slot has no part (or no `n`th one).
pub fn place<'a, F: Fn(usize) -> Facts<'a>>(
    parts: &Parts<F>,
    address: &str,
    mime: &str,
) -> Option<usize> {
    typed(parts, address, mime).or_else(|| first(parts, address))
}

/// Where the part a media view of `address` shows is: its picture (as
/// [`place`] finds it), sound, video or model, else the slot's first.
pub fn media_place<'a, F: Fn(usize) -> Facts<'a>>(
    parts: &Parts<F>,
    address: &str,
) -> Option<usize> {
    MEDIA
        .iter()
        .find_map(|mime| typed(parts, address, mime))
        .or_else(|| first(parts, address))
}

/// Where the part the slot of `address` alone names by place is: its
/// first part, or for `slot#n` its `n`th; whatever the types.
pub fn first<'a, F: Fn(usize) -> Facts<'a>>(parts: &Parts<F>, address: &str) -> Option<usize> {
    let (slot, place) = split_slot(address);
    parts.in_slot(slot).nth(place.unwrap_or(1) - 1)
}

/// Where the sprite sheet of `slot` is: the part of the slot its JSON
/// index (a part whose read value names a `sheet`) names by file name.
pub fn sheet_place<'a, F: Fn(usize) -> Facts<'a>>(parts: &Parts<F>, slot: &str) -> Option<usize> {
    let sheet = parts.in_slot(slot).find_map(|at| (parts.at)(at).sheet)?;
    parts
        .in_slot(slot)
        .find(|at| (parts.at)(*at).file == Some(sheet))
}

/// Where the part of `address` of a type starting with `mime` is: for a
/// picture, the sheet the slot's index names when it is a part of the
/// slot, else the slot's first of that type; for `slot#n`, the `n`th part.
fn typed<'a, F: Fn(usize) -> Facts<'a>>(
    parts: &Parts<F>,
    address: &str,
    mime: &str,
) -> Option<usize> {
    let (slot, place) = split_slot(address);
    if place.is_some() {
        return first(parts, address);
    }
    let named = mime
        .starts_with("image/")
        .then(|| sheet_place(parts, slot))
        .flatten();
    named.or_else(|| {
        parts.in_slot(slot).find(|at| {
            (parts.at)(*at)
                .mime
                .is_some_and(|have| have.starts_with(mime))
        })
    })
}

#[cfg(test)]
mod tests;
