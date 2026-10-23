//! The specialists: Leviath run graphs sent inline with each task.
//!
//! Each graph is written in TOML beside this file, in the same format as a
//! Leviath blueprint's `[graph]` table, and embedded at compile time. An
//! inline graph has no directory of its own, so none of them names a file of
//! code or a script tool. Check one with the real CLI by prepending a
//! `[blueprint]` header (`name`, `version`) and running `lev validate <dir>`
//! against a throwaway `LEVIATH_HOME`.
//!
//! Stages name models and no provider, so Leviath starts each one on the
//! user's own provider preference (`default_provider`, `provider_order`,
//! `override_model`), as it does its bundled agents. The one exception is
//! Muse: at launch PolyWright puts Meta's own API ahead of the bare name
//! (`pin_meta`) when the user has Meta set up, so a gateway's relay never
//! comes first, and the bare name stays behind it as the fallback. Every
//! stage runs on Meta's `muse-spark-1.3` alone, with `allow_user_default = false`, so
//! Leviath never puts the user's own fallback model behind it: when Meta
//! cannot be reached, the stage fails plainly rather than running on another
//! vendor's model. No graph has a compaction model: Leviath runs one only on
//! the provider it names, which would bypass that preference.
//!
//! Each stage says whether its work is defined or open (`clarity`, see
//! [`polywright_core::capability::clarity`]): investigating, clarifying and
//! designing for an open ask are `open`, planning that is open only when the
//! task is says `by_task`, and carrying out specified work (implementing,
//! building, reporting, verifying) is `defined`. With the user's "Deeper
//! model for ambiguous work" on, PolyWright puts Meta's Muse Wonder in front
//! of Muse Spark on the open stages at launch, in code; the graphs never
//! name it, and Leviath never sees the marking.
//!
//! The stages that decide how the work goes (the panel planner's plan, the
//! coder's discover and plan, project setup's plan, the agent creator's
//! study, the conflict resolver's resolve and review, and the investigator
//! for a scope question) may ask the user with Leviath's `ask_user_choice`,
//! `ask_user_text` and `ask_user_confirm`, under the ask policy in their
//! prompts and the `autonomy` input: only what the inputs and the files
//! cannot answer, every one-way door, and the two-way doors the user's
//! autonomy says to ask about. Fan-out workers and the stages that build,
//! implement or report never ask.
//!
//! The panel designer is two graphs: the planner, which only reads and
//! hands back a brief per panel, and the builder, which fans out to one
//! worker per brief, each a stage of its own graph, so nothing has to be
//! installed for it either. Its builders' answers are checked against the
//! panel schema PolyWright adds here.
//!
//! Every output stage submits once and then ends its turn without a tool
//! call: a model that keeps calling `submit_output` would otherwise keep the
//! stage going until its iterations run out (Leviath #990). No stage sets a
//! provider's own parameters, such as a reasoning effort: they would bind it
//! to one route to Muse rather than the user's (Leviath #991).
//!
//! The conflict resolver fans out the same way when a landing leaves more
//! than two files that did not merge: one `resolve_file` worker per file.
//! It works in a fresh workspace holding the marked files, may write only
//! those (PolyWright puts back anything else), and answers with how it
//! settled each one, against schemas PolyWright adds here.
//!
//! An unattended task allows file writes and edits, never the shell, so every
//! shell command a coder or the project setup specialist runs asks the user.
//! Their stages say so: learn from files, batch the few commands they must
//! run (one test or check command, reused), say why before each, and never
//! work around a denial.

use polywright_backend::SpecialistDefinition;
use polywright_backend::tools::{PANEL_BUILDER_STAGE, RESOLVE_FILE_STAGE};
use serde_json::Value;

use crate::{
    AGENT_CREATOR_ID, BUG_FILER_ID, CODER_ID, CONFLICT_RESOLVER_ID, INVESTIGATOR_ID,
    PANEL_BUILDER_ID, PANEL_DESIGNER_ID, PROVIDER_SCOUT_ID, SCAFFOLDER_ID,
};

