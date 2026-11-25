//! What a model is told before it arranges a panel or chooses a piece's
//! component: each text made here from the described components
//! ([`super::described`]) and the project ([`ArrangeModel`]), so nothing a
//! model reads is written twice and a description changed in one place
//! changes everywhere it is read.
//!
//! Nothing here calls a model, starts an agent or reads a store. The panel
//! builder's blueprint and the decision call are built on these functions;
//! each says which region or question it is the text of.
//!
//! The panel builder's regions, in the order they are sent:
//!
//! | Region | Text |
//! |---|---|
//! | `format` | [`format_text`] |
//! | `components` | [`super::components_text`] of [`super::BUILDER_GROUPS`] |
//! | `kinds` | [`kinds_text`] |
//! | `agents` | [`agents_text`] |
//! | `panels` | [`panels_text`] |
//! | `current` | [`current_text`] |
//! | `problems` | [`problems_text`] |
//!
//! The decision model's question about one piece is [`decision_text`].
//!
//! Every text is pinned by a snapshot (`context/snapshots/`), printed for
//! two sample projects, so a change to any description shows as a change
//! to a snapshot. `UPDATE_SNAPSHOTS=1 cargo test -p panel-spec context`
//! rewrites them.

use std::fmt::Write as _;

use serde_json::Value;

use super::described::{self, Group};
use super::{
    Area, ArrangeKind, ArrangeModel, ArrangeProblem, Arrangement, LAYOUTS, NESTING, item_ways,
    list_ways,
};
use crate::piece::{DataType, Piece, Shown};
use crate::yaml;

/// The first example of [`format_text`]: a list beside its item.
pub const EXAMPLE_BESIDE: &str = "\
id: notes
title: Notes
layout: columns
areas:
  - list: note
    as: table
    show: [title, status]
  - item: note
    show: [title, status, body]
";

/// The second example of [`format_text`]: a list of another kind's picked
/// item.
pub const EXAMPLE_OF: &str = "\
id: folders
title: Folders
layout: columns
areas:
  - list: folder
  - layout: rows
    areas:
      - list: note
        of: folder
        show: [title, status]
      - item: note
      - history
";

/// The panel builder's `format` region: the whole arrangement language,
/// with two examples. It is the same for every project, so it is sent
/// before anything of the project's.
///
/// Its words (the layouts, the ways a list and an item are shown, how deep
/// areas nest) are read from what compiling takes, and both examples
/// compile.
pub fn format_text() -> String {
    let project = described::grouped(Group::Project);
    let words: Vec<&str> = project.iter().map(|info| info.id).collect();
    format!(
        "A panel is: id, title, description (optional), layout, areas.\n\
         id: lowercase letters, digits and dashes. title: what its tab says.\n\
         layout: {layouts}. How the areas share the panel.\n\
         areas: what the panel shows, in order. An area is exactly one of:\n\
         \x20 list: <kind>      Many items of the kind.\n\
         \x20                   as: {lists}. Left out: gallery when the kind has an image file \
         piece, else table.\n\
         \x20                   show: [<piece>, ...]. What the way reads of them, see `components`.\n\
         \x20                   of: <kind>. Only the items linked with the picked item of that \
         kind: the ones that link to it, or else the ones it links to. A new one is linked the \
         same way.\n\
         \x20                   via: <piece>. With `of`, the link piece that joins the two \
         kinds, when there is more than one.\n\
         \x20                   by: <piece>. With `as: board`, the choice piece whose values \
         are its columns. Left out: the kind's only choice piece.\n\
         \x20                   x: <piece>, y: [<piece>, ...], kind: {charts}. With `as: \
         chart`, the piece along the x axis, the number pieces plotted and how. Left out: \
         what names the items, the kind's first number piece, {chart}.\n\
         \x20 item: <kind>      The picked item of the kind.\n\
         \x20                   show: [<piece>, ...]. The pieces shown, in order. Left out: all \
         of them.\n\
         \x20                   as: {items}. Left out: {first}.\n\
         \x20 action: <id>      A button above the panel for an agent or a command, by its id.\n\
         \x20 {words}\n\
         \x20                   The project itself, see `components`.\n\
         \x20 layout + areas    Areas inside this one, laid out its own way. Areas nest at most \
         {NESTING} levels down.\n\
         title: on any area, what its tab says under a tabs layout.\n\
         Picking an item in a list shows it in every item area of that kind, and keeps every \
         list `of` that kind to the items linked with it.\n\
         Every piece is drawn by the component its kind chose for it (see `kinds`); an \
         arrangement only says which pieces are shown and where.\n\
         \n\
         Example, a list beside its item:\n\
         {EXAMPLE_BESIDE}\n\
         Example, a list of another kind's picked item:\n\
         {EXAMPLE_OF}",
        layouts = LAYOUTS.join(" | "),
        lists = list_ways().join(" | "),
        charts = super::CHART_KINDS.join(" | "),
        chart = super::CHART_KINDS[0],
        items = item_ways().join(" | "),
        first = item_ways().first().copied().unwrap_or_default(),
        words = words.join(" | "),
    )
    .trim_end()
    .to_owned()
}

