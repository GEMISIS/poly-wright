//! What a route says: its question, its report, and the kinds in words.

use polywright_backend::tools::ProposedKind;
use polywright_core::QuestionId;
use polywright_core::conversation::{Question, QuestionOption};
use polywright_core::decision::{DecisionCategory, Door, Impact};

use super::{ADD_THEM, NOT_NOW, Route};
use crate::panels::join;

/// The report on `route`, stopped for `why`.
pub(crate) fn report_text(route: &Route, why: &str) -> String {
    let tried: Vec<String> = route.tried.iter().map(|line| format!("- {line}")).collect();
    format!(
        "The panel \"{}\" wasn't made: {why}. Nothing more runs for it on its own.\n\nAsked: \
         {}\n\nTried, once:\n{}\n\nTo go on, change the request, or say which kinds the project \
         should keep, and ask again.",
        route.args.title,
        route.args.task.trim(),
        tried.join("\n")
    )
}

/// A kind id as compared loosely: lower-cased, without `_`, `-` or
/// spaces, and without a plural's ending (`Tile-Sets` and `tileset`,
/// `enemies` and `enemy`).
pub(crate) fn loose(id: &str) -> String {
    let flat: String = id
        .to_lowercase()
        .chars()
        .filter(|c| !matches!(c, '_' | '-' | ' '))
        .collect();
    if let Some(stem) = flat.strip_suffix("ies") {
        return format!("{stem}y");
    }
    match flat.strip_suffix('s') {
        Some(stem) if !stem.is_empty() => stem.to_string(),
        _ => flat,
    }
}

/// Each of the kinds `missing` with the designed kind of `ids` it is: the
/// same id, else the first loosely the same ([`loose`]); and those with
/// none.
pub(crate) fn matched(missing: &[String], ids: &[&str]) -> (Vec<(String, String)>, Vec<String>) {
    let mut pairs = Vec::new();
    let mut lacking = Vec::new();
    for asked in missing {
        let exact = ids.iter().find(|id| **id == asked.as_str());
        let near = exact.or_else(|| ids.iter().find(|id| loose(id) == loose(asked)));
        match near {
            Some(id) => pairs.push((asked.clone(), (*id).to_string())),
            None => lacking.push(asked.clone()),
        }
    }
    (pairs, lacking)
}

/// The question that asks to add `kinds` for the panel `title`, saying
/// of each `renamed` (asked for, designed) that the model designer named
/// it otherwise.
pub(crate) fn kinds_question(
    title: &str,
    kinds: &[ProposedKind],
    renamed: &[(String, String)],
) -> Question {
    let these = if kinds.len() == 1 {
        "this kind"
    } else {
        "these kinds"
    };
    let lines: Vec<String> = kinds.iter().map(kind_line).collect();
    let names: Vec<String> = renamed
        .iter()
        .map(|(asked, made)| {
            format!(
                "\n\nNamed differently: the panel asked for the kind {asked}, and the model \
                 designer proposes it as {made}."
            )
        })
        .collect();
    Question {
        id: QuestionId::generate(),
        prompt: format!(
            "Add {these} to the project, so the panel designer can make \"{title}\"?\n\n{}{}",
            lines.join("\n"),
            names.concat()
        ),
        options: vec![
            QuestionOption {
                label: ADD_THEM.to_string(),
                description: "Save them with the project's kinds, then run the panel designer \
                              again on your request."
                    .to_string(),
            },
            QuestionOption {
                label: NOT_NOW.to_string(),
                description: "Don't add them: the panel request stops here, with a report of \
                              what was tried."
                    .to_string(),
            },
        ],
        recommended: Some(0),
        allow_free_text: false,
        long_answer: false,
        door: Door::OneWay,
        category: DecisionCategory::Data,
        impact: Impact::High,
    }
}

/// `kind` in a line: its name, id and description, then its fields, its
/// parts with their contracts, and its links.
pub(crate) fn kind_line(kind: &ProposedKind) -> String {
    let mut line = format!("- {} ({})", kind.name, kind.id);
    let description = kind.description.trim();
    if !description.is_empty() {
        line.push_str(&format!(": {description}"));
    }
    let fields: Vec<&str> = kind
        .fields
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    let parts: Vec<String> = kind
        .parts
        .iter()
        .map(|part| match part.contract.trim() {
            "" => part.name.clone(),
            contract => format!("{} ({contract})", part.name),
        })
        .collect();
    let links: Vec<String> = kind
        .refs
        .iter()
        .map(|link| format!("{} to {}", link.name, link.kind))
        .collect();
    for (what, listed) in [("fields", fields.join(", ")), ("parts", parts.join(", "))] {
        if !listed.is_empty() {
            line.push_str(&format!("; {what}: {listed}"));
        }
    }
    if !links.is_empty() {
        line.push_str(&format!("; links: {}", links.join(", ")));
    }
    line
}

/// The kinds `missing` in a phrase: "level kind", "level and tileset
/// kinds".
pub(crate) fn kinds_words(missing: &[String]) -> String {
    let kinds: Vec<&str> = missing.iter().map(String::as_str).collect();
    let what = if kinds.len() == 1 { "kind" } else { "kinds" };
    format!("{} {what}", join(&kinds))
}

/// `kinds` by name, in a phrase: "the Level kind", "the Level and Tile
/// set kinds", or "no kind".
pub(crate) fn kind_names(kinds: &[ProposedKind]) -> String {
    let names: Vec<&str> = kinds.iter().map(|kind| kind.name.as_str()).collect();
    match names.as_slice() {
        [] => "no kind".to_string(),
        [one] => format!("the {one} kind"),
        names => format!("the {} kinds", join(names)),
    }
}

/// A name for the kind `id`: its first letter capitalised, its dashes and
/// underscores spaces.
pub(crate) fn named(id: &str) -> String {
    let words = id.replace(['-', '_'], " ");
    let mut chars = words.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}
