//! What a panel task's summary says about what the panels leave out: each
//! thing once, however many places said it.
//!
//! An entry's identity is its panel and the name of the thing (`what`: a
//! column, field or part), never its sentence. What the writers recorded is
//! always said, in full; the designer's summary only adds what they did not
//! record, and never of a panel a writer recorded anything for.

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

/// The panel a writer's record names, by id: an entry's `panel`, or the id
/// a plain line starts with, as the desk keeps it (`<id>: <line>`).
fn recorded_panel(entry: &LeftOut) -> Option<String> {
    let id = match entry {
        LeftOut::Entry { panel, .. } => panel.as_deref()?,
        LeftOut::Plain(text) => text.trim().split_once(": ")?.0,
    };
    let id = id.trim().to_lowercase();
    polywright_core::panel::valid_panel_id(&id).then_some(id)
}

/// The id of the panel a summary entry names as `panel`: the id itself,
/// or the id of the panel whose title in `titles` (`(id, title)`) folds
/// ([`normal`]) to the same words.
fn panel_id(panel: &str, titles: &[(&str, &str)]) -> String {
    let named = normal(panel);
    titles
        .iter()
        .find(|(_, title)| !named.is_empty() && normal(title) == named)
        .map_or_else(|| panel.trim().to_lowercase(), |(id, _)| id.to_string())
}

/// What the panels leave out, each thing once, as lines: what the writers
/// `recorded` (never dropped, never merged with one another), then what
/// the designer's `summary` says that they did not.
///
/// A summary entry that names a panel the writers recorded anything for,
/// by its id or by its title in `titles` (`(id, title)`), is not said:
/// that writer's records are the authority for its panel, and the summary
/// only rewords them (live run 6 of 2026-11-11 printed 16 of its writers'
/// 19 entries a second time). A summary entry naming a panel with no
/// record can restate nothing, so it is said, as is one naming no panel,
/// unless the same thing is already said: for that panel, or for any
/// panel when it names none. A plain line is dropped only when the same
/// line is said.
pub(super) fn merge(
    recorded: &[LeftOut],
    summary: &[LeftOut],
    titles: &[(&str, &str)],
) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut said: Vec<(Option<String>, String)> = Vec::new();
    let key = |panel: &Option<String>, what: &str| {
        (
            panel.as_ref().map(|p| p.trim().to_lowercase()),
            normal(what),
        )
    };
    let with_records: BTreeSet<String> = recorded.iter().filter_map(recorded_panel).collect();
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
                let id = panel.as_deref().map(|panel| panel_id(panel, titles));
                if let Some(id) = id.filter(|id| with_records.contains(id)) {
                    let thing = what.trim();
                    tracing::debug!(
                        panel = %id,
                        what = %thing,
                        "a summary's left-out entry is not said: the panel's writer recorded \
                         what it leaves out"
                    );
                    continue;
                }
                let wanted = key(panel, what);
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
