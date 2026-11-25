//! The shape a blueprint the agent maker writes must keep
//! ([`polywright_agents::agent_maker::OWN_ROLE`]), checked in code before
//! Leviath reads it. Each rule refuses with a sentence that says what is
//! wrong and what is valid; none rewrites anything.
//!
//! | Rule | Why |
//! |---|---|
//! | `[blueprint] name` is the project's prefix and the agent's id | one blueprint per name on the machine, so projects never collide |
//! | 1 to [`MAX_STAGES`] stages | a short blueprint that hands its work to blocks |
//! | each stage names a [`ROLES`] role and no model | models are PolyWright's to pick, as for a block |
//! | tools only from [`TOOLS`], the `context_` and `ask_user_` tools | no shell and no file written |
//! | fan-out workers only blocks or the project's own agents, `max_items` and `max_attempts` set | every hand-off is declared, checked and capped |
//! | a `spawn_agent` stage waits for its children, and raw graphs are denied | a child is never a graph the model wrote |
//! | no MCP server, dependency, write path, safe command or seed but literal text, and `tool_permissions` only deny | nothing runs that a block wouldn't |
//! | inputs only text and paths, or lists of them | a file reaches a worker as a path |
//! | an output stage declares the files the agent makes | what lands is declared |

use serde_json::Value;

/// The most stages an agent's own blueprint has.
pub(crate) const MAX_STAGES: usize = 5;

/// The roles a stage of an agent's own blueprint may name.
pub(crate) const ROLES: [&str; 6] = ["defined", "open", "review", "design", "vision", "fast"];

/// The tools a stage of an agent's own blueprint may name, beside the
/// `context_` and `ask_user_` tools.
pub(crate) const TOOLS: [&str; 3] = ["fan_out", "spawn_agent", "submit_output"];

/// The one `context_` tool it may not name: it writes a file.
const EXPORT: &str = "context_export";

/// The input types it may declare, alone or as a list's item.
const INPUT_KINDS: [&str; 2] = ["text", "path"];

/// What the blueprint an agent maker wrote is held to: its name, and the
/// blueprints its stages may hand work to.
pub(crate) struct Allowed<'a> {
    /// The name it must have: the project's prefix and the agent's id.
    pub(crate) name: &'a str,
    /// The blocks and the project's own agents its workers may name.
    pub(crate) workers: &'a [String],
}

/// `value` as text; nothing for a value that is not.
fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

/// Whether `tool` is one a stage may name.
fn allowed_tool(tool: &str) -> bool {
    let context = tool.starts_with("context_") && tool != EXPORT;
    TOOLS.contains(&tool) || context || tool.starts_with("ask_user_")
}

/// What is wrong with the input `input` declares, if anything.
fn input_problem(input: &Value) -> Option<String> {
    let name = text(&input["name"]);
    let kind = |declared: &Value| -> String {
        let kind = declared.as_str().or_else(|| declared["kind"].as_str());
        kind.unwrap_or_default().to_owned()
    };
    let declared = &input["type"];
    let mut said = kind(declared);
    if said == "list" {
        said = kind(&declared["item"]);
    }
    (!INPUT_KINDS.contains(&said.as_str())).then(|| {
        format!(
            "the input `{name}` {}: an agent's own blueprint takes text and paths of the \
             working directory, or lists of them; for a file, declare a path \
             (`{{ kind = \"path\", names = \"file\", must_exist = true }}`), which a file piece \
             fills",
            match said.as_str() {
                "" => "declares no type".to_owned(),
                said => format!("is of type `{said}`"),
            }
        )
    })
}

/// What is wrong with how the stage `stage` hands work out, given what
/// `allowed` lets it name.
fn fan_out_problems(stage: &Value, allowed: &Allowed<'_>) -> Vec<String> {
    let name = text(&stage["name"]);
    let fan_out = &stage["mode"]["fan_out"];
    let mut problems = Vec::new();
    if !fan_out.is_object() {
        return problems;
    }
    let workers = fan_out["workers_available"]
        .as_array()
        .into_iter()
        .flatten();
    for worker in workers {
        let named = text(&worker["blueprint"])
            .split('@')
            .next()
            .unwrap_or_default();
        if allowed.workers.iter().any(|known| known == named) {
            continue;
        }
        let what = match named {
            "" => "a worker that names no blueprint".to_owned(),
            named => format!("`{named}`"),
        };
        problems.push(format!(
            "the stage `{name}` hands work to {what}: a worker names one of these by \
             `blueprint`: {}",
            allowed.workers.join(", ")
        ));
    }
    for key in ["max_items", "max_attempts"] {
        if fan_out.get(key).is_none() {
            problems.push(format!(
                "the fan-out of the stage `{name}` sets no `{key}`: set it, so the work it hands \
                 out is capped"
            ));
        }
    }
    problems
}

