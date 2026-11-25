//! Reading the agent maker's answer as a hookup, and holding it to the
//! project.
//!
//! The answer is a hookup as it is written ([`Written`]). Nothing in it is
//! trusted and nothing in it is repaired: what the project already settles
//! is set (the id and name an agent was proposed under, the piece its file
//! lands on), what names and types settle is wired
//! ([`crate::hookup::complete`]), and everything else is checked. Every
//! problem is said at once, each a sentence that says what is valid, so
//! one continuation of the maker's run can fix them all:
//!
//! 1. the answer reads as a hookup;
//! 2. its id can name an agent and takes no saved agent's place, and it
//!    has a name and a description;
//! 3. its blueprint is a block that hands back a file
//!    or whose answer is the piece ([`polywright_agents::blocks::piece_makers`]);
//! 4. it is for the kind of the piece it was asked to make;
//! 5. every piece it names is written as a piece (each input a list of
//!    them, one or more; several only for an input that takes a list),
//!    and none fills an input that is PolyWright's own;
//! 6. it has standing instructions, and fixes no model;
//! 7. it lands the block's file on the piece it was asked to make, and
//!    nothing else;
//! 8. it holds as a hookup against the project's kinds and what the block
//!    declares ([`crate::hookup::check()`]);
//! 9. the block is the one made for what the piece says its media is for;
//!    for a piece that is a set (a sprite's frames, many pictures, a sound
//!    longer than one request), the set block the piece needs
//!    ([`Aim::set`]), and for any other, a block that hands back one file.

use std::collections::BTreeMap;

use leviath_core::mime::MimeRegistry;
use polywright_agents::blocks::{self, Block};
use polywright_core::hookup::{ANSWER, Hookup, InputPieces, InputValue, PieceRef, WrittenPieces};
use polywright_core::kind::{KindCatalog, KindId};
use serde::Deserialize;
use serde_json::Value;

use super::route::Aim;
use crate::hookup::preset::INSTRUCTIONS;
use crate::hookup::{BlueprintShape, check, complete, listing};

/// The inputs PolyWright fills itself on every run, which no hookup wires
/// or fixes: what the piece is kept as, and what to change this time.
const OWN_INPUTS: [&str; 2] = ["spec", "note"];

/// The input that puts one model first, which no hookup fixes: a block
/// picks its models.
const MODEL: &str = "model";

/// The maker's answer, as it is written.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Written {
    id: String,
    name: String,
    description: String,
    #[serde(rename = "for")]
    for_kind: String,
    blueprint: String,
    inputs: BTreeMap<String, Vec<String>>,
    with: BTreeMap<String, Value>,
    outputs: BTreeMap<String, String>,
}

/// The pieces an answer names for one input, always a list of piece
/// references; the message says what is wrong with an empty list or a
/// piece that names nothing, and what is valid.
pub(crate) fn pieces_of(written: &[String]) -> Result<InputPieces, String> {
    WrittenPieces::Many(written.to_vec()).read()
}

/// What the agent a hookup is read for was asked to be.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Asked<'a> {
    /// The piece it makes.
    pub(crate) aim: &'a Aim,
    /// The id and name it was proposed under, when it was.
    pub(crate) named: Option<(&'a str, &'a str)>,
}

/// The project a hookup is held to.
pub(crate) struct Held<'a> {
    /// Its kinds.
    pub(crate) catalog: &'a KindCatalog,
    /// The mime types it knows.
    pub(crate) registry: &'a MimeRegistry,
    /// The ids of its agents saved with a graph of their own.
    pub(crate) graphs: &'a [String],
    /// Why an id can't name a new agent, if it can't.
    pub(crate) id_problem: &'a dyn Fn(&str) -> Option<String>,
}

/// The blocks an agent that makes `aim` can be, by the names they are
/// installed under: the one block it needs (its set block, or the block
/// whose answer it is), else every block that hands back one file.
fn block_names(aim: &Aim) -> Vec<String> {
    let blocks = blocks::piece_makers().into_iter();
    let fits = |block: &&Block| match aim.block() {
        Some(only) => block.id == only,
        None => block.workers().is_none() && !block.writes_answer(),
    };
    blocks.filter(fits).map(Block::blueprint_name).collect()
}

