//! The agent maker: the graph that sets one project agent up as a hookup
//! of a block ([`polywright_core::hookup`]). Not dispatchable: the Project
//! Agent's `create_specialist` starts it, and so does accepting a proposed
//! structure, for each agent one block can serve.
//!
//! It is one output stage that reads its regions and calls nothing else.
//! The two regions every run shares ([`FIXED`]) are seeded here, so they
//! are the same text in every project and are sent first: [`ROLE`], which
//! says what a hookup is and how the answer is written, and the blocks an
//! agent can be ([`blocks_text`]), made from the blocks' own manifests. The
//! project's regions ([`OF_PROJECT`]) and the run's ([`OF_RUN`]) are
//! inputs, filled by whoever starts it. Its answer is held to
//! [`hookup_schema`], and PolyWright checks it against the project's kinds
//! and what the block declares.
//!
//! It names no model, region, tool or stage: the block it chooses owns
//! those. An agent that makes no piece (one that only reads the project,
//! or one that changes its files) needs no maker: PolyWright hooks it up
//! to the text or code block itself.
//!
//! When one block can't do what was asked (the agent makes more than one
//! piece, or its work needs a step a block doesn't take, such as a check
//! against the project's rules and a redraw), the answer also holds a short
//! blueprint of the agent's own (`manifest`), whose stages hand the work to
//! blocks. [`OWN_ROLE`] says how one is written and the shape PolyWright
//! holds it to, with a whole example ([`EXAMPLE`]); [`own_text`] adds the
//! blocks only such a blueprint hands work to.

use polywright_backend::SpecialistDefinition;
use serde_json::{Value, json};

use crate::AGENT_MAKER_ID;
use crate::blocks::{self, Block};

/// The agent maker's graph, as written.
const AGENT_MAKER: &str = include_str!("graphs/agent_maker.toml");

/// A blueprint of an agent's own, as the maker is shown one: draw, check,
/// draw again when the check failed, hand back.
pub const EXAMPLE: &str = include_str!("graphs/own_example.toml");

/// The prefix the [`EXAMPLE`]'s name is written with, which an answer
/// writes as its project's `prefix`.
pub const EXAMPLE_PREFIX: &str = "polywright-example-000000-";

/// The regions that are the same in every project, in the order they are
/// sent: what the maker does, the blocks it chooses between, and how an
/// agent's own blueprint is written.
pub const FIXED: [&str; 3] = ["role", BLOCKS, OWN];

/// The regions that change with the project, sent next: its manifest, its
/// kinds, the agents it has and the prefix its own blueprints are named
/// with.
pub const OF_PROJECT: [&str; 4] = ["project", KINDS, AGENTS, PREFIX];

/// The regions that change with the run, sent last: the agent asked for,
/// and what was wrong with the last answer.
pub const OF_RUN: [&str; 2] = [REQUEST, REFUSED];

/// The region that holds the blocks an agent can be.
pub const BLOCKS: &str = "blocks";
/// The input that holds the project's kinds, each a list of pieces.
pub const KINDS: &str = "kinds";
/// The input that holds the agents the project has.
pub const AGENTS: &str = "agents";
/// The region that says how an agent's own blueprint is written.
pub const OWN: &str = "own";
/// The input that holds what the name of each of the project's own
/// blueprints starts with.
pub const PREFIX: &str = "prefix";
/// The input that holds the agent to set up. The one it must be given.
pub const REQUEST: &str = "request";
/// The region a refused answer's problems are delivered to when its run
/// is continued.
pub const REFUSED: &str = "refused";

/// The agent maker's `role` region: what a hookup is and how one is
/// written. The same in every project.
pub const ROLE: &str = "\
You set up one agent of a PolyWright project.

