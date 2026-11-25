//! The panel builder: the graph that arranges one panel for a request. Not
//! dispatchable: the Project Agent's `set_panel` with a `request` starts
//! it, and so does a person asking for a panel ("New panel").
//!
//! It is one output stage that reads its regions and calls nothing else.
//! The three regions every run shares ([`FIXED`]) are seeded here, so they
//! are the same text in every project and are sent first: [`ROLE`], then
//! the arrangement language and the components it chooses between, both
//! made from the described components ([`panel_spec::arrange`]). The
//! project's regions ([`OF_PROJECT`]) and the run's ([`OF_RUN`]) are
//! inputs, filled by whoever starts it. Its answer is held to the
//! arrangement's own schema, and PolyWright compiles it.

use polywright_backend::SpecialistDefinition;
use serde_json::Value;

use crate::PANEL_BUILDER_ID;

/// The panel builder's graph, as written.
const PANEL_BUILDER: &str = include_str!("graphs/panel_builder.toml");

/// The regions that are the same in every project, in the order they are
/// sent: what the builder does, the arrangement language, and the
/// components it chooses between.
pub const FIXED: [&str; 3] = ["role", "format", "components"];

/// The regions that change with the project, sent next: its manifest, its
/// kinds, its agents and commands, and the panels it has.
pub const OF_PROJECT: [&str; 4] = ["project", KINDS, AGENTS, PANELS];

/// The regions that change with the run, sent last: the arrangement being
/// changed, what is asked, and what compiling the last answer found.
pub const OF_RUN: [&str; 3] = [CURRENT, REQUEST, PROBLEMS];

/// The input that holds the project's kinds.
pub const KINDS: &str = "kinds";
/// The input that holds the project's agents and commands.
pub const AGENTS: &str = "agents";
/// The input that holds the panels the project has.
pub const PANELS: &str = "panels";
/// The input that holds the arrangement being changed, given only when
/// one is.
pub const CURRENT: &str = "current";
/// The input that holds what is asked. The one it must be given.
pub const REQUEST: &str = "request";
/// The input that holds what compiling its last answer found, given only
/// on its second try.
pub const PROBLEMS: &str = "problems";

/// The panel builder's `role` region: what a panel is and what it is
/// asked to decide. The same in every project.
pub const ROLE: &str = "\
You arrange one panel of a PolyWright project.

A project keeps kinds of things (a movie's beats and frames, a game's levels, a review's \
sources), each kind a list of pieces: a title, a status, a picture, a script. A panel is a tab \
of the workspace that shows some of those kinds: lists of their items, and the pieces of the \
item picked in a list, in areas that sit beside each other.

Every piece already has the component that draws it (`kinds` says which, after `->`), and \
buttons for the agents that make a shown piece are added for you. So you decide only this: \
which kinds the panel shows, how each list is shown, which pieces of an item are shown and in \
what order, and how the areas share the panel.

- Name only kinds, pieces, agents and commands that `kinds` and `agents` list, spelled exactly \
as they are there. Never invent one: when the request needs something the project lacks, \
arrange what it has.
- Prefer few areas. A list beside its item is a whole panel; add an area only when the \
request needs it.
- Leave `show` out to show every piece; name pieces only to show fewer or to order them.
- Keep to what the request asks. A panel in `panels` already shows what its line says: do not \
repeat one unless asked to.
- Give a new panel a short id (lowercase letters, digits and dashes) that no panel in \
`panels` has, a title of a few words, and a description of one sentence.
- When `current` is there, keep its id, and keep whatever the request does not ask to change.";

/// The panel builder, its fixed regions seeded and its answer held to
/// the arrangement's schema.
pub(crate) fn panel_builder() -> SpecialistDefinition {
    use panel_spec::arrange::{BUILDER_GROUPS, components_text, context::format_text};
    let mut definition = crate::specialists::specialist(
        PANEL_BUILDER_ID,
        "Panel builder",
        "Arranges one panel over the project's kinds for a request: which kinds it lists, which \
         pieces of the picked item it shows, and how its areas sit beside each other.",
        true,
        PANEL_BUILDER,
    );
    let graph = &mut definition.graph;
    let fixed = [
        ROLE.to_owned(),
        format_text(),
        components_text(&BUILDER_GROUPS),
    ];
    for (name, text) in FIXED.into_iter().zip(fixed) {
        crate::specialists::seed(graph, name, text);
    }
    crate::specialists::set_schema(graph, panel_spec::arrange::schema());
    definition
}

/// The text `graph`'s region `name` is seeded with; empty for a region
/// with no seed of its own, which an input fills.
pub fn seeded<'a>(graph: &'a Value, name: &str) -> &'a str {
    let regions = graph["layout"]["regions"].as_array();
    let mut regions = regions.into_iter().flatten();
    let region = regions.find(|region| region["name"] == name);
    region
        .and_then(|region| region["seed"]["literal"].as_str())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests;