/// What is wrong with the block `chosen` for `aim`: it is not the one
/// block the piece needs, or the piece keeps one file a block hands back
/// and `chosen` is a set block or one whose answer is its piece.
fn wrong_set(chosen: &Block, aim: &Aim) -> Option<String> {
    let (piece, blueprint) = (aim.said(), chosen.blueprint_name());
    let only = |id: &str| blocks::block(id).map(Block::blueprint_name);
    match (aim.set, aim.writes) {
        (Some(set), _) if chosen.id != set => Some(format!(
            "`{piece}` is a set, which only `{}` makes, a worker an item: `blueprint` is that \
             block",
            only(set).unwrap_or_default()
        )),
        (_, Some(writes)) if chosen.id != writes => Some(format!(
            "`{piece}` is written whole as {}, which `{}` writes as its answer: `blueprint` is \
             that block, and `outputs` lands `{ANSWER}` on the piece",
            match writes == blocks::MAKE_DATA_ID {
                true => "data",
                false => "text",
            },
            only(writes).unwrap_or_default()
        )),
        (None, None) if chosen.workers().is_some() || chosen.writes_answer() => Some(format!(
            "`{blueprint}` doesn't hand back the one file `{piece}` keeps: use one of {}",
            block_names(aim).join(", ")
        )),
        _ => None,
    }
}

/// What is wrong with the block `chosen` for a piece whose media is for
/// `wanted`, when another block is the one made for that.
fn wrong_purpose(chosen: &Block, wanted: &str, piece: &str) -> Option<String> {
    let made = chosen.purpose().unwrap_or_default();
    let right = blocks::file_makers()
        .into_iter()
        .find(|block| block.purpose().as_deref() == Some(wanted))?;
    (made != wanted).then(|| {
        format!(
            "`{piece}` is made for {}, which `{}` makes; `{}` makes {}: use `{}`",
            wanted.replace('_', " "),
            right.blueprint_name(),
            chosen.blueprint_name(),
            made.replace('_', " "),
            right.blueprint_name()
        )
    })
}

