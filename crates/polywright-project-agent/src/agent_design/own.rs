//! Reading the agent maker's answer when it carries a blueprint of the
//! agent's own ([`crate::own_blueprint`]), and routing to it.
//!
//! An agent one block can't serve gets a short blueprint whose stages hand
//! work to blocks. Two things send an ask there:
//!
//! - **the pieces it makes** ([`several`]): more than one piece, each one a
//!   block makes and all of one kind, which one block can't do, since a
//!   block hands back one file. Read from the pieces' own contracts, as
//!   [`super::route`] reads one, never from the request's words;
//! - **the maker's own judgement**: for an agent of one piece, it may still
//!   answer with a blueprint when its work needs a step no block takes,
//!   such as a check against the project's rules and a redraw.
//!
//! The answer is checked in order, every problem said at once, none
//! rewritten ([`blueprint_of`]):
//!
//! 1. the answer reads, its id, name and description as for any agent;
//! 2. the blueprint keeps the shape PolyWright holds a model-written one
//!    to ([`super::shape`]);
//! 3. it renders for this build, and Leviath's own spawn check, run
//!    offline with the blocks installed, would start it;
//! 4. its hookup holds against the kinds and what it declares, and it
//!    lands a file on each piece it was asked to make and on nothing else.

use std::collections::BTreeMap;

use polywright_backend::ShippedBlueprint;
use polywright_backend::tools::CreateSpecialistArgs;
use polywright_core::capability::limits::Ceiling;
use polywright_core::hookup::{Hookup, InputValue, PieceRef};
use polywright_core::kind::{KindCatalog, KindId, KindRef};
use serde::Deserialize;
use serde_json::Value;

use super::route::{Aim, Routed, route};
use super::shape::{self, Allowed};
use super::validate::{Held, pieces_of};
use crate::hookup::{BlueprintShape, check, complete, listing};
use crate::own_blueprint::render;

/// The inputs PolyWright fills itself on every run, which no hookup wires
/// or fixes.
const OWN_INPUTS: [&str; 2] = ["spec", "note"];

/// The maker's answer with a blueprint, as it is written.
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
    manifest: Option<String>,
}

/// The pieces the agent `args` asks for makes, when there are several,
/// all of one kind, and a block that hands back one file makes each of
/// them ([`route`]): an agent for a blueprint of its own. `None` when any
/// piece is one no block makes, a set, which its set block makes, or one
/// written as a block's answer, which a worker hands back as no file.
pub(crate) fn several(
    args: &CreateSpecialistArgs,
    catalog: &KindCatalog,
    ceilings: &[Ceiling],
) -> Option<Vec<Aim>> {
    let mut aims: Vec<Aim> = Vec::new();
    for named in &args.produces {
        for slot in named.slots(catalog) {
            let one = CreateSpecialistArgs {
                produces: vec![KindRef {
                    kind: named.kind.clone(),
                    slot: Some(slot.name.clone()),
                }],
                ..args.clone()
            };
            let Ok(Routed::Piece(aim)) = route(&one, catalog, ceilings) else {
                return None;
            };
            // A set is planned and assembled by PolyWright around its own
            // block's run, never a worker's.
            if aim.block().is_some() {
                return None;
            }
            if !aims.contains(&aim) {
                aims.push(aim);
            }
        }
    }
    let kind = aims.first().map(|aim| aim.kind.clone());
    let one_kind = aims.iter().all(|aim| Some(&aim.kind) == kind.as_ref());
    (aims.len() > 1 && one_kind).then_some(aims)
}

/// The blueprint `answer` carries, when it is a JSON object whose
/// `manifest` is text.
pub(crate) fn manifest_in(answer: &str) -> Option<String> {
    let read: Value = serde_json::from_str(answer.trim()).ok()?;
    read["manifest"].as_str().map(str::to_owned)
}

/// The pieces `aims` in a sentence: `shot.frame and shot.sound`.
pub(crate) fn said(aims: &[Aim]) -> String {
    let said: Vec<String> = aims.iter().map(Aim::said).collect();
    match said.as_slice() {
        [] => String::new(),
        [only] => only.clone(),
        [head @ .., last] => format!("{} and {last}", head.join(", ")),
    }
}