/// The component `piece` is shown by, with its options: the one it chose,
/// when that can show its data, else the one its data gets by default.
pub fn shown_by(piece: &Piece) -> Shown {
    let chosen = piece.shown.as_ref();
    let fitting = chosen.filter(|shown| described::check(&piece.data, shown).is_ok());
    fitting.cloned().unwrap_or_else(|| {
        let first = described::candidates(&piece.data).into_iter().next();
        Shown {
            component: first.map(|info| info.id).unwrap_or_default().to_owned(),
            options: serde_json::Map::new(),
        }
    })
}

/// `values` in brackets after a space, or nothing when there are none.
fn bracketed(values: &[String]) -> String {
    match values.is_empty() {
        true => String::new(),
        false => format!(" ({})", values.join(", ")),
    }
}

/// What `data` is, as a model reads it: its shape, with a choice's values,
/// the kind a link points at and the contract a file is held to.
fn said(data: &DataType) -> String {
    let shape = data.said();
    match data {
        DataType::Choice { values } | DataType::Tags { values } => {
            format!("{shape}{}", bracketed(values))
        }
        DataType::Link { kind, .. } => {
            let to = kind.as_deref().unwrap_or("any kind");
            format!("{shape} to {to}")
        }
        DataType::File {
            contract: Some(contract),
            ..
        } => format!("{shape} held to {contract}"),
        _ => shape,
    }
}

/// `text` as a sentence: with a full stop when it ends in none.
fn sentence(text: &str) -> String {
    let text = text.trim();
    match text.ends_with(['.', '!', '?']) {
        true => text.to_owned(),
        false => format!("{text}."),
    }
}

/// `id` and what is said of it: `id. Said.`, or `id.` when nothing is.
fn named(id: &str, about: &str) -> String {
    match about.trim().is_empty() {
        true => format!("{id}."),
        false => format!("{id}. {}", sentence(about)),
    }
}

/// One piece of `kind` on a line: its name, what it holds, the component
/// that shows it with its options, what it is, and who makes it.
fn piece_line(kind: &ArrangeKind, piece: &Piece, model: &ArrangeModel) -> String {
    let shown = shown_by(piece);
    let options: Vec<String> = shown
        .options
        .iter()
        .map(|(name, value)| match value {
            Value::String(text) => format!("{name}: {text}"),
            other => format!("{name}: {other}"),
        })
        .collect();
    let mut line = format!(
        "  {}: {} -> {}{}",
        piece.name,
        said(&piece.data),
        shown.component,
        bracketed(&options)
    );
    let makers: Vec<&str> = model
        .agents
        .iter()
        .filter(|agent| {
            let makes = |(of, made): &(String, String)| *of == kind.id && *made == piece.name;
            agent.makes.iter().any(makes)
        })
        .map(|agent| agent.id.as_str())
        .collect();
    let mut more = Vec::new();
    if !piece.description.trim().is_empty() {
        more.push(sentence(&piece.description));
    }
    if !makers.is_empty() {
        more.push(format!("Made by {}.", makers.join(", ")));
    }
    if !more.is_empty() {
        let _ = write!(line, ". {}", more.join(" "));
    }
    line
}

/// The panel builder's `kinds` region: each kind of `model` with how many
/// items it has (when they were counted, [`ArrangeKind::items`]) and what
/// it is, then a line for each piece: its name, what it holds, the
/// component that shows it ([`shown_by`]) with its options, what it is,
/// and the agents that make it.
pub fn kinds_text(model: &ArrangeModel) -> String {
    let mut text = String::new();
    for kind in &model.kinds {
        let count = match kind.items {
            Some(1) => " (1 item)".to_owned(),
            Some(count) => format!(" ({count} items)"),
            None => String::new(),
        };
        let about = match kind.description.trim().is_empty() {
            true => String::new(),
            false => format!(": {}", sentence(&kind.description)),
        };
        let _ = writeln!(text, "{}{count}{about}", kind.id);
        for piece in &kind.pieces {
            let _ = writeln!(text, "{}", piece_line(kind, piece, model));
        }
        if kind.pieces.is_empty() {
            let _ = writeln!(text, "  (no pieces)");
        }
    }
    match text.is_empty() {
        true => "(no kinds yet)".to_owned(),
        false => text.trim_end().to_owned(),
    }
}

