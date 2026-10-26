//! One file, three versions: what landing does with it, how a conflict
//! carries its versions, and how a change reads as a diff.
//!
//! Everything here is pure: the lander reads the files and writes the
//! result, and the service uses the same functions to bring in round 4's
//! tasks and to settle conflicts.

use polywright_core::landing::Conflict;
use sha2::{Digest, Sha256};

mod items;

/// How far into a file a NUL byte marks it as binary, as git looks.
const BINARY_SNIFF: usize = 8000;

/// What a three-way look at one file decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing to write: the project has it already, or the other side
    /// changed nothing.
    Unchanged,
    /// Only the other side changed it: write its version, or remove the
    /// file for `None`.
    Take(Option<Vec<u8>>),
    /// Both changed it, and the changes merged into this.
    Merged(Vec<u8>),
    /// Both changed it in ways that do not merge.
    Conflict {
        /// A line merge with conflict markers, when all three are text and
        /// none was removed.
        marked: Option<String>,
        /// Whether any version is binary.
        binary: bool,
    },
}

/// Decide what happens to a file that `base` held, the project holds as
/// `ours` and the other side (a task, or an undo) leaves as `theirs`; `None`
/// is a file that is not there.
///
/// Only one side changed it: that side wins. Both made the same change:
/// nothing to do. Both changed a text file: a line merge, with the base
/// taken as empty for a file both added. Anything else, a binary file or
/// a removal against an edit, is a conflict.
pub fn reconcile(base: Option<&[u8]>, ours: Option<&[u8]>, theirs: Option<&[u8]>) -> Outcome {
    if ours == theirs || base == theirs {
        return Outcome::Unchanged;
    }
    if ours == base {
        return Outcome::Take(theirs.map(<[u8]>::to_vec));
    }
    let binary = [base, ours, theirs].into_iter().flatten().any(is_binary);
    let texts = (
        base.map_or(Some(""), text),
        ours.and_then(text),
        theirs.and_then(text),
    );
    match texts {
        (Some(base), Some(ours), Some(theirs)) if !binary => match diffy::merge(base, ours, theirs)
        {
            Ok(merged) => Outcome::Merged(merged.into_bytes()),
            Err(marked) => Outcome::Conflict {
                marked: Some(marked),
                binary: false,
            },
        },
        _ => Outcome::Conflict {
            marked: None,
            binary,
        },
    }
}

/// [`reconcile`] for the file at `path`: an item's record that both sides
/// changed is merged by what it holds (its slots, links and fields) when
/// that merges, whatever a line merge made of it.
pub fn reconcile_at(
    path: &str,
    base: Option<&[u8]>,
    ours: Option<&[u8]>,
    theirs: Option<&[u8]>,
) -> Outcome {
    let outcome = reconcile(base, ours, theirs);
    let both = matches!(outcome, Outcome::Merged(_) | Outcome::Conflict { .. });
    match (ours, theirs) {
        (Some(ours), Some(theirs)) if both && items::is_record(path) => {
            items::merged(base, ours, theirs).map_or(outcome, Outcome::Merged)
        }
        _ => outcome,
    }
}

/// Whether `bytes` is binary: a NUL byte near its start, or not UTF-8.
pub fn is_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(BINARY_SNIFF).any(|byte| *byte == 0) || std::str::from_utf8(bytes).is_err()
}

/// `bytes` as text, when they are not binary.
fn text(bytes: &[u8]) -> Option<&str> {
    match is_binary(bytes) {
        true => None,
        false => std::str::from_utf8(bytes).ok(),
    }
}

/// The [`Conflict`] for `path`, with each version as text, or for a binary
/// file as its bytes in base64 (see [`version_bytes`]).
pub fn conflict(
    path: &str,
    base: Option<&[u8]>,
    ours: Option<&[u8]>,
    theirs: Option<&[u8]>,
    marked: Option<String>,
    binary: bool,
) -> Conflict {
    let version = |bytes: Option<&[u8]>| bytes.map(|bytes| version_text(bytes, binary));
    Conflict {
        path: path.to_string(),
        base: version(base),
        ours: version(ours),
        theirs: version(theirs),
        marked,
        binary,
    }
}