/// What is wrong with an answer that carries no blueprint for an agent
/// that makes `aims`, which one block can't make.
pub(crate) fn needs_blueprint(aims: &[Aim]) -> String {
    format!(
        "the agent makes {}, and a block hands back one file: `manifest` is its own blueprint, \
         written as `own` says, whose stages hand each piece to a block, and `blueprint` is its \
         name",
        said(aims)
    )
}

/// What the agent the maker writes a blueprint for must be: the pieces it
/// makes, and the id and name it was proposed under, when it was.
pub(crate) struct Wanted<'a> {
    /// The pieces it makes, all of one kind.
    pub(crate) aims: &'a [Aim],
    /// The id and name it was proposed under.
    pub(crate) named: Option<(&'a str, &'a str)>,
}

/// What a blueprint is held to beyond the project's kinds: the project's
/// prefix, the blueprints its stages may hand work to, and Leviath's own
/// check.
pub(crate) struct Machine<'a> {
    /// What the name of each of the project's own blueprints starts with.
    pub(crate) prefix: &'a str,
    /// The blocks and the project's own agents a stage may hand work to.
    pub(crate) workers: &'a [String],
    /// What Leviath refuses a rendered blueprint for.
    pub(crate) leviath: &'a dyn Fn(&ShippedBlueprint) -> Vec<String>,
}

/// The agent's id and name, and what is wrong with them and its
/// description, as for any agent the maker sets up.
fn named<'a>(
    written: &'a Written,
    wanted: &Wanted<'a>,
    held: &Held<'_>,
    problems: &mut Vec<String>,
) -> (&'a str, &'a str) {
    let (id, name) = match wanted.named {
        Some(named) => named,
        None => (written.id.trim(), written.name.trim()),
    };
    if let Some(problem) = (held.id_problem)(id) {
        problems.push(problem);
    } else if wanted.named.is_none() && held.graphs.iter().any(|saved| saved == id) {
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
    (id, name)
}

/// The hookup `written` wires for the blueprint `shape` describes, as
/// `id` and `name`, for items of `kind`: each input from its piece, each
/// fixed one, each output on its piece. What can't be read is a problem.
fn wired(
    written: &Written,
    (id, name, kind): (&str, &str, &KindId),
    shape: &BlueprintShape,
    problems: &mut Vec<String>,
) -> Hookup {
    let mut hookup = Hookup::new(id, name, &shape.name, kind.clone());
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
        } else if let Some(value) = InputValue::from_json(value) {
            hookup.with.insert(input.clone(), value);
        }
    }
    for (output, at) in &written.outputs {
        match at.parse::<PieceRef>() {
            Ok(at) => {
                hookup.outputs.insert(output.clone(), at);
            }
            Err(why) => problems.push(format!("the output `{output}`: {why}")),
        }
    }
    hookup
}

/// What is wrong with where `hookup` lands its files, for an agent asked
/// to make `aims`: a file on a piece it wasn't asked to make, or a piece
/// it was asked to make that gets none.
fn landing_problems(hookup: &Hookup, aims: &[Aim]) -> Vec<String> {
    let wanted: Vec<PieceRef> = aims.iter().map(Aim::piece_ref).collect();
    let mut problems = Vec::new();
    for (output, at) in &hookup.outputs {
        if !wanted.contains(at) {
            problems.push(format!(
                "`{output}` lands on `{at}`, which the agent wasn't asked to make: it makes {}",
                said(aims)
            ));
        }
    }
    for (aim, at) in aims.iter().zip(&wanted) {
        if !hookup.outputs.values().any(|landed| landed == at) {
            problems.push(format!(
                "nothing lands on `{}`: declare the file that makes it in the blueprint's output \
                 stage, and land it there in `outputs`",
                aim.said()
            ));
        }
    }
    problems
}

