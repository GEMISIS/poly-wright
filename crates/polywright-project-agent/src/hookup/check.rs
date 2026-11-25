//! Whether a hookup is sound against the project's kinds and what its
//! blueprint declares.
//!
//! [`check`] is run when a hookup is saved and again before every start,
//! since kinds change. It lists every problem, each a sentence that says
//! what is wrong and what is valid, for a model or a person to act on. It
//! never changes the hookup.

use std::collections::BTreeMap;

use leviath_core::mime::MimeRegistry;
use panel_spec::piece::{DataType, PieceSource};
use polywright_core::hookup::{ANSWER, CONVENTIONAL_INPUTS, Hookup, PieceRef};
use polywright_core::kind::{KindCatalog, KindId};

use super::{
    BlueprintShape, Found, InputDecl, InputKind, find, listing, overlap, picked, takes,
    takes_fixed, text_file,
};

/// Everything wrong with `hookup` for the blueprint `shape` describes, in
/// a project whose kinds are `catalog` and whose mime types `registry`
/// knows; empty when it is sound.
///
/// It holds that:
///
/// - the kind it is for exists;
/// - every input it fills is one the blueprint declares, from a piece that
///   exists (its own, or one link away) and whose type the input takes;
///   only an input that takes a list is filled from several pieces, each
///   named once and each a list of its item type or one value of it;
/// - every fixed input is declared, of the input's type, and not also
///   filled from a piece;
/// - every required input is filled, or is one PolyWright fills itself
///   ([`CONVENTIONAL_INPUTS`]);
/// - every output is a declared artifact, a field of the answer or the
///   answer, landing on a piece of the picked item that takes it, one
///   output a piece;
/// - every required artifact lands somewhere.
pub fn check(
    hookup: &Hookup,
    shape: &BlueprintShape,
    catalog: &KindCatalog,
    registry: &MimeRegistry,
) -> Vec<String> {
    resolve(hookup, shape, catalog, registry).1
}

/// The pieces behind each input a hookup fills from pieces, by the input's
/// name, in the order the hookup names them: those nothing is wrong with.
#[derive(Debug, Default)]
pub(crate) struct Wired {
    pub(crate) inputs: BTreeMap<String, Vec<Found>>,
}

/// The piece `at` names for the input `name` (declared as `input`) of an
/// agent for `for_kind` items; the message says what is wrong and what is
/// valid: no such piece, a link rather than a piece, or a piece the input
/// doesn't take.
fn piece_for(
    name: &str,
    input: &InputDecl,
    at: &PieceRef,
    (catalog, for_kind): (&KindCatalog, &KindId),
    registry: &MimeRegistry,
) -> Result<Found, String> {
    let found = find(catalog, for_kind, at)?;
    if matches!(found.piece.data, DataType::Link { .. }) {
        return Err(format!(
            "`{at}` is a link to other items, not a value for `{name}`: name a piece of the \
             linked items, as `{at}.<piece>`"
        ));
    }
    match takes(&input.kind, &found, registry) {
        true => Ok(found),
        false => Err(format!(
            "the input `{name}` takes {}, and `{at}` is {}",
            input.kind.said(),
            found.said()
        )),
    }
}

/// [`check`], with the pieces it resolved on the way.
pub(crate) fn resolve(
    hookup: &Hookup,
    shape: &BlueprintShape,
    catalog: &KindCatalog,
    registry: &MimeRegistry,
) -> (Wired, Vec<String>) {
    let mut wired = Wired::default();
    if let Err(problem) = picked(catalog, &hookup.for_kind) {
        return (wired, vec![problem]);
    }
    let mut problems = Vec::new();
    let blueprint = &shape.name;
    let declared: Vec<String> = shape
        .inputs
        .iter()
        .map(|input| input.name.clone())
        .collect();
    for (name, pieces) in &hookup.inputs {
        let Some(input) = shape.input(name) else {
            problems.push(format!(
                "`{blueprint}` takes no input `{name}`; it takes {}",
                listing(&declared, "none")
            ));
            continue;
        };
        let many = pieces.pieces().len();
        if many > 1 && !matches!(input.kind, InputKind::List(_)) {
            problems.push(format!(
                "the input `{name}` takes {}, one value, so it is filled from one piece, and \
                 `{pieces}` names {many}: keep one; only an input that takes a list (of files, \
                 paths, text or records) is filled from several",
                input.kind.said()
            ));
            continue;
        }
        let before = problems.len();
        let mut found_all = Vec::new();
        for (n, at) in pieces.pieces().iter().enumerate() {
            if pieces.pieces()[..n].contains(at) {
                problems.push(format!(
                    "the input `{name}` names `{at}` twice: name each piece once"
                ));
                continue;
            }
            match piece_for(name, input, at, (catalog, &hookup.for_kind), registry) {
                Ok(found) => found_all.push(found),
                Err(problem) => problems.push(problem),
            }
        }
        if problems.len() == before {
            wired.inputs.insert(name.clone(), found_all);
        }
    }
    for (name, value) in &hookup.with {
        let Some(input) = shape.input(name) else {
            problems.push(format!(
                "`{blueprint}` takes no input `{name}`, which [with] sets; it takes {}",
                listing(&declared, "none")
            ));
            continue;
        };
        if let Some(at) = hookup.inputs.get(name) {
            problems.push(format!(
                "the input `{name}` is filled twice, from `{at}` and in [with]: keep one"
            ));
        }
        if !takes_fixed(&input.kind, value) {
            problems.push(format!(
                "the input `{name}` takes {}, and [with] sets it to {}",
                input.kind.said(),
                value.said()
            ));
        }
    }
    for input in shape.inputs.iter().filter(|input| input.required) {
        let name = input.name.as_str();
        let filled = hookup.inputs.contains_key(name)
            || hookup.with.contains_key(name)
            || CONVENTIONAL_INPUTS.contains(&name);
        if !filled {
            problems.push(format!(
                "the required input `{name}` ({}) is not filled: name a piece for it in \
                 [inputs], or set it in [with]",
                input.kind.said()
            ));
        }
    }
    check_outputs(hookup, shape, catalog, registry, &mut problems);
    (wired, problems)
}

