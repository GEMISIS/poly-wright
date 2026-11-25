//! What the agent maker is told of the project and of the agent to set up:
//! the text of its `kinds`, `agents` and `request` regions
//! ([`polywright_agents::agent_maker`]).
//!
//! The kinds are written for wiring a hookup: every piece under the name a
//! hookup uses, with what it holds in the words a block's inputs are
//! described in, every link with the kind it leads to, and, for each kind,
//! the kinds whose items link back to it with how that is written.

use std::fmt::Write as _;

use panel_spec::piece::{DataType, Piece, PieceSource, file_family};
use polywright_backend::tools::CreateSpecialistArgs;
use polywright_core::capability::limits::slot_purpose;
use polywright_core::hookup::FILE_MARK;
use polywright_core::kind::{KindCatalog, KindDef};
use polywright_core::specialist::ProjectSpecialist;

use super::route::Aim;
use crate::hookup::shadowed;
use crate::specialists::describe_kinds;

/// What the `kinds` region says of a project with no kind of its own.
pub(crate) const NO_KINDS: &str = "(no kinds yet)";

/// What the `agents` region says of a project with no agent of its own.
pub(crate) const NO_AGENTS: &str = "(no agents yet)";

/// `text` ended as a sentence, or nothing for none.
fn sentence(text: &str) -> String {
    let text = text.trim();
    match (text.is_empty(), text.ends_with(['.', '!', '?'])) {
        (true, _) => String::new(),
        (false, true) => format!(" {text}"),
        (false, false) => format!(" {text}."),
    }
}

/// What the piece `piece` of `kind` holds, as a hookup's types read it.
fn holds(kind: &KindDef, piece: &Piece) -> String {
    match &piece.data {
        DataType::Link {
            kind: Some(to),
            many: false,
        } => format!("link to one {to}"),
        DataType::Link {
            kind: Some(to),
            many: true,
        } => format!("links to many {to}"),
        DataType::Link { kind: None, .. } => "link to items of any kind".to_owned(),
        DataType::File {
            accepts,
            many,
            contract,
            ..
        } => {
            // A slot that takes more than one family is of none.
            let family = file_family(accepts).replace("any", "");
            let files = match many {
                true => format!("many {family} files"),
                false => format!("one {family} file"),
            };
            let mut said = files.replace("  ", " ");
            let _ = write!(said, " ({})", accepts.join(", "));
            if let Some(contract) = contract {
                let _ = write!(said, ", kept as {contract}");
            }
            let slot = kind.parts.iter().find(|slot| slot.name == piece.name);
            let first = accepts.first().map(String::as_str).unwrap_or_default();
            let purpose = slot.and_then(|slot| slot_purpose(kind, slot, first));
            if let Some(purpose) = purpose {
                let _ = write!(said, ", made for {}", purpose.replace('_', " "));
            }
            said
        }
        other => other.said(),
    }
}

/// The lines that say which kinds' items link to `kind`, and how a piece
/// of theirs is written.
fn linked_from(kind: &KindDef, catalog: &KindCatalog) -> Vec<String> {
    let mut lines = Vec::new();
    for other in catalog.kinds() {
        let links: Vec<&str> = other
            .refs
            .iter()
            .filter(|link| link.kind.as_ref() == Some(&kind.id))
            .map(|link| link.name.as_str())
            .collect();
        let (to, from) = (&kind.id, &other.id);
        match links.as_slice() {
            [] => {}
            [only] => lines.push(format!(
                "  Each {from} links here through its `{only}`: `{to}<{from}.<piece>` is that \
                 piece of every one that does."
            )),
            several => lines.push(format!(
                "  Each {from} links here through its {}: `{to}<{from}.<link>.<piece>` is that \
                 piece of every one that does through the link named.",
                several
                    .iter()
                    .map(|link| format!("`{link}`"))
                    .collect::<Vec<_>>()
                    .join(" or ")
            )),
        }
    }
    lines
}

