//! An agent that is a blueprint used as it is: a preset of a block.
//!
//! Most agents are one block with standing instructions: a frame artist is
//! the picture block, told its style, aimed at a frame's picture. Such an
//! agent needs no graph and no model to design it. Given the block, the
//! kind an item is picked from and the piece its file lands on,
//! [`preset`] works the hookup out ([`super::derive()`]) and holds it to
//! the same check as any other ([`super::check()`]): what comes back is
//! ready to save, or every problem is said.
//!
//! This is the whole of saving such an agent but the write itself
//! (`StateStore::save_hookup`). The agent maker's answer, which also names
//! the pieces it wants for its inputs, is held to the same completion and
//! check (`crate::agent_design::validate`); this is for an agent worked out
//! from names and types alone, with no answer to read.

use leviath_core::mime::MimeRegistry;
use polywright_core::hookup::{Hookup, InputValue, PieceRef};
use polywright_core::kind::{KindCatalog, KindId};

use super::{BlueprintShape, check, complete};

/// The input a block takes an agent's standing instructions in.
pub const INSTRUCTIONS: &str = "instructions";

/// What an agent that is a preset of a blueprint is asked to be.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Preset<'a> {
    /// Its id, which names its file.
    pub id: &'a str,
    /// Its display name.
    pub name: &'a str,
    /// What it is for.
    pub description: &'a str,
    /// The kind an item is picked from.
    pub kind: &'a str,
    /// The piece of that kind the blueprint's file lands on; `None` leaves
    /// it to names and types.
    pub piece: Option<&'a str>,
    /// Its standing instructions: its style, what it always or never does.
    pub instructions: Option<&'a str>,
}

/// The hookup of the agent `asked` describes, a preset of the blueprint
/// `shape` describes, in a project whose kinds are `catalog`: the file the
/// blueprint hands back lands on the piece named, the instructions are
/// fixed, and every input and artifact left is wired as names and types
/// settle.
///
/// # Errors
///
/// Every problem, each a sentence that says what is valid: an id that
/// can't name a file, a kind that can't be one or that the project lacks,
/// a piece named for a blueprint that hands back no file, and whatever the
/// check finds wrong with the hookup (a piece that doesn't take the file,
/// a required input nothing fills, instructions the blueprint doesn't
/// take).
pub fn preset(
    asked: &Preset<'_>,
    shape: &BlueprintShape,
    catalog: &KindCatalog,
    registry: &MimeRegistry,
) -> Result<Hookup, Vec<String>> {
    let named = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    if asked.id.is_empty() || !asked.id.chars().all(named) {
        return Err(vec![format!(
            "`{}` can't be an agent's id, which names its file: use ASCII letters, digits, `-` \
             and `_`",
            asked.id
        )]);
    }
    let kind = KindId::new(asked.kind).map_err(|why| vec![why])?;
    let mut hookup = Hookup::new(asked.id, asked.name, &shape.name, kind.clone());
    asked.description.clone_into(&mut hookup.description);
    if let Some(piece) = asked.piece {
        let Some(artifact) = shape.artifacts.first() else {
            return Err(vec![format!(
                "`{}` hands back no file, so nothing of it lands on `{piece}`: leave the piece \
                 out",
                shape.name
            )]);
        };
        let at = PieceRef::own(&kind, piece);
        hookup.outputs.insert(artifact.name.clone(), at);
    }
    let said = asked.instructions.filter(|said| !said.trim().is_empty());
    if let Some(instructions) = said {
        let fixed = InputValue::Text(instructions.to_owned());
        hookup.with.insert(INSTRUCTIONS.to_owned(), fixed);
    }
    let hookup = complete(&hookup, shape, catalog, registry);
    let problems = check(&hookup, shape, catalog, registry);
    match problems.is_empty() {
        true => Ok(hookup),
        false => Err(problems),
    }
}

#[cfg(test)]
mod tests;