/// The hookup the maker `answer`ed with, for the agent `asked` describes
/// in the project `held` describes: checked, with what the project settles
/// set and what names and types settle wired.
///
/// # Errors
///
/// Every problem with it, each a sentence that says what is valid.
pub(crate) fn hookup_of(
    answer: &str,
    asked: &Asked<'_>,
    held: &Held<'_>,
) -> Result<Hookup, Vec<String>> {
    let written: Written = serde_json::from_str(answer.trim()).map_err(|error| {
        vec![format!(
            "the answer doesn't read as a hookup ({error}): answer with one JSON object holding \
             id, name, description, for, blueprint, inputs, with and outputs"
        )]
    })?;
    let mut problems = Vec::new();
    let aim = asked.aim;
    let (id, name) = match asked.named {
        Some((id, name)) => (id, name),
        None => (written.id.trim(), written.name.trim()),
    };
    if let Some(problem) = (held.id_problem)(id) {
        problems.push(problem);
    } else if asked.named.is_none() && held.graphs.iter().any(|saved| saved == id) {
        problems.push(format!(
            "the project already has an agent \"{id}\", saved with a graph of its own: give \
             this one another id"
        ));
    }
    if name.is_empty() {
        problems.push("`name` is empty: name the agent in two or three words".to_owned());
    }
    if written.description.trim().is_empty() {
        problems.push(
            "`description` is empty: say in one sentence what it makes and from what".to_owned(),
        );
    }
    let makers = blocks::piece_makers();
    let named = |block: &&&Block| block.blueprint_name() == written.blueprint.trim();
    let Some(block) = makers.iter().find(named) else {
        problems.push(format!(
            "`{}` is no block an agent can be: `blueprint` is one of {}",
            written.blueprint,
            block_names(aim).join(", ")
        ));
        return Err(problems);
    };
    let blueprint = block.blueprint_name();
    if KindId::new(written.for_kind.trim()).ok().as_ref() != Some(&aim.kind) {
        problems.push(format!(
            "`for` is `{}`, but the agent makes `{}`: `for` is `{}`",
            written.for_kind,
            aim.said(),
            aim.kind
        ));
    }
    let mut hookup = Hookup::new(id, name, &blueprint, aim.kind.clone());
    written
        .description
        .trim()
        .clone_into(&mut hookup.description);
    let own = |name: &str| {
        format!("`{name}` is an input PolyWright fills itself on every run: leave it out")
    };
    for (input, at) in &written.inputs {
        if OWN_INPUTS.contains(&input.as_str()) {
            problems.push(own(input));
            continue;
        }
        match pieces_of(at) {
            Ok(at) => {
                hookup.inputs.insert(input.clone(), at);
            }
            Err(why) => problems.push(format!("the input `{input}`: {why}")),
        }
    }
    for (input, value) in &written.with {
        if OWN_INPUTS.contains(&input.as_str()) {
            problems.push(own(input));
        } else if input == MODEL {
            problems.push(
                "`with` sets `model`, and a block picks its own models: leave it out".to_owned(),
            );
        } else if let Some(value) = InputValue::from_json(value) {
            hookup.with.insert(input.clone(), value);
        }
    }
    let instructed = matches!(
        hookup.with.get(INSTRUCTIONS),
        Some(InputValue::Text(said)) if !said.trim().is_empty()
    );
    if !instructed {
        problems.push(format!(
            "`with.{INSTRUCTIONS}` is missing or empty: write the agent's standing instructions \
             for this project in a few sentences (the look, voice or style to keep, what must \
             stay the same from item to item, what the user asked for)"
        ));
    }
    // What lands: the block's file, or its answer when that is the piece.
    let files: Vec<String> = match block.writes_answer() {
        true => vec![ANSWER.to_owned()],
        false => block.artifacts().into_iter().map(|a| a.name).collect(),
    };
    let lands = aim.piece_ref();
    for (output, at) in &written.outputs {
        if !files.contains(output) {
            problems.push(format!(
                "`{output}` is nothing `{blueprint}` hands back to land, and only that lands on \
                 a piece: `outputs` names only {}",
                listing(&files, "nothing")
            ));
        } else if at.parse::<PieceRef>().ok().as_ref() != Some(&lands) {
            problems.push(format!(
                "the agent makes `{lands}`, so `{output}` lands there, not on `{at}`"
            ));
        }
    }
    // The piece its file lands on is the project's to say.
    for file in files {
        hookup.outputs.insert(file, lands.clone());
    }
    let shape = BlueprintShape::of_graph(&blueprint, &block.declared());
    let hookup = complete(&hookup, &shape, held.catalog, held.registry);
    problems.extend(check(&hookup, &shape, held.catalog, held.registry));
    let slot = held.catalog.slot(aim.kind.as_str(), &aim.piece);
    let wanted = slot.and_then(|slot| slot.purpose.as_deref());
    // A set block makes what its workers' block does, for the piece.
    let wanted = wanted.filter(|_| aim.set.is_none());
    problems.extend(wanted.and_then(|wanted| wrong_purpose(block, wanted, &aim.said())));
    problems.extend(wrong_set(block, aim));
    match problems.is_empty() {
        true => Ok(hookup),
        false => Err(problems),
    }
}

/// What the maker's run is continued with when its hookup has `problems`.
pub(crate) fn refusal_text(problems: &[String]) -> String {
    format!(
        "PolyWright checked the hookup you answered with, and it can't be saved as it is:\n- \
         {}\n\nAnswer again with the whole hookup: every line above fixed, the rest as it was.",
        problems.join("\n- ")
    )
}

/// What whoever asked is told when the maker's hookups for the agent that
/// makes `aim` were refused every time: how often, what each answer had
/// wrong, and what a hookup that holds looks like.
pub(crate) fn report_text(aim: &Aim, refused: &[Vec<String>]) -> String {
    let mut said = vec![format!(
        "its hookup was refused {} times: the agent maker's first answer, and each answer it \
         gave after it was told what was wrong. It was to make `{}` as a hookup of one block.",
        refused.len(),
        aim.said()
    )];
    for (n, problems) in refused.iter().enumerate() {
        said.push(format!(
            "Answer {} was refused for:\n- {}",
            n + 1,
            problems.join("\n- ")
        ));
    }
    said.push(format!(
        "A hookup that holds names one block ({}) as its `blueprint`, is `for` the kind `{}`, \
         lands the block's file on `{}`, fills each input it wires from a piece of that kind \
         written `kind.piece`, `kind.link.piece` or `kind<other.piece` whose type the input \
         takes (each input a list of one or more such pieces, several only for an input that \
         takes a list, put together in order), and says how the agent works in `with.{INSTRUCTIONS}`.",
        block_names(aim).join(", "),
        aim.kind,
        aim.said()
    ));
    said.join("\n")
}

#[cfg(test)]
mod tests;