/// The agent maker's `kinds` region: each of the project's own kinds of
/// `catalog` with what it is, a line for each piece (its name, what it
/// holds and what it is), and which kinds link back to it.
pub(crate) fn kinds_text(catalog: &KindCatalog) -> String {
    let mut text = String::new();
    let own = catalog.kinds().into_iter();
    for kind in own.filter(|kind| !KindCatalog::is_core(kind.id.as_str())) {
        let _ = writeln!(text, "{}:{}", kind.id, sentence(&kind.description));
        let pieces = kind.pieces();
        for piece in &pieces {
            // A file piece a field shares its name with is written marked.
            let file = piece.source == PieceSource::Part && shadowed(kind, &piece.name);
            let mark = if file { FILE_MARK } else { "" };
            let (name, what) = (&piece.name, holds(kind, piece));
            let _ = writeln!(
                text,
                "- {name}{mark}: {what}.{}",
                sentence(&piece.description)
            );
        }
        if pieces.is_empty() {
            let _ = writeln!(text, "  (no pieces)");
        }
        for line in linked_from(kind, catalog) {
            let _ = writeln!(text, "{line}");
        }
    }
    match text.is_empty() {
        true => NO_KINDS.to_owned(),
        false => text.trim_end().to_owned(),
    }
}

/// The agent maker's `agents` region: a line for each of the project's
/// own `agents` with what it makes, from what, and what it is for.
pub(crate) fn agents_text(agents: &[ProjectSpecialist]) -> String {
    let lines: Vec<String> = agents
        .iter()
        .map(|agent| {
            format!(
                "- {} ({}): makes {} from {}.{}",
                agent.id,
                agent.name,
                describe_kinds(&agent.produces),
                describe_kinds(&agent.consumes),
                sentence(&agent.description)
            )
        })
        .collect();
    match lines.is_empty() {
        true => NO_AGENTS.to_owned(),
        false => lines.join("\n"),
    }
}

/// The agent maker's `request` region for the agent `args` asks for, which
/// makes every piece of `aims`: its purpose, the pieces its files land
/// on, what it was said to work from, its focus, and the id and name it
/// must have when it was proposed under them (`named`). One that makes
/// more than one piece is told it needs a blueprint of its own.
pub(crate) fn request_for(
    args: &CreateSpecialistArgs,
    aims: &[Aim],
    named: Option<(&str, &str)>,
) -> String {
    let mut text = format!(
        "Set up an agent for this purpose:\n{}\n\nIt makes: {}, on the item it is started on.",
        args.purpose.trim(),
        super::own::said(aims)
    );
    if aims.len() > 1 {
        text.push_str(
            " One block hands back one file, so it needs a blueprint of its own, written as \
             `own` says, whose stages hand each piece to a block.",
        );
    }
    let from = match args.consumes.is_empty() {
        true => "nothing was named: wire the pieces of `kinds` its work needs".to_owned(),
        false => format!(
            "{}. Wire what it needs of these, and any other piece its work needs",
            describe_kinds(&args.consumes)
        ),
    };
    let _ = write!(text, "\nIt works from: {from}.");
    // A set is made by its set block alone.
    let set = aims.first().and_then(|aim| aim.set);
    let set = set.and_then(polywright_agents::blocks::block);
    if let Some(set) = set {
        let _ = write!(
            text,
            "\nIt makes a set, which its block hands out a worker an item: its `blueprint` is \
             `{}`.",
            set.blueprint_name()
        );
    }
    // A piece written whole is its block's answer.
    let writes = aims.first().and_then(|aim| aim.writes);
    let writes = writes.and_then(polywright_agents::blocks::block);
    if let Some(writes) = writes {
        let _ = write!(
            text,
            "\nIt is written whole, as `{}`'s answer: its `blueprint` is that block, and \
             `outputs` lands `answer` on {}.",
            writes.blueprint_name(),
            super::own::said(aims)
        );
    }
    let focus = args.focus.as_deref().map(str::trim).unwrap_or_default();
    if !focus.is_empty() {
        let _ = write!(
            text,
            "\nIts focus, in words: {}.",
            focus.trim_end_matches('.')
        );
    }
    if let Some((id, name)) = named {
        let _ = write!(
            text,
            "\n\nIts id is \"{id}\" and its name \"{name}\": the project's panels and plans name \
             it so. Use both exactly."
        );
    }
    text
}

#[cfg(test)]
mod tests;
