//! What a panel task's summary says about what the panels leave out: each
//! thing once, however many places said it.
//!
//! An entry's identity is its panel and the name of the thing (`what`: a
//! column, field or part), never its sentence. What the writers recorded is
//! always said, in full; the designer's summary only adds what they did not
//! record, and never of a panel a writer reported on.

use std::collections::BTreeSet;

use polywright_backend::tools::LeftOut;

/// Words that say what kind of thing was left out, never which.
const KINDS: [&str; 9] = [
    "a", "an", "the", "column", "columns", "field", "fields", "part", "parts",
];

/// The name of a thing, as compared: lower case, kinds of thing aside.
fn normal(what: &str) -> String {
    what.to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == ':'))
        .filter(|word| !word.is_empty() && !KINDS.contains(word))
        .collect::<Vec<_>>()
        .join(" ")
}

/// An entry as a line: `panel: what: why`, with what is not given left
/// out. A plain line is as it was said.
fn line(entry: &LeftOut) -> String {
    match entry {
        LeftOut::Plain(text) => text.trim().to_string(),
        LeftOut::Entry { panel, what, why } => {
            let mut parts: Vec<&str> = Vec::new();
            parts.extend(panel.as_deref().map(str::trim).filter(|p| !p.is_empty()));
            parts.push(what.trim());
            parts.extend(Some(why.trim()).filter(|why| !why.is_empty()));
            parts.join(": ")
        }
    }
}

/// Whether a plain line says nothing: blank, or only a label with
/// nothing after its colon.
fn empty(text: &str) -> bool {
    let text = text.trim();
    let stem = text.trim_end_matches(':').trim();
    stem.is_empty() || (text.ends_with(':') && !stem.contains(' '))
}

/// What the panels leave out, each thing once, as lines: what the writers
/// `recorded` (never dropped, never merged with one another), then what
/// the designer's `summary` says that they did not. A summary entry that
/// names a `reported` panel is dropped: that panel's writer looked at its
/// spec and the summary never does, so the writer's record is the
/// authority (live run 6 of 2026-11-11 printed 16 writers' entries a
/// second time, reworded by the summary). Any other summary entry that
/// names a panel is dropped when that panel's thing is already said; one
/// that names none, when the thing is said for any panel; a plain line,
/// only when the same line is said.
pub(super) fn merge(
    recorded: &[LeftOut],
    summary: &[LeftOut],
    reported: &BTreeSet<String>,
) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut said: Vec<(Option<String>, String)> = Vec::new();
    let key = |panel: &Option<String>, what: &str| {
        (
            panel.as_ref().map(|p| p.trim().to_lowercase()),
            normal(what),
        )
    };
    for entry in recorded {
        let text = line(entry);
        if text.is_empty() {
            continue;
        }
        if let LeftOut::Entry { panel, what, .. } = entry {
            said.push(key(panel, what));
        }
        lines.push(text);
    }
    for entry in summary {
        let text = line(entry);
        match entry {
            LeftOut::Plain(plain) if empty(plain) || lines.contains(&text) => {}
            LeftOut::Plain(_) => lines.push(text),
            LeftOut::Entry { what, .. } if what.trim().is_empty() => {}
            LeftOut::Entry { panel, what, .. } => {
                let wanted = key(panel, what);
                if wanted.0.as_ref().is_some_and(|id| reported.contains(id)) {
                    continue;
                }
                let known = said
                    .iter()
                    .any(|have| have.1 == wanted.1 && (wanted.0.is_none() || have.0 == wanted.0));
                if !known {
                    said.push(wanted);
                    lines.push(text);
                }
            }
        }
    }
    lines
}