/// The hookup and the blueprint the maker `answer`ed with, for the agent
/// `wanted` describes, in the project `held` and `machine` describe:
/// checked, with what names and types settle wired, and the blueprint as
/// it was written, to keep.
///
/// # Errors
///
/// Every problem with it, each a sentence that says what is valid.
pub(crate) fn blueprint_of(
    answer: &str,
    wanted: &Wanted<'_>,
    held: &Held<'_>,
    machine: &Machine<'_>,
) -> Result<(Hookup, String), Vec<String>> {
    let written: Written = serde_json::from_str(answer.trim()).map_err(|error| {
        vec![format!(
            "the answer doesn't read as a hookup ({error}): answer with one JSON object holding \
             id, name, description, for, blueprint, inputs, with, outputs and manifest"
        )]
    })?;
    let mut problems = Vec::new();
    let (id, name) = named(&written, wanted, held, &mut problems);
    let kind = &wanted.aims[0].kind;
    if KindId::new(written.for_kind.trim()).ok().as_ref() != Some(kind) {
        problems.push(format!(
            "`for` is `{}`, but the agent makes {}: `for` is `{kind}`",
            written.for_kind,
            said(wanted.aims)
        ));
    }
    let text = written.manifest.clone().unwrap_or_default();
    let file: Value = match toml::from_str::<toml::Table>(&text) {
        Ok(file) => serde_json::to_value(file).expect("TOML is always JSON"),
        Err(error) => {
            problems.push(format!(
                "`manifest` doesn't read as TOML ({}): it is the whole agent.toml, a \
                 `[blueprint]` table and a `[graph]` table",
                error.message().trim()
            ));
            return Err(problems);
        }
    };
    let blueprint = format!("{}{id}", machine.prefix);
    let allowed = Allowed {
        name: &blueprint,
        workers: machine.workers,
    };
    problems.extend(shape::problems(&file, &allowed));
    if written.blueprint.trim() != blueprint {
        problems.push(format!(
            "`blueprint` is `{}`: it is the name of the agent's own blueprint, `{blueprint}`",
            written.blueprint
        ));
    }
    if !problems.is_empty() {
        return Err(problems);
    }
    let shipped = render(&text, (id, name)).map_err(|why| vec![why])?;
    problems.extend((machine.leviath)(&shipped));
    let shape = BlueprintShape::of_graph(&shipped.name, &shipped.graph);
    let hookup = wired(&written, (id, name, kind), &shape, &mut problems);
    let hookup = complete(&hookup, &shape, held.catalog, held.registry);
    problems.extend(check(&hookup, &shape, held.catalog, held.registry));
    problems.extend(landing_problems(&hookup, wanted.aims));
    match problems.is_empty() {
        true => Ok((hookup, text)),
        false => Err(problems),
    }
}

/// What whoever asked is told when the maker's answers for the agent that
/// makes `aims` were refused every time, and its last was a blueprint of
/// its own or had to be: how often, what each answer had wrong, and what
/// a blueprint that holds looks like.
pub(crate) fn report_text(aims: &[Aim], refused: &[Vec<String>], workers: &[String]) -> String {
    let mut lines = vec![format!(
        "its answer was refused {} times: the agent maker's first answer, and each answer it \
         gave after it was told what was wrong. It was to make {} with a blueprint of its own.",
        refused.len(),
        said(aims)
    )];
    for (n, problems) in refused.iter().enumerate() {
        lines.push(format!(
            "Answer {} was refused for:\n- {}",
            n + 1,
            problems.join("\n- ")
        ));
    }
    lines.push(format!(
        "A blueprint that holds is named the project's prefix followed by the agent's id, has 1 \
         to {} stages that each name a role and no model, hands work only to {} from fan-out \
         stages that set `max_items` and `max_attempts`, runs no shell and writes no file, takes \
         text and paths as its inputs, declares each file it makes in an output stage, and lands \
         one on each of {}.",
        shape::MAX_STAGES,
        listing(workers, "nothing"),
        said(aims)
    ));
    lines.join("\n")
}

#[cfg(test)]
mod tests;