/// The panel builder's `agents` region: a line for each agent of `model`
/// with the pieces it makes and what it reads to make them, then a line
/// for each command. An `action` area names one of these ids.
pub fn agents_text(model: &ArrangeModel) -> String {
    let mut text = String::new();
    for agent in &model.agents {
        let makes: Vec<String> = agent
            .makes
            .iter()
            .map(|(kind, piece)| format!("{kind}.{piece}"))
            .collect();
        let reads: Vec<String> = agent
            .reads
            .iter()
            .map(|(kind, piece)| match piece {
                Some(piece) => format!("{kind}.{piece}"),
                None => kind.clone(),
            })
            .collect();
        let does = match (makes.is_empty(), reads.is_empty()) {
            (false, false) => format!("makes {} from {}", makes.join(", "), reads.join(", ")),
            (false, true) => format!("makes {}", makes.join(", ")),
            (true, false) => format!("reads {}, makes no piece of a kind", reads.join(", ")),
            (true, true) => "makes no piece of a kind".to_owned(),
        };
        let _ = writeln!(text, "{}: an agent, {does}.", agent.id);
    }
    for command in &model.commands {
        let _ = writeln!(text, "{command}: a command.");
    }
    match text.is_empty() {
        true => "(no agents or commands)".to_owned(),
        false => text.trim_end().to_owned(),
    }
}

/// What `areas` show, into `shown`, each once in the order met: the kinds
/// their lists and items name, and the project areas.
fn shows(areas: &[Area], shown: &mut Vec<String>) {
    for area in areas {
        let kinds = [&area.list, &area.item].into_iter().flatten().cloned();
        let words = [
            area.live.then_some("live"),
            area.web.as_ref().map(|_| "web"),
            area.history.then_some("history"),
        ];
        let words = words.into_iter().flatten().map(str::to_owned);
        for what in kinds.chain(words) {
            if !shown.contains(&what) {
                shown.push(what);
            }
        }
        shows(&area.areas, shown);
    }
}

/// The panel builder's `panels` region: a line for each arrangement the
/// project keeps (`kept`), with its title, what it is for and what it
/// shows, so a new panel repeats none.
pub fn panels_text(kept: &[Arrangement]) -> String {
    let lines: Vec<String> = kept
        .iter()
        .map(|panel| {
            let mut shown = Vec::new();
            shows(&panel.areas, &mut shown);
            let about = panel.description.as_deref().unwrap_or_default();
            let mut line = format!("{}: {}", panel.id, named(&panel.title, about));
            if !shown.is_empty() {
                let _ = write!(line, " Shows {}.", shown.join(", "));
            }
            line
        })
        .collect();
    match lines.is_empty() {
        true => "(no panels yet)".to_owned(),
        false => lines.join("\n"),
    }
}

/// The panel builder's `current` region: the arrangement being changed,
/// as YAML.
pub fn current_text(arrangement: &Arrangement) -> String {
    yaml::to_yaml(arrangement).trim_end().to_owned()
}

/// The panel builder's `problems` region, on its second try: what
/// compiling its arrangement found ([`super::compile`]), a line each, in
/// the arrangement's own words with what would be right. Empty when there
/// is none.
pub fn problems_text(problems: &[ArrangeProblem]) -> String {
    let lines: Vec<String> = problems
        .iter()
        .map(|problem| format!("- {problem}"))
        .collect();
    lines.join("\n")
}

/// What a decision model is asked about one piece.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Question<'a> {
    /// The project's name.
    pub project: &'a str,
    /// What the project is, in a sentence; empty when nobody said.
    pub about: &'a str,
    /// The kind the piece is of.
    pub kind: &'a ArrangeKind,
    /// The piece.
    pub piece: &'a Piece,
    /// Values items hold for it, as text. They are printed as given: how
    /// many and how much of each is the asker's to choose.
    pub samples: &'a [String],
}

/// The question a decision model is asked: which component shows a piece.
/// It names the project, the kind and the piece with what each is, the
/// sample values, the kind's other pieces, and the candidates
/// ([`described::candidates_text`], the default first).
///
/// Ask only when [`described::candidates`] gives more than one: with one,
/// there is nothing to decide. The answer is held to the candidates with
/// [`described::check`].
pub fn decision_text(question: &Question<'_>) -> String {
    let Question {
        project,
        about,
        kind,
        piece,
        samples,
    } = *question;
    let samples: Vec<String> = samples
        .iter()
        .map(|sample| format!("\n- {}", sample.trim().replace('\n', "\n  ")))
        .collect();
    let samples = match samples.is_empty() {
        true => " (none yet)".to_owned(),
        false => samples.concat(),
    };
    let siblings: Vec<&str> = kind
        .pieces
        .iter()
        .filter(|other| other.name != piece.name)
        .map(|other| other.name.as_str())
        .collect();
    let siblings = match siblings.is_empty() {
        true => "(none)".to_owned(),
        false => siblings.join(", "),
    };
    format!(
        "project: {}\n\
         kind: {}\n\
         piece: {}\n\
         sample values:{samples}\n\
         sibling pieces: {siblings}\n\
         \n\
         candidates:\n\
         {}",
        named(project, about),
        named(&kind.id, &kind.description),
        named(
            &format!("{} ({})", piece.name, said(&piece.data)),
            &piece.description
        ),
        described::candidates_text(&piece.data),
    )
}

#[cfg(test)]
mod tests;