const CODER: &str = include_str!("graphs/coder.toml");
const INVESTIGATOR: &str = include_str!("graphs/investigator.toml");
const SCAFFOLDER: &str = include_str!("graphs/scaffolder.toml");
const AGENT_CREATOR: &str = include_str!("graphs/agent_creator.toml");
const PROVIDER_SCOUT: &str = include_str!("graphs/provider_scout.toml");
const BUG_FILER: &str = include_str!("graphs/bug_filer.toml");
const CONFLICT_RESOLVER: &str = include_str!("graphs/conflict_resolver.toml");
const PANEL_PLANNER: &str = include_str!("graphs/panel_planner.toml");
const PANEL_BUILDER: &str = include_str!("graphs/panel_builder.toml");

/// The agent creator. Its `examples` region is seeded with the
/// investigator's graph as JSON, and its output stage's schema is the
/// `SpecialistDraft` PolyWright parses its answer into.
pub(crate) fn agent_creator() -> SpecialistDefinition {
    let mut definition = specialist(
        AGENT_CREATOR_ID,
        "Agent creator",
        "Designs a specialist for this project when no built-in one fits the work: reads the \
         project, then hands back the specialist's definition and its run graph, in the \
         built-in graphs' conventions.",
        true,
        AGENT_CREATOR,
    );
    let example = graph(INVESTIGATOR).to_string();
    seed(&mut definition.graph, "examples", example);
    set_schema(&mut definition.graph, crate::tools::specialist_draft());
    definition
}

/// The panel designer, as the Project Agent dispatches it: the panel
/// planner's graph, which only reads and answers with a `PanelsPlanned`.
/// Its task then runs the [`panel_builder`] on the plan. Its `guide` region
/// is seeded with the panel format ([`crate::guide::panel_guide`]).
fn panel_designer() -> SpecialistDefinition {
    let mut definition = specialist(
        PANEL_DESIGNER_ID,
        "Panel designer",
        "Designs this project's workspace panels and builds them in parallel, one builder per \
         panel: plans which panels to make and how each works (graphs, tables, charts, \
         progress), then writes the docs and data files each one shows. Each panel joins the \
         workspace as soon as it is built. Give it what to make: the starting panels, or one \
         panel the user asked for, with what it should show.",
        false,
        PANEL_PLANNER,
    );
    seed(&mut definition.graph, "guide", crate::guide::panel_guide());
    set_schema(&mut definition.graph, crate::panels::panels_planned());
    definition
}

/// The panel builder, which a panel designer task runs on its plan. Its
/// `guide` region is seeded with the panel format
/// ([`crate::guide::panel_guide`]); its builders write each panel's file and
/// answer with its id, title and description, and its summary with a
/// `PanelsDesigned`.
pub(crate) fn panel_builder() -> SpecialistDefinition {
    let mut definition = specialist(
        PANEL_BUILDER_ID,
        "Panel builder",
        "Builds the panels the panel designer planned, one builder per panel, all at once, and \
         reports which were built.",
        false,
        PANEL_BUILDER,
    );
    seed(&mut definition.graph, "guide", crate::guide::panel_guide());
    stage(&mut definition.graph, PANEL_BUILDER_STAGE)["output"]["schema"] =
        crate::panels::panel_built();
    set_schema(&mut definition.graph, crate::panels::panels_designed());
    definition
}

/// Seed `graph`'s region `name` with `text`.
fn seed(graph: &mut Value, name: &str, text: String) {
    let region = graph["layout"]["regions"]
        .as_array_mut()
        .expect("a graph has regions")
        .iter_mut()
        .find(|region| region["name"] == name)
        .expect("the graph has the region");
    region["seed"]["literal"] = Value::String(text);
}

/// `graph`'s stage `name`.
fn stage<'a>(graph: &'a mut Value, name: &str) -> &'a mut Value {
    graph["stages"]
        .as_array_mut()
        .expect("a graph has stages")
        .iter_mut()
        .find(|stage| stage["name"] == name)
        .expect("the graph has the stage")
}

