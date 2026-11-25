//! Working a hookup out of names and types.
//!
//! Much of a hookup follows from what the blueprint declares and what the
//! picked kind holds: an input named `shot` is filled by the kind's `shot`
//! piece, an `image` artifact lands on its one picture slot. [`complete`]
//! wires what is settled that way and leaves alone what is already wired,
//! so whoever proposes a hookup (the agent creator, which knows why it
//! wanted each input) keeps the last word. What stays unwired is for
//! [`super::check()`] to say.
//!
//! Nothing is guessed: where two pieces would do for one value, neither is
//! taken. Taking every piece that fits into a list is no guess, since
//! nothing is chosen between them: an input that takes a list of pictures,
//! where the characters and the location a frame links to each have a
//! picture of that name, is filled from both, in the links' order.

use leviath_core::mime::MimeRegistry;
use polywright_core::hookup::{Hookup, InputPieces, PieceRef};
use polywright_core::kind::{KindCatalog, KindDef, KindId};

use super::check::holds;
use super::{ArtifactDecl, BlueprintShape, InputDecl, InputKind, find, takes};

/// A hookup of the blueprint `shape` describes for items of `for_kind`,
/// wired as far as names and types settle ([`complete`]). It is not
/// checked: [`super::check()`] says what is still missing.
pub fn derive(
    id: &str,
    name: &str,
    shape: &BlueprintShape,
    for_kind: &KindId,
    catalog: &KindCatalog,
    registry: &MimeRegistry,
) -> Hookup {
    let bare = Hookup::new(id, name, &shape.name, for_kind.clone());
    complete(&bare, shape, catalog, registry)
}

/// `hookup` with what it leaves out wired where names and types settle
/// it, and everything it already says kept:
///
/// - an input no piece or fixed value fills takes the picked kind's piece
///   of the same name, when its type fits; else the piece of that name one
///   link away, when exactly one link has one that fits, or, for an input
///   that takes a list, from every link that has one that fits, in the
///   links' order (taking all is no choice between them); else that piece
///   of the items that link to the picked kind (`beat<frame.image`), when
///   exactly one kind's items have one that fits (two such kinds' items
///   are two sequences, and which the input wants is a choice);
/// - an artifact that lands nowhere takes the picked kind's file piece of
///   the same name, when it accepts the artifact's type; else the only
///   file piece that does and that no other output lands on, named with
///   its file mark when a field shares its name.
///
/// An input left unfilled is PolyWright's to fill when it is one of
/// [`polywright_core::hookup::CONVENTIONAL_INPUTS`], and a problem
/// otherwise when it is required.
pub fn complete(
    hookup: &Hookup,
    shape: &BlueprintShape,
    catalog: &KindCatalog,
    registry: &MimeRegistry,
) -> Hookup {
    let mut out = hookup.clone();
    let kind = hookup.for_kind.as_ref();
    let Some(kind) = kind.and_then(|kind| catalog.get(kind.as_str())) else {
        return out;
    };
    for input in &shape.inputs {
        let wired = out.inputs.contains_key(&input.name) || out.with.contains_key(&input.name);
        if wired {
            continue;
        }
        if let Some(at) = input_piece(input, kind, catalog, registry) {
            out.inputs.insert(input.name.clone(), at);
        }
    }
    for artifact in &shape.artifacts {
        if out.outputs.contains_key(&artifact.name) {
            continue;
        }
        if let Some(at) = artifact_piece(artifact, kind, catalog, &out) {
            out.outputs.insert(artifact.name.clone(), at);
        }
    }
    out
}

/// Whether `at` names a piece `input` takes.
fn fills(at: &PieceRef, input: &InputDecl, catalog: &KindCatalog, registry: &MimeRegistry) -> bool {
    find(catalog, &at.kind, at).is_ok_and(|found| takes(&input.kind, &found, registry))
}

/// The piece, or for a list the pieces, that fill `input` for items of
/// `kind`, by its name.
fn input_piece(
    input: &InputDecl,
    kind: &KindDef,
    catalog: &KindCatalog,
    registry: &MimeRegistry,
) -> Option<InputPieces> {
    let own = PieceRef::own(&kind.id, &input.name);
    if fills(&own, input, catalog, registry) {
        return Some(own.into());
    }
    let linked: Vec<PieceRef> = kind
        .refs
        .iter()
        .map(|link| PieceRef::linked(&kind.id, &link.name, &input.name))
        .filter(|at| fills(at, input, catalog, registry))
        .collect();
    // Then the piece of that name of the items that link to this kind,
    // when one kind's do.
    let others = catalog.kinds().into_iter();
    let back: Vec<PieceRef> = others
        .map(|other| PieceRef::linking(&kind.id, &other.id, None, &input.name))
        .filter(|at| fills(at, input, catalog, registry))
        .collect();
    let list = matches!(input.kind, InputKind::List(_));
    match (linked.as_slice(), back.as_slice()) {
        ([one], _) | ([], [one]) => Some(one.clone().into()),
        // A list takes that piece of every linked kind, in the links'
        // order: all of them, so nothing is chosen.
        ([_, _, ..], _) if list => InputPieces::new(linked).ok(),
        _ => None,
    }
}

/// The piece `artifact` lands on for items of `kind`, given what `wired`
/// already lands.
fn artifact_piece(
    artifact: &ArtifactDecl,
    kind: &KindDef,
    catalog: &KindCatalog,
    wired: &Hookup,
) -> Option<PieceRef> {
    let takes = |at: &PieceRef| {
        find(catalog, &kind.id, at).is_ok_and(|found| holds(&found, &artifact.mime))
    };
    let free = |at: &PieceRef| !wired.outputs.values().any(|taken| taken == at);
    let own = PieceRef::own(&kind.id, &artifact.name);
    if takes(&own) && free(&own) {
        return Some(own);
    }
    // A file piece a field shares its name with is named as the file's.
    let file = |name: &str| PieceRef::own(&kind.id, name).as_file(super::shadowed(kind, name));
    let mut fitting = kind
        .parts
        .iter()
        .map(|slot| file(&slot.name))
        .filter(|at| takes(at) && free(at));
    let first = fitting.next()?;
    fitting.next().is_none().then_some(first)
}

#[cfg(test)]
mod tests;
