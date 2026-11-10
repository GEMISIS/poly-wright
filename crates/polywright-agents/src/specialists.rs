//! The specialists: Leviath run graphs, each installed as a blueprint and
//! started by name, or sent inline when a task adjusts its graph.
//!
//! Each graph is written in TOML beside this file, in the same format as a
//! Leviath blueprint's `[graph]` table, and embedded at compile time. An
//! inline graph has no directory of its own, so none of them names a file of
//! code or a script tool. Check one with the real CLI by prepending a
//! `[blueprint]` header (`name`, `version`) and running `lev validate <dir>`
//! against a throwaway `LEVIATH_HOME`.
//!
//! Each stage declares a `model_role` (`defined`, `open`, `review`, `design`,
//! `fast`; a review stage also names the stage it reviews) and its effort.
//! PolyWright fills each stage's `models` from its role at load time
//! ([`polywright_core::capability::roles::expand`]): the role's ranked bare
//! names, never a provider, and for a review the list with the reviewed
//! stage's maker last. The graph that leaves PolyWright holds no `model_role` key,
//! which Leviath would refuse. Leviath routes each name by the user's
//! provider order and handles any explicit `allow_user_default` policy.
//! PolyWright never rewrites a project specialist's declared list except to
//! append media fallbacks and re-partition a declared review stage.
//!
//! The stages that decide how the work goes (the panel designer's plan, the
//! coder's discover and plan, project setup's plan, the agent creator's
//! study, the conflict resolver's resolve and review, and the investigator
//! for a scope question) may ask the user with Leviath's `ask_user_choice`,
//! `ask_user_text` and `ask_user_confirm`, under the ask policy in their
//! prompts and the `autonomy` input: only what the inputs and the files
//! cannot answer, every one-way door, and the two-way doors the user's
//! autonomy says to ask about. Fan-out workers and the stages that build,
//! implement or report never ask.
//!
//! The panel designer plans which panels serve the project's jobs, then
//! fans out to one writer per panel, each a stage of its own graph, so
//! nothing has to be installed for it either. Its writers' answers and its
//! summary are checked against the schemas PolyWright adds here.
//!
//! Every output stage submits once and then ends its turn without a tool
//! call: a model that keeps calling `submit_output` would otherwise keep the
//! stage going until its iterations run out (Leviath #990). Stages may set
//! Leviath's provider-neutral `model.effort`; provider-specific request
//! extras are avoided because they can bind a model to one route rather than
//! the user's provider order.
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
use polywright_backend::tools::RESOLVE_FILE_STAGE;
use polywright_core::capability::roles::{self, StageRole};
use serde_json::{Value, json};

use crate::{
    AGENT_CREATOR_ID, BUG_FILER_ID, CODER_ID, CONFLICT_RESOLVER_ID, INVESTIGATOR_ID,
    LIMIT_SCOUT_ID, PANEL_DESIGNER_ID, PANEL_WRITER_STAGE, PROVIDER_SCOUT_ID, SCAFFOLDER_ID,
};

const CODER: &str = include_str!("graphs/coder.toml");
const INVESTIGATOR: &str = include_str!("graphs/investigator.toml");
const SCAFFOLDER: &str = include_str!("graphs/scaffolder.toml");
const AGENT_CREATOR: &str = include_str!("graphs/agent_creator.toml");
const PROVIDER_SCOUT: &str = include_str!("graphs/provider_scout.toml");
const LIMIT_SCOUT: &str = include_str!("graphs/limit_scout.toml");
const BUG_FILER: &str = include_str!("graphs/bug_filer.toml");
const CONFLICT_RESOLVER: &str = include_str!("graphs/conflict_resolver.toml");
const PANEL_DESIGNER: &str = include_str!("graphs/panel_designer.toml");

/// The agent creator. Its `examples` region is seeded with the
/// investigator's graph as JSON, and its output stage is held to the
/// `SpecialistDraft` schema PolyWright parses its answer into: Leviath
/// refuses a submission that is not one whole JSON object of that shape
/// (a stray `}`, a closing fence, a missing field) back to the creator,
/// before PolyWright's own check (`check_design`) sees it. Its fix stage
/// ([`crate::model_tools::FIX_STAGE`]) answers in the same shape.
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
    let example = raw_graph(INVESTIGATOR).to_string();
    seed(&mut definition.graph, "examples", example);
    seed(&mut definition.graph, "roles", roles::table().words());
    set_schema(&mut definition.graph, crate::tools::specialist_draft());
    stage(&mut definition.graph, crate::model_tools::FIX_STAGE)["output"]["schema"] =
        crate::tools::specialist_draft();
    definition
}