/// A version of a file as a [`Conflict`] carries it: its text, or for a
/// binary file its bytes in base64.
pub fn version_text(bytes: &[u8], binary: bool) -> String {
    match binary {
        true => encode(bytes),
        false => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// The bytes of a version a [`Conflict`] carries as `text`: the text
/// itself, or for a binary file the bytes its base64 stands for (the text's
/// own bytes, should it not be base64). `None` stays `None`: no file.
pub fn version_bytes(text: Option<&str>, binary: bool) -> Option<Vec<u8>> {
    text.map(|text| match binary {
        true => decode(text).unwrap_or_else(|| text.as_bytes().to_vec()),
        false => text.as_bytes().to_vec(),
    })
}

/// Whether `text` still has a line merge's conflict markers in it.
pub fn has_markers(text: &str) -> bool {
    let starts = |marker: &str| text.lines().any(|line| line.starts_with(marker));
    starts("<<<<<<<") && starts(">>>>>>>")
}

/// A short, stable fingerprint of `bytes`: SHA-256, in hex.
pub fn fingerprint(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The change from `before` to `after` of the file `path` as a unified
/// diff, the way `git diff` writes one: a `diff --git` line, `new file` or
/// `deleted file` when it was, `---` and `+++`, then the hunks. A binary
/// file says only that it differs.
pub fn unified(path: &str, before: Option<&[u8]>, after: Option<&[u8]>) -> String {
    let mut diff = format!("diff --git a/{path} b/{path}\n");
    match (before, after) {
        (None, _) => diff.push_str("new file mode 100644\n"),
        (_, None) => diff.push_str("deleted file mode 100644\n"),
        _ => {}
    }
    let old = before.map_or("/dev/null".to_string(), |_| format!("a/{path}"));
    let new = after.map_or("/dev/null".to_string(), |_| format!("b/{path}"));
    let texts = (before.map_or(Some(""), text), after.map_or(Some(""), text));
    match texts {
        (Some(before), Some(after)) => {
            let patch = diffy::DiffOptions::new()
                .set_original_filename(old)
                .set_modified_filename(new)
                .create_patch(before, after);
            diff.push_str(&patch.to_string());
        }
        _ => diff.push_str(&format!("Binary files {old} and {new} differ\n")),
    }
    diff
}

/// The standard base64 alphabet.
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// `bytes` in standard base64, padded.
pub fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let word = chunk.iter().enumerate().fold(0u32, |word, (at, byte)| {
            word | u32::from(*byte) << (16 - 8 * at)
        });
        for at in 0..4 {
            let sextet = (word >> (18 - 6 * at)) & 0x3f;
            match at <= chunk.len() {
                true => out.push(char::from(ALPHABET[sextet as usize])),
                false => out.push('='),
            }
        }
    }
    out
}

/// The bytes standard, padded base64 `text` stands for, or `None` when it
/// is not that.
pub fn decode(text: &str) -> Option<Vec<u8>> {
    let text = text.trim().as_bytes();
    if !text.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    for chunk in text.chunks(4) {
        let padding = chunk.iter().rev().take_while(|byte| **byte == b'=').count();
        let mut word = 0u32;
        for (at, byte) in chunk.iter().enumerate() {
            let value = match ALPHABET.iter().position(|letter| letter == byte) {
                Some(value) => value as u32,
                None if *byte == b'=' && at >= 4 - padding && padding <= 2 => 0,
                None => return None,
            };
            word |= value << (18 - 6 * at);
        }
        let bytes = [(word >> 16) as u8, (word >> 8) as u8, word as u8];
        out.extend_from_slice(&bytes[..3 - padding]);
    }
    Some(out)
}

#[cfg(test)]
mod tests;
