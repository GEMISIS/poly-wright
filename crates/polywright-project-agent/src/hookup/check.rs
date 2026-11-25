//! Whether a hookup is sound against the project's kinds and what its
//! blueprint declares.
//!
//! [`check`] is run when a hookup is saved and again before every start,
//! since kinds change. It lists every problem, each a sentence that says
//! what is wrong and what is valid, for a model or a person to act on. It
//! never changes the hookup.

use std::collections::BTreeMap;

use leviath_core::mime::MimeRegistry;
use panel_spec::contract::{Contract, ContractRef};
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
    // An agent for the whole project reads and lands no piece.
    let Some(for_kind) = &hookup.for_kind else {
        return (wired, project_check(hookup, shape));
    };
    if let Err(problem) = picked(catalog, for_kind) {
        return (wired, vec![problem]);
    }
    let mut problems = Vec::new();
    let blueprint = &shape.name;
    let declared = declared(shape);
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
            match piece_for(name, input, at, (catalog, for_kind), registry) {
                Ok(found) => found_all.push(found),
                Err(problem) => problems.push(problem),
            }
        }
        if problems.len() == before {
            wired.inputs.insert(name.clone(), found_all);
        }
    }
    problems.extend(fixed_problems(hookup, shape));
    check_outputs((hookup, for_kind), shape, catalog, registry, &mut problems);
    (wired, problems)
}

/// The names of the inputs `shape` declares, in order.
fn declared(shape: &BlueprintShape) -> Vec<String> {
    let inputs = shape.inputs.iter();
    inputs.map(|input| input.name.clone()).collect()
}

/// Everything wrong with `hookup`, an agent for the whole project
/// ([`Hookup::for_kind`] is `None`), for the blueprint `shape` describes:
/// [`check`] for such an agent, which needs no kinds.
pub(crate) fn project_check(hookup: &Hookup, shape: &BlueprintShape) -> Vec<String> {
    let mut problems = project_problems(hookup, shape);
    problems.extend(fixed_problems(hookup, shape));
    problems
}

/// What is wrong with `hookup`, an agent for the whole project
/// ([`Hookup::for_kind`] is `None`): any piece it reads or lands on, since
/// it picks no item to read one from or land one on, and any file the
/// blueprint `shape` describes must hand back, which nothing could keep.
fn project_problems(hookup: &Hookup, shape: &BlueprintShape) -> Vec<String> {
    let reads = hookup.inputs.iter();
    let reads = reads.map(|(name, at)| {
        format!(
            "the input `{name}` reads `{at}`, and an agent for the whole project picks no item \
             to read a piece of: leave it out, or set it in [with]"
        )
    });
    let lands = hookup.outputs.iter().map(|(name, at)| {
        format!(
            "the output `{name}` lands on `{at}`, and an agent for the whole project picks no \
             item to land on: leave it out, or give the agent a kind in `for`"
        )
    });
    let required = shape.artifacts.iter().filter(|artifact| artifact.required);
    let made = required.map(|artifact| {
        format!(
            "`{}` must hand back the file `{}`, and an agent for the whole project lands no \
             file: hook up a block that hands back none, or give the agent a kind in `for`",
            shape.name, artifact.name
        )
    });
    reads.chain(lands).chain(made).collect()
}

/// What is wrong with `hookup`'s fixed inputs, for the blueprint `shape`
/// describes, and which required input nothing fills.
fn fixed_problems(hookup: &Hookup, shape: &BlueprintShape) -> Vec<String> {
    let mut problems = Vec::new();
    let blueprint = &shape.name;
    let declared = declared(shape);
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
    problems
}

/// The part of [`check`] about outputs of `hookup`, for `for_kind`
/// items, added to `problems`.
fn check_outputs(
    (hookup, for_kind): (&Hookup, &KindId),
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
                for_kind
            ));
            continue;
        }
        let found = match find(catalog, for_kind, at) {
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
            // A field may share its name with the file piece meant.
            let file = at.clone().as_file(true);
            let field = found.piece.source != PieceSource::Part;
            let shared = field && find(catalog, for_kind, &file).is_ok();
            let shared = shared.then(|| {
                format!(" (`{at}` names a field; the file piece of that name is `{file}`)")
            });
            problems.push(format!(
                "{what}, and `{at}` is {}: {}{}",
                found.said(),
                match artifact {
                    Some(_) => "land it on a file piece that accepts its type",
                    None => "land it on a text or data piece, or a text file",
                },
                shared.unwrap_or_default()
            ));
        }
    }
    for artifact in shape.artifacts.iter().filter(|artifact| artifact.required) {
        if !hookup.outputs.contains_key(&artifact.name) {
            problems.push(format!(
                "the artifact `{}` ({}) lands on no piece: name a file piece of `{}` for it in \
                 [outputs]",
                artifact.name, artifact.mime, for_kind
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
/// of the item, or a slot for one text file, or for one file kept as a
/// contract whose file is written whole as text ([`written`]: a map, data,
/// text or code).
fn holds_answer(found: &Found, registry: &MimeRegistry) -> bool {
    match &found.piece.data {
        DataType::File {
            accepts,
            many: false,
            contract,
            ..
        } => {
            let kept = contract.as_deref().map(ContractRef::parse);
            let kept = kept.and_then(Result::ok);
            text_file(accepts, registry) || kept.is_some_and(|kept| written(kept.contract))
        }
        _ => found.piece.source == PieceSource::Field,
    }
}

/// Whether a file kept as `contract` is written whole as text, so a run's
/// answer can be it: a map, an item's values, other data, text or code.
pub(crate) fn written(contract: Contract) -> bool {
    matches!(
        contract,
        Contract::TileMap | Contract::Values | Contract::Data | Contract::Text | Contract::Code
    )
}

#[cfg(test)]
mod tests;