A project keeps kinds of things (a movie's beats and frames, a game's levels, a review's \
sources), each kind a list of pieces: a title, a summary, a picture, a clip. An agent makes \
one piece of one kind. It is started on one item, reads some of that item's pieces and of the \
items linked to it, and the file it makes lands on the piece.

An agent is not designed from scratch. It is a hookup of one block, a ready-made run \
PolyWright ships (`blocks` lists them): you choose the block, say which pieces fill its \
inputs, and write its standing instructions. The block owns its stages, tools, checks and \
models, so never name a model, a tool or a stage.

Answer with one JSON object:

{\"id\": \"...\", \"name\": \"...\", \"description\": \"...\", \"for\": \"...\", \
\"blueprint\": \"...\", \"inputs\": {...}, \"with\": {\"instructions\": \"...\"}, \
\"outputs\": {...}}

- `id`: short, lowercase letters, digits and dashes, saying what it does. When `request` gives \
an id and a name, use them exactly.
- `name`: two or three words.
- `description`: one sentence saying what it makes and from what. The Project Agent chooses \
between agents by it.
- `for`: the kind an item is picked from, which is the kind of the piece `request` says the \
agent makes.
- `blueprint`: one block's name, exactly as `blocks` heads it: the one whose description fits \
the piece. Where `kinds` says what a piece is made for, take the block made for that.
- `outputs`: the block's file, under the name `blocks` gives it, on the piece `request` says \
the agent makes, such as {\"image\": \"frame.picture\"}. A block whose answer is the piece it \
wrote (text, or a data file such as a map) lands it under the name `answer`, such as \
{\"answer\": \"level.map\"}. Nothing else lands, so name nothing else.
- `inputs`: for each input of the block pieces should fill, the pieces. Each input is a list \
of piece references, one or more, such as {\"task\": [\"frame.shot\"], \"references\": \
[\"frame.cast.portrait\", \"frame.set.picture\"]}. An input that takes one value names one \
piece; one that takes a list may name several, put together in the order given: name every \
linked kind's picture the work must stay consistent with. Leave an input out when no piece \
fits it: never invent one.
- `manifest`: null, for a hookup of one block. When one block can't do what `request` asks, \
this is the agent's own blueprint instead, written as `own` says.
- `with`: the inputs that are the same on every run. Always `instructions` (for a hookup of \
one block): the agent's standing instructions, written for this project in a few concrete sentences: the look, voice \
or style to keep, what must stay the same from item to item, what the user asked for, and \
what to avoid. Leave out sizes, lengths and formats (the piece's own spec carries them) and \
anything an input already brings.

A piece is written one of three ways, each starting with the `for` kind:

- `kind.piece`: a piece of the picked item itself, such as `frame.shot`.
- `kind.link.piece`: that piece of the items the picked one links to through its link, such \
as `frame.cast.portrait`. A link to many items gives a list.
- `kind<other.piece`: that piece of every `other` item that links to the picked one, in \
their order, such as `beat<frame.picture`. It is always a list.

Where a kind has a field and a file piece of the same name, the name alone is the field's; \
`:file` after it names the file piece, such as `tileset.tiles:file`. `kinds` says which pieces \
are written so.

What a piece holds must fit the input (`kinds` says what each holds): a text input takes \
one text piece; a file input one file piece of a type it accepts; a list of files takes a \
piece of many linked items, a piece that keeps many files, or one file piece, and a list of \
any of those. Only a list input takes several pieces.

- `task` says what to make. Wire it to the piece that says it (a frame's shot, a line's \
words) when there is one; left out, the words the agent is started with fill it.
- `context` takes one text piece the work should fit.
- The list inputs (`references`, `frames`) take the files of linked items the work must stay \
consistent with or is made from.
- `spec` and `note` are PolyWright's own: never wire them, and never set them.

Name only kinds, pieces and links that `kinds` lists, spelled exactly as they are there.";

/// The agent maker's `blocks` region: each block an agent that makes one
/// piece can be ([`blocks::piece_makers`]), as it describes itself.
pub fn blocks_text() -> String {
    blocks::describe_these(blocks::piece_makers())
}

/// The blocks a stage of an agent's own blueprint may hand work to: every
/// block but the one that changes the project's code, whose commands an
/// agent's own blueprint never runs, and the set blocks, around whose runs
/// PolyWright plans and assembles a set.
pub fn workers() -> Vec<&'static Block> {
    let one = |block: &&Block| block.id != blocks::MAKE_CODE_ID && block.workers().is_none();
    blocks::all().iter().filter(one).collect()
}

/// The agent maker's `own` region: [`OWN_ROLE`], with the [`EXAMPLE`]
/// and the blocks a stage may hand work to that `blocks` doesn't list.
pub fn own_text() -> String {
    let listed = blocks::piece_makers();
    let others = workers()
        .into_iter()
        .filter(|block| !listed.contains(block));
    format!(
        "{OWN_ROLE}\n\nAn example: the frame checker, which draws a frame, checks it and draws \
         it again when the check fails (its `prefix` is `{EXAMPLE_PREFIX}`):\n\n```toml\n{EXAMPLE}```\n\n\
         Besides the blocks `blocks` lists, a stage may hand work to these:\n\n{}",
        blocks::describe_these(others)
    )
}

/// How an agent's own blueprint is written, and the shape PolyWright holds
/// it to. The same in every project.
pub const OWN_ROLE: &str = "\
When one block can't do what `request` asks (the agent makes more than one piece, or its work \
needs a step no block takes, such as checking what was made against the project's rules and \
making it again), the agent gets a short blueprint of its own, whose stages hand the work to \
blocks. Write it whole, as the TOML text of an `agent.toml`, in `manifest`; `blueprint` is \
then its name. Prefer a hookup of one block whenever one does the job.

PolyWright checks the blueprint and refuses one that breaks any of these:

- `[blueprint]` has `name`, which is `prefix` followed by the agent's id, exactly, and \
`version` and `description`. `[graph]` holds the rest.
- At most 5 stages. Each names `model_role` (`fast` for a stage that hands work out or \
decides, `defined` for one that writes, `vision` for one that looks at pictures) and never a \
model.
- Work goes only to blocks, or to the project's own agents with blueprints of their own \
(`agents` says which): from a fan-out stage (`[graph.stages.mode.fan_out]`) whose \
`workers_available` each name one by `blueprint`, with `max_items` and `max_attempts` set; or \
from a stage with `spawn_agent` that sets `requires_children = true`, in a blueprint whose \
`[graph] tool_permissions` set `spawn_raw_graph = \"deny\"`. A worker's item carries no file: \
hand a block a file as a path of the working directory (`reference_paths`, `made_path`, \
`frame_paths`), which is where a worker's files are written.
- Tools are only `fan_out`, `spawn_agent`, `submit_output`, the `context_` tools but \
`context_export`, and the `ask_user_` tools. No shell, no file written, no MCP server, no \
dependency, no region seeded with anything but literal text, and `tool_permissions` only ever \
say `deny`.
- Its inputs are text or paths of the working directory (`{ kind = \"path\", names = \
\"file\", must_exist = true }`), or lists of them: a file piece fills a path input. `task` is \
text and required; `spec` and `note`, when declared, are PolyWright's own, as for a block.
- Its last stage is an output stage (`mode = \"output\"`) that declares each file the agent \
makes as an artifact (`[graph.stages.output] artifacts`, each with `name`, `mime_type` and \
`required`) and submits the files its workers handed back, which arrive as parts named \
`<item id>/<artifact>`. `outputs` lands each artifact on the piece of `request` it makes, \
and every piece `request` says it makes gets one.

`inputs` wires the blueprint's inputs to pieces exactly as for a block, and `with` may fix \
any of them.";

/// The schema the maker's answer is held to: a hookup as it is written
/// before PolyWright reads its pieces, its `blueprint` one of the blocks
/// in [`blocks_text`] or the name of the agent's own blueprint, written in
/// `manifest`.
///
/// It keeps to what strict structured-output modes take: no `anyOf`,
/// `oneOf`, `minItems` or `patternProperties`. Each input is always a
/// list of pieces, one or more; that a list is not empty, and that an
/// input of one value names one piece, PolyWright checks when it reads
/// the answer. The block's name is checked there too, and the refusal
/// lists the names that are valid.
pub fn hookup_schema() -> Value {
    let text = |says: &str| json!({ "type": "string", "description": says });
    let pieces = |says: &str| {
        json!({
            "type": "object",
            "description": says,
            "additionalProperties": { "type": "string" }
        })
    };
    let names: Vec<String> = blocks::piece_makers()
        .into_iter()
        .map(Block::blueprint_name)
        .collect();
    json!({
        "type": "object",
        "properties": {
            "id": text("The agent's id: lowercase letters, digits and dashes."),
            "name": text("Its name, in two or three words."),
            "description": text("What it makes and from what, in one sentence."),
            "for": text("The kind an item is picked from."),
            "blueprint": text(&format!(
                "The block it is a hookup of, one of {}; or, when `manifest` holds one, its \
                 own blueprint's name: `prefix` followed by its id.",
                names.join(", ")
            )),
            "inputs": {
                "type": "object",
                "description": "The pieces that fill each input, by the input's name: a list \
                    of piece references, one or more, put together in order.",
                "additionalProperties": { "type": "array", "items": { "type": "string" } }
            },
            "with": {
                "type": "object",
                "description": "The inputs that are the same on every run.",
                "properties": {
                    "instructions": text("Its standing instructions, for this project.")
                }
            },
            "outputs": pieces("The piece each file lands on, by the file's name."),
            "manifest": {
                "type": ["string", "null"],
                "description": "Null for a hookup of one block; else the agent's own \
                    blueprint, the whole agent.toml."
            }
        },
        "required": [
            "id", "name", "description", "for", "blueprint", "inputs", "with", "outputs",
            "manifest"
        ],
        "additionalProperties": false
    })
}

/// The agent maker, its fixed regions seeded and its answer held to the
/// hookup's schema.
pub(crate) fn agent_maker() -> SpecialistDefinition {
    let mut definition = crate::specialists::specialist(
        AGENT_MAKER_ID,
        "Agent maker",
        "Sets one project agent up as a hookup of a block: which block it is, which pieces \
         fill its inputs, its standing instructions, and the piece its file lands on.",
        true,
        AGENT_MAKER,
    );
    let graph = &mut definition.graph;
    let fixed = [ROLE.to_owned(), blocks_text(), own_text()];
    for (name, text) in FIXED.into_iter().zip(fixed) {
        crate::specialists::seed(graph, name, text);
    }
    crate::specialists::set_schema(graph, hookup_schema());
    definition
}

#[cfg(test)]
mod tests;
