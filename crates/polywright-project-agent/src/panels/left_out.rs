//! What a panel task's summary says about what the panels leave out: each
//! thing once, however many places said it.
//!
//! The thing left out (a column, field or part name) is the identity of an
//! entry, not its sentence: the designer's summary restates what the
//! writers recorded in other words.

use std::collections::BTreeSet;

/// Words that say what kind of thing was left out, never which.
const KINDS: [&str; 9] = [
    "a", "an", "the", "column", "columns", "field", "fields", "part", "parts",
];

/// What a note says when it is about something missing, not something to
/// improve.
const MISSING_CUES: [&str; 8] = [
    "missing",
    "unavailable",
    "not included",
    "not shown",
    "left out",
    "lacks",
    "absent",
    "without",
];

/// The words naming a thing in `text`, kinds of thing aside.
fn words(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .map(str::to_lowercase)
        .filter(|word| !word.is_empty() && !KINDS.contains(&word.as_str()))
        .collect()
}

/// The words naming the thing a summary entry may leave out: its text
/// before the first colon and, when that is a single word (a panel id,
/// perhaps), the text after it.
fn heads(entry: &str) -> Vec<BTreeSet<String>> {
    let mut parts = entry.split(':');
    let first = parts.next().unwrap_or_default();
    let mut heads = vec![words(first)];
    if first.split_whitespace().count() <= 1 {
        heads.extend(parts.next().map(words));
    }
    heads
}

/// The words naming the thing a recorded entry (`panel: what: why`) leaves
/// out.
fn recorded_key(entry: &str) -> BTreeSet<String> {
    let rest = entry.split_once(':').map_or(entry, |(_, rest)| rest);
    words(rest.split(':').next().unwrap_or_default())
}

/// Whether the thing `said` names is the thing `key` names.
fn same(key: &BTreeSet<String>, said: &BTreeSet<String>) -> bool {
    !key.is_empty() && !said.is_empty() && (key.is_subset(said) || said.is_subset(key))
}

/// What the panels leave out, each thing once.
#[derive(Debug, Default)]
pub(super) struct Said {
    /// One line per thing.
    pub(super) lines: Vec<String>,
    /// The words naming each thing, as `lines`.
    keys: Vec<BTreeSet<String>>,
}

impl Said {
    /// Add `line` naming `key`, unless something already says it.
    fn add(&mut self, keys: Vec<BTreeSet<String>>, line: &str) {
        let known = |key: &BTreeSet<String>| self.keys.iter().any(|known| same(known, key));
        if !keys.iter().any(known) {
            self.keys.extend(keys);
            self.lines.push(line.trim().to_string());
        }
    }

    /// What the writers recorded (`panel: what: why`) in full, then what
    /// the designer's summary says that names something none of them did.
    pub(super) fn merge(recorded: &[String], summary: &[String]) -> Self {
        let mut said = Self::default();
        for entry in recorded {
            said.add(vec![recorded_key(entry)], entry);
        }
        for entry in summary {
            said.add(heads(entry), entry);
        }
        said
    }

    /// The polish `notes` that are about something present: one that says
    /// something left out is missing is said with what was left out, never
    /// as polish.
    pub(super) fn polish_present(&self, notes: &[String]) -> Vec<String> {
        notes
            .iter()
            .filter(|note| {
                let lower = note.to_lowercase();
                let said = words(&lower);
                let missing = MISSING_CUES.iter().any(|cue| lower.contains(cue));
                let about_left_out = self
                    .keys
                    .iter()
                    .any(|key| !key.is_empty() && key.is_subset(&said));
                !(missing && about_left_out)
            })
            .cloned()
            .collect()
    }
}
