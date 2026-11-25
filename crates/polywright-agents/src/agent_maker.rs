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
//! those. The older agent creator (`graphs/agent_creator.toml`), which
//! writes a whole graph, still makes every agent no one block serves.

use polywright_backend::SpecialistDefinition;
use serde_json::{Value, json};

use crate::AGENT_MAKER_ID;
use crate::blocks::{self, Block};

/// The agent maker's graph, as written.
const AGENT_MAKER: &str = include_str!("graphs/agent_maker.toml");

/// The regions that are the same in every project, in the order they are
/// sent: what the maker does, and the blocks it chooses between.
pub const FIXED: [&str; 2] = ["role", BLOCKS];

/// The regions that change with the project, sent next: its manifest, its
/// kinds and the agents it has.
pub const OF_PROJECT: [&str; 3] = ["project", KINDS, AGENTS];

/// The regions that change with the run, sent last: the agent asked for,
/// and what was wrong with the last answer.
pub const OF_RUN: [&str; 2] = [REQUEST, REFUSED];

/// The region that holds the blocks an agent can be.
pub const BLOCKS: &str = "blocks";
/// The input that holds the project's kinds, each a list of pieces.
pub const KINDS: &str = "kinds";
/// The input that holds the agents the project has.
pub const AGENTS: &str = "agents";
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
the agent makes, such as {\"image\": \"frame.picture\"}. Nothing else lands, so name nothing \
else.
- `inputs`: for each input of the block a piece should fill, the piece, such as \
{\"task\": \"frame.shot\", \"references\": \"frame.cast.portrait\"}. Leave an input out when \
no piece fits it: never invent one.
- `with`: the inputs that are the same on every run. Always `instructions`: the agent's \
standing instructions, written for this project in a few concrete sentences: the look, voice \
or style to keep, what must stay the same from item to item, what the user asked for, and \
what to avoid. Leave out sizes, lengths and formats (the piece's own spec carries them) and \
anything an input already brings.

A piece is written one of three ways, each starting with the `for` kind:

- `kind.piece`: a piece of the picked item itself, such as `frame.shot`.
- `kind.link.piece`: that piece of the items the picked one links to through its link, such \
as `frame.cast.portrait`. A link to many items gives a list.
- `kind<other.piece`: that piece of every `other` item that links to the picked one, in \
their order, such as `beat<frame.picture`. It is always a list.

What a piece holds must fit the input (`kinds` says what each holds): a text input takes \
one text piece; a file input one file piece of a type it accepts; a list of files takes a \
piece of many linked items, or a piece that keeps many files.

- `task` says what to make. Wire it to the piece that says it (a frame's shot, a line's \
words) when there is one; left out, the words the agent is started with fill it.
- `context` takes one text piece the work should fit.
- The list inputs (`references`, `frames`) take the files of linked items the work must stay \
consistent with or is made from.
- `spec` and `note` are PolyWright's own: never wire them, and never set them.

Name only kinds, pieces and links that `kinds` lists, spelled exactly as they are there.";

/// The agent maker's `blocks` region: each block an agent that makes one
/// file piece can be ([`blocks::file_makers`]), as it describes itself.
pub fn blocks_text() -> String {
    blocks::describe_these(blocks::file_makers())
}

/// The schema the maker's answer is held to: a hookup as it is written
/// before PolyWright reads its pieces, its `blueprint` one of the blocks
/// in [`blocks_text`].
pub fn hookup_schema() -> Value {
    let text = |says: &str| json!({ "type": "string", "description": says });
    let pieces = |says: &str| {
        json!({
            "type": "object",
            "description": says,
            "additionalProperties": { "type": "string" }
        })
    };
    let names: Vec<String> = blocks::file_makers()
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
            "blueprint": {
                "type": "string",
                "description": "The block it is a hookup of.",
                "enum": names
            },
            "inputs": pieces("The piece that fills each input, by the input's name."),
            "with": {
                "type": "object",
                "description": "The inputs that are the same on every run.",
                "properties": {
                    "instructions": text("Its standing instructions, for this project.")
                },
                "required": ["instructions"]
            },
            "outputs": pieces("The piece the block's file lands on, by the file's name.")
        },
        "required": [
            "id", "name", "description", "for", "blueprint", "inputs", "with", "outputs"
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
    for (name, text) in FIXED.into_iter().zip([ROLE.to_owned(), blocks_text()]) {
        crate::specialists::seed(graph, name, text);
    }
    crate::specialists::set_schema(graph, hookup_schema());
    definition
}

#[cfg(test)]
mod tests;