/// The provider scout. Its output stage's schema is the `ScoutReport`
/// PolyWright parses its answer into.
pub(crate) fn provider_scout() -> SpecialistDefinition {
    let mut definition = specialist(
        PROVIDER_SCOUT_ID,
        "Provider scout",
        "Researches the web, with the user's consent, for a model that handles some content, \
         and hands back one way to connect it: a provider the task runner knows, an \
         OpenAI-compatible endpoint, or as a last resort a provider script.",
        true,
        PROVIDER_SCOUT,
    );
    set_schema(&mut definition.graph, crate::tools::scout_report());
    definition
}

/// The bug filer. Its output stage's schema is the `BugFiled` PolyWright
/// parses its answer into; PolyWright adds the GitHub server's tools to its
/// `file` stage when it starts it.
pub(crate) fn bug_filer() -> SpecialistDefinition {
    let mut definition = specialist(
        BUG_FILER_ID,
        "Bug filer",
        "Files a bug report the user confirmed on PolyWright's GitHub repository, word for word, \
         through the GitHub server the user set up in the task runner, with the report's files in \
         a secret gist when it can make one, and hands back the issue's address.",
        true,
        BUG_FILER,
    );
    set_schema(&mut definition.graph, crate::tools::bug_filed());
    definition
}

/// The conflict resolver. Its workers answer with a `FileResolved` each,
/// and its output stage with the `ConflictsResolved` PolyWright parses its
/// answer into.
pub(crate) fn conflict_resolver() -> SpecialistDefinition {
    let mut definition = specialist(
        CONFLICT_RESOLVER_ID,
        "Conflict resolver",
        "Settles the files a finished task and the project both changed in ways that did not \
         merge: reads each side and why the task made its change, writes the merged file, and \
         says in a line why; a file it cannot settle is left for the user.",
        false,
        CONFLICT_RESOLVER,
    );
    stage(&mut definition.graph, RESOLVE_FILE_STAGE)["output"]["schema"] =
        crate::tools::file_resolved();
    set_schema(&mut definition.graph, crate::tools::conflicts_resolved());
    definition
}

/// Set the output schema of `graph`'s output stage.
pub(crate) fn set_schema(graph: &mut Value, schema: Value) {
    let output = graph["stages"]
        .as_array_mut()
        .expect("a graph has stages")
        .iter_mut()
        .find(|stage| stage["mode"] == "output")
        .expect("a graph has an output stage");
    output["output"]["schema"] = schema;
}

/// Every specialist, in the order the Project Agent sees them.
pub(crate) fn all() -> Vec<SpecialistDefinition> {
    vec![
        specialist(
            CODER_ID,
            "Coder",
            "Makes one bounded code change in its own copy of the project, adds or updates the tests that \
             prove it, runs them, and reports what changed, the files touched, the tests run and \
             any caveats. Give it one change with concrete acceptance criteria. If the change \
             needs a decision only the user can make, it asks them, and stops and reports the \
             decision if no answer comes. Each shell command it runs, such as its test \
             command, waits for the user to approve it.",
            false,
            CODER,
        ),
        specialist(
            INVESTIGATOR_ID,
            "Investigator",
            "Answers one question about the project by reading its files, with no shell and no \
             edits, and reports its findings with path:line references. Use it before asking the \
             user whenever the answer is in the files but takes more than a few reads to find.",
            true,
            INVESTIGATOR,
        ),
        specialist(
            SCAFFOLDER_ID,
            "Project setup",
            "Creates a new project's starting setup from accepted starting-setup instructions, \
             for any kind of project: the smallest useful setup, such as folders, templates, \
             checklists, scripts or configuration, with a README when it helps and, for \
             software with tests, a test command that passes. Then it reports what it set up. \
             Only for setting up a project, not for later work. Each shell command it runs, \
             such as an install or a check command, waits for the user to approve it.",
            false,
            SCAFFOLDER,
        ),
        panel_designer(),
    ]
}

pub(crate) fn specialist(
    id: &str,
    name: &str,
    description: &str,
    read_only: bool,
    source: &str,
) -> SpecialistDefinition {
    SpecialistDefinition {
        id: id.to_string(),
        name: name.to_string(),
        description: description.to_string(),
        read_only,
        graph: graph(source),
    }
}

/// The JSON form of the `[graph]` table in `source`.
fn graph(source: &str) -> Value {
    let mut file: Value = toml::from_str(source).expect("an embedded graph is valid TOML");
    file["graph"].take()
}