/// The part of [`check`] about outputs, added to `problems`.
fn check_outputs(
    hookup: &Hookup,
    shape: &BlueprintShape,
    catalog: &KindCatalog,
    registry: &MimeRegistry,
    problems: &mut Vec<String>,
) {
    let blueprint = &shape.name;
    let mut landed: BTreeMap<&PieceRef, &str> = BTreeMap::new();
    for (name, at) in &hookup.outputs {
        let artifact = shape.artifact(name);
        let known =
            artifact.is_some() || name == ANSWER || shape.answer_fields.iter().any(|f| f == name);
        if !known {
            let artifacts: Vec<String> = shape.artifacts.iter().map(|a| a.name.clone()).collect();
            problems.push(format!(
                "`{blueprint}` hands back no `{name}`; its artifacts are {}, its answer's \
                 fields are {}, and `{ANSWER}` is its whole answer",
                listing(&artifacts, "none"),
                listing(&shape.answer_fields, "none")
            ));
            continue;
        }
        if at.link.is_some() || at.back.is_some() {
            problems.push(format!(
                "the output `{name}` can't land on `{at}`: an output lands on a piece of the \
                 picked item, written `{}.<piece>`",
                hookup.for_kind
            ));
            continue;
        }
        let found = match find(catalog, &hookup.for_kind, at) {
            Ok(found) => found,
            Err(problem) => {
                problems.push(problem);
                continue;
            }
        };
        if let Some(first) = landed.insert(at, name) {
            problems.push(format!(
                "the outputs `{first}` and `{name}` both land on `{at}`: a piece takes one output"
            ));
        }
        let fits = match artifact {
            Some(artifact) => holds(&found, &artifact.mime),
            None => holds_answer(&found, registry),
        };
        if !fits {
            let what = match artifact {
                Some(artifact) => format!("the artifact `{name}` is {}", artifact.mime),
                None => format!("`{name}` is text or data from the answer"),
            };
            problems.push(format!(
                "{what}, and `{at}` is {}: {}",
                found.said(),
                match artifact {
                    Some(_) => "land it on a file piece that accepts its type",
                    None => "land it on a text or data piece, or a text file",
                }
            ));
        }
    }
    for artifact in shape.artifacts.iter().filter(|artifact| artifact.required) {
        if !hookup.outputs.contains_key(&artifact.name) {
            problems.push(format!(
                "the artifact `{}` ({}) lands on no piece: name a file piece of `{}` for it in \
                 [outputs]",
                artifact.name, artifact.mime, hookup.for_kind
            ));
        }
    }
}

/// Whether the piece `found` is a file slot that takes an artifact of type
/// `mime`.
pub(crate) fn holds(found: &Found, mime: &str) -> bool {
    match &found.piece.data {
        DataType::File { accepts, .. } => overlap(&[mime.to_owned()], accepts),
        _ => false,
    }
}

/// Whether the piece `found` takes an answer, or a field of one: a field
/// of the item, or a slot for one text file.
fn holds_answer(found: &Found, registry: &MimeRegistry) -> bool {
    match &found.piece.data {
        DataType::File {
            accepts,
            many: false,
            ..
        } => text_file(accepts, registry),
        _ => found.piece.source == PieceSource::Field,
    }
}

#[cfg(test)]
mod tests;