/// What is wrong with the stage `stage` of the blueprint `graph`.
fn stage_problems(stage: &Value, graph: &Value, allowed: &Allowed<'_>) -> Vec<String> {
    let name = text(&stage["name"]);
    let mut problems = Vec::new();
    let role = text(&stage["model_role"]);
    let models = stage["model"]["models"].as_array().is_some();
    if models || !ROLES.contains(&role) {
        problems.push(format!(
            "the stage `{name}` {}: a stage names its `model_role`, one of {}, and never a model",
            match (models, role) {
                (true, _) => "names its models".to_owned(),
                (false, "") => "names no `model_role`".to_owned(),
                (false, role) => format!("names the role `{role}`"),
            },
            ROLES.join(", ")
        ));
    }
    let tools = stage["tools"].as_array().into_iter().flatten();
    let tools: Vec<&str> = tools.map(text).collect();
    for tool in tools.iter().filter(|tool| !allowed_tool(tool)) {
        problems.push(format!(
            "the stage `{name}` names the tool `{tool}`: a stage's tools are only fan_out, \
             spawn_agent, submit_output, the context_ tools but context_export, and the \
             ask_user_ tools"
        ));
    }
    if tools.contains(&"spawn_agent") {
        if stage["requires_children"] != true {
            problems.push(format!(
                "the stage `{name}` spawns agents and doesn't wait for them: set \
                 `requires_children = true`"
            ));
        }
        if graph["tool_permissions"]["spawn_raw_graph"] != "deny" {
            problems.push(format!(
                "the stage `{name}` spawns agents, and a raw graph could be one of them: set \
                 `spawn_raw_graph = \"deny\"` in `[graph] tool_permissions`"
            ));
        }
    }
    problems.extend(fan_out_problems(stage, allowed));
    problems
}

/// What is wrong with what the blueprint `graph` asks of the machine: MCP
/// servers, dependencies, paths written, commands, seeds and permissions.
fn machine_problems(graph: &Value) -> Vec<String> {
    let mut problems = Vec::new();
    let asked = |key: &str| {
        let value = &graph[key];
        !value.is_null() && value.as_array().is_none_or(|listed| !listed.is_empty())
    };
    for (key, what) in [
        ("mcp_servers", "an MCP server"),
        ("dependencies", "a dependency"),
        ("write_paths", "a path to write"),
        ("safe_commands", "commands"),
        ("sandbox", "a sandbox"),
    ] {
        if asked(key) {
            problems.push(format!(
                "`[graph] {key}` asks for {what}: an agent's own blueprint runs nothing and \
                 writes no file; leave it out"
            ));
        }
    }
    let permissions = graph["tool_permissions"].as_object().into_iter().flatten();
    for (tool, said) in permissions.filter(|(_, said)| *said != "deny") {
        problems.push(format!(
            "`tool_permissions` says `{tool} = {said}`: it may only say `deny`"
        ));
    }
    let regions = graph["layout"]["regions"].as_array().into_iter().flatten();
    for region in regions {
        let seed = &region["seed"];
        if !seed.is_null() && seed.get("literal").is_none() {
            problems.push(format!(
                "the region `{}` is seeded with something other than text: a region is seeded \
                 only with `{{ literal = \"...\" }}`, or not at all",
                text(&region["name"])
            ));
        }
    }
    problems
}

/// Every way `file` (the blueprint the agent maker wrote, read from TOML)
/// breaks the shape `allowed` and the rules above hold it to, each a
/// sentence that says what is valid. Empty when it keeps them.
pub(crate) fn problems(file: &Value, allowed: &Allowed<'_>) -> Vec<String> {
    let mut problems = Vec::new();
    let name = text(&file["blueprint"]["name"]);
    if name != allowed.name {
        let said = match name {
            "" => "`[blueprint]` has no `name`".to_owned(),
            name => format!("`[blueprint] name` is `{name}`"),
        };
        problems.push(format!(
            "{said}: it is `prefix` followed by the agent's id, `{}`, and `blueprint` says the same",
            allowed.name
        ));
    }
    let graph = &file["graph"];
    let stages = graph["stages"].as_array().map_or(&[][..], Vec::as_slice);
    if stages.is_empty() || stages.len() > MAX_STAGES {
        problems.push(format!(
            "it has {} stages: an agent's own blueprint has 1 to {MAX_STAGES}, each handing \
             work to blocks, deciding or handing back",
            stages.len()
        ));
    }
    for stage in stages {
        problems.extend(stage_problems(stage, graph, allowed));
    }
    problems.extend(machine_problems(graph));
    let inputs = graph["inputs"].as_array().into_iter().flatten();
    problems.extend(inputs.filter_map(input_problem));
    let declares = |stage: &Value| {
        let artifacts = stage["output"]["artifacts"].as_array();
        stage["mode"] == "output" && artifacts.is_some_and(|artifacts| !artifacts.is_empty())
    };
    if !stages.iter().any(declares) {
        problems.push(
            "no output stage declares a file: its last stage has `mode = \"output\"` and declares \
             each file the agent makes in `[graph.stages.output] artifacts`"
                .to_owned(),
        );
    }
    problems
}

#[cfg(test)]
mod tests;