/// The panel designer: its plan stage decides which panels serve which
/// jobs, and one writer per panel writes its spec through the context
/// tools. Its `guide` region is seeded with the panel format
/// ([`crate::guide::panel_guide`]); its writers answer with `{id, title}`
/// and its summary with a `PanelsDesigned`.
fn panel_designer() -> SpecialistDefinition {
    let mut definition = specialist(
        PANEL_DESIGNER_ID,
        "Panel designer",
        "Designs this project's workspace panels and writes them in parallel, one writer per \
         panel: plans which panels serve the project's jobs, then writes each one's spec, bound \
         to the project's real items, checked and looked at before it is kept. Give it what to \
         make: the starting panels, or one panel the user asked for, with what it should show.",
        false,
        PANEL_DESIGNER,
    );
    seed(&mut definition.graph, "guide", crate::guide::panel_guide());
    stage(&mut definition.graph, PANEL_WRITER_STAGE)["output"]["schema"] =
        crate::panels::panel_written();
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

/// The limit scout. Its output stage's schema is the `LimitReport`
/// PolyWright parses its answer into.
pub(crate) fn limit_scout() -> SpecialistDefinition {
    let mut definition = specialist(
        LIMIT_SCOUT_ID,
        "Limit scout",
        "Looks up, with the user's consent to web research, the most audio or video one media \
         model makes per request, in the provider's own documentation first, and hands back the \
         length with the page that says so, or that no page says it.",
        true,
        LIMIT_SCOUT,
    );
    set_schema(&mut definition.graph, limit_report());
    definition
}

/// The limit scout's answer: a `LimitReport`.
pub(crate) fn limit_report() -> Value {
    json!({
        "type": "object",
        "properties": {
            "model": {
                "type": "string",
                "description": "The bare model name the task gave, exactly."
            },
            "seconds": {
                "type": "number",
                "exclusiveMinimum": 0,
                "description": "The most audio or video it makes per request, in seconds; left out when no page states it (unknown)."
            },
            "source_url": {
                "type": "string",
                "description": "The page that states it, the provider's own documentation first; empty when unknown."
            },
            "confidence": {
                "type": "string",
                "enum": ["high", "medium", "low"],
                "description": "high: the provider's own documentation. medium: a gateway's model page or another primary source. low: anything else."
            },
            "notes": {
                "type": "string",
                "description": "One short sentence when the limit depends on the plan, mode or endpoint; else empty."
            }
        },
        "required": ["model", "source_url", "confidence", "notes"],
        "additionalProperties": false
    })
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

/// The coder, its summary held to a `CodeReport`, which PolyWright reads
/// and shows.
fn coder(mut definition: SpecialistDefinition) -> SpecialistDefinition {
    use polywright_core::report::{CodeReport, WHOLE_IN_CONTENT};
    set_schema(&mut definition.graph, CodeReport::schema());
    let output = definition.graph["stages"]
        .as_array_mut()
        .into_iter()
        .flatten()
        .find(|stage| stage["mode"] == "output")
        .expect("the coder has an output stage");
    output["output"]["instructions"] = json!(format!(
        "{WHOLE_IN_CONTENT} At most about 250 words in all. PolyWright reads its fields and \
         shows them to the user."
    ));
    output["output"]["example"] = json!(CodeReport::example());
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
        coder(specialist(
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
        )),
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
             for any kind of project: its toolchain's configuration and at most a hello-world \
             entry point, with a README when it helps and, for software with tests, a test \
             command that passes; never content. Then it reports what it set up. Only for \
             setting up a project, not for later work. Each shell command it runs, such as an \
             install or a check command, waits for the user to approve it.",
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
    let (graph, roles) = graph(source);
    SpecialistDefinition {
        id: id.to_string(),
        name: name.to_string(),
        description: description.to_string(),
        read_only,
        graph,
        roles,
    }
}

/// The JSON form of the `[graph]` table in `source`, as written: stages
/// still carry their `role`.
fn raw_graph(source: &str) -> Value {
    let mut file: Value = toml::from_str(source).expect("an embedded graph is valid TOML");
    file["graph"].take()
}

/// The `[graph]` table in `source` with every stage's role expanded into its
/// models, and the roles it had.
fn graph(source: &str) -> (Value, Vec<StageRole>) {
    let mut graph = raw_graph(source);
    let roles = roles::expand(&mut graph).expect("an embedded graph's roles expand");
    (graph, roles)
}
