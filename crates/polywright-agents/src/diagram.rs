//! Every built-in agent's graph, drawn.
//!
//! [`markdown`] renders one section per agent: its name and purpose, a
//! Mermaid `flowchart TD` of its stages and transitions, and a table of each
//! stage's role, effort and models in priority order. Everything comes from
//! the expanded graphs the catalog ships, and from the role table
//! ([`polywright_core::capability::roles::table`]), so it cannot drift from
//! what runs. GitHub and VS Code render the diagrams.
//!
//! Print it with `cargo xtask agents`.

use std::fmt::Write as _;

use polywright_backend::SpecialistDefinition;
use polywright_core::capability::roles::{self, Role, StageRole};
use serde_json::{Value, json};

/// Every built-in agent that runs a graph: the catalog's specialists and
/// the media reader (with no models, which it takes from the file's type).
pub fn agents() -> Vec<SpecialistDefinition> {
    let catalog = crate::catalog();
    let mut all = catalog.specialists;
    all.push(catalog.agent_creator);
    all.push(catalog.provider_scout);
    all.push(catalog.limit_scout);
    all.push(catalog.bug_filer);
    all.push(catalog.conflict_resolver);
    all.push(catalog.project_explorer);
    all.push(catalog.job_deriver);
    all.push(catalog.model_designer);
    all.push(catalog.panel_builder);
    all.push(catalog.agent_maker);
    all.push(crate::media_reader::media_reader(&[], json!({})));
    all
}

/// The stages of `graph`.
fn stages(graph: &Value) -> &[Value] {
    graph["stages"].as_array().map_or(&[], Vec::as_slice)
}

/// The edges of `graph`.
fn edges(graph: &Value) -> &[Value] {
    graph["edges"].as_array().map_or(&[], Vec::as_slice)
}

/// The string `value` holds under `key`.
fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

/// The models `stage` lists, in order.
fn models(stage: &Value) -> Vec<&str> {
    stage["model"]["models"]
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter_map(|entry| entry["model"].as_str())
        .collect()
}

/// The role `stage` runs as, if it names one.
fn role_of<'a>(roles: &'a [StageRole], stage: &Value) -> Option<&'a StageRole> {
    roles.iter().find(|role| role.stage == text(stage, "name"))
}

/// The role word of `stage`, or the media reader's note.
fn role_word(roles: &[StageRole], stage: &Value) -> &'static str {
    role_of(roles, stage).map_or("by file type", |role| role.role.word())
}

/// `stage`'s effort.
fn effort(stage: &Value) -> &str {
    stage["model"]["effort"].as_str().unwrap_or("default")
}

/// A Mermaid label: quoted, its quotes swapped out.
fn quoted(label: &str) -> String {
    format!("\"{}\"", label.replace('"', "'"))
}

/// The stage's node, by its index: its label, and its shape (a hexagon for
/// a review, a stadium for the output stage, a box otherwise).
fn node(index: usize, stage: &Value, roles: &[StageRole]) -> String {
    let mut label = format!(
        "{}<br/>{} · {}",
        text(stage, "name"),
        role_word(roles, stage),
        effort(stage)
    );
    let reviews = role_of(roles, stage).and_then(|role| role.reviews.as_deref());
    if let Some(reviewed) = reviews {
        let _ = write!(label, "<br/>reviews {reviewed}");
    }
    let label = quoted(&label);
    if reviews.is_some() {
        format!("s{index}{{{{{label}}}}}")
    } else if stage["mode"] == "output" {
        format!("s{index}([{label}])")
    } else {
        format!("s{index}[{label}]")
    }
}

/// The index of the stage called `wanted`.
fn index_of(graph: &Value, wanted: &str) -> Option<usize> {
    stages(graph)
        .iter()
        .position(|stage| text(stage, "name") == wanted)
}

/// An edge's arrow: solid for the way on, dotted for the ones taken when
/// the stage fails or runs out, labelled with its name and its condition.
fn arrow(edge: &Value) -> String {
    let mut label = text(edge, "name").to_string();
    let when = edge["when"].as_str();
    if let Some(when) = when {
        let _ = write!(label, " ({when})");
    }
    if edge.get("gate").is_some() {
        label.push_str(", gated");
    }
    let label = quoted(&label);
    match when {
        Some(_) => format!("-. {label} .->"),
        None => format!("-->|{label}|"),
    }
}

/// The Mermaid flowchart of `graph`: one node per stage, a subgraph for the
/// parallel workers, an arrow per edge and a thick one per fan-out.
fn flowchart(graph: &Value, roles: &[StageRole]) -> String {
    let mut out = String::from("flowchart TD\n");
    let is_worker = |stage: &Value| stage["allow_as_worker"] == true;
    for (index, stage) in stages(graph).iter().enumerate() {
        if !is_worker(stage) {
            let _ = writeln!(out, "    {}", node(index, stage, roles));
        }
    }
    if stages(graph).iter().any(is_worker) {
        out.push_str("    subgraph workers[\"parallel workers, one per item\"]\n");
        for (index, stage) in stages(graph).iter().enumerate() {
            if is_worker(stage) {
                let _ = writeln!(out, "        {}", node(index, stage, roles));
            }
        }
        out.push_str("    end\n");
    }
    for edge in edges(graph) {
        let from = index_of(graph, text(edge, "from"));
        let to = index_of(graph, text(edge, "to"));
        if let (Some(from), Some(to)) = (from, to) {
            let _ = writeln!(out, "    s{from} {} s{to}", arrow(edge));
        }
    }
    for (index, stage) in stages(graph).iter().enumerate() {
        let fan = &stage["mode"]["fan_out"];
        let merge = index_of(graph, text(fan, "merge_stage"));
        for worker in fan["workers_available"].as_array().into_iter().flatten() {
            let worker = index_of(graph, text(worker, "stage"));
            if let (Some(worker), Some(merge)) = (worker, merge) {
                let _ = writeln!(out, "    s{index} ==>|\"fan out\"| s{worker}");
                let _ = writeln!(out, "    s{worker} ==>|\"results\"| s{merge}");
            }
        }
    }
    out
}

/// The numbered models, best first, for a table cell.
fn priority(models: &[&str]) -> String {
    models
        .iter()
        .enumerate()
        .map(|(rank, model)| format!("{}. {model}", rank + 1))
        .collect::<Vec<_>>()
        .join(" → ")
}

/// The stage table of `graph`, and a note under it for each review stage.
fn table(graph: &Value, roles: &[StageRole]) -> String {
    let mut out = String::from(
        "| Stage | Role | Effort | Models in priority order |\n| --- | --- | --- | --- |\n",
    );
    let mut notes = String::new();
    for stage in stages(graph) {
        let listed = models(stage);
        let cell = if listed.is_empty() {
            "picked from the catalog by the file's type".to_string()
        } else {
            priority(&listed)
        };
        let _ = writeln!(
            out,
            "| {} | {} | {} | {cell} |",
            text(stage, "name"),
            role_word(roles, stage),
            effort(stage),
        );
        if let Some(reviewed) = role_of(roles, stage).and_then(|role| role.reviews.as_deref()) {
            let _ = writeln!(
                notes,
                "\n`{}` reviews `{reviewed}`: its list is shown as shipped and is re-ordered at \
                 dispatch so the first model's family differs from `{reviewed}`'s.",
                text(stage, "name")
            );
        }
    }
    out + &notes
}

/// What the Project Agent uses a role for, besides agent stages.
fn used_by(role: Role) -> &'static str {
    match role {
        Role::Chat => " Project Agent only, never an agent stage.",
        Role::Decide => " PolyWright's own code only, never an agent stage.",
        Role::Open => " The Project Agent also runs its setup interview on it.",
        Role::Vision => " The Project Agent also looks at its panels with it.",
        _ => "",
    }
}

/// The legend: each role, what it is for, and its models in order.
fn legend() -> String {
    let table = roles::table();
    let mut out = String::from("## The eight roles\n\n");
    for role in Role::ALL {
        let names = table.names(role);
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let _ = writeln!(
            out,
            "- **{}**: {}.{}\n  {}",
            role.word(),
            role.purpose(),
            used_by(role),
            priority(&names),
        );
    }
    out
}

/// One agent's section.
fn section(agent: &SpecialistDefinition) -> String {
    format!(
        "## {}\n\n{}\n\n```mermaid\n{}```\n\n{}",
        agent.name,
        agent.description,
        flowchart(&agent.graph, &agent.roles),
        table(&agent.graph, &agent.roles),
    )
}

/// Every built-in agent's graph as Markdown: a legend of the roles, then for
/// each agent its purpose, a Mermaid diagram and its stage table.
pub fn markdown() -> String {
    let mut out = String::from("# PolyWright's agents\n\n");
    out.push_str(&legend());
    for agent in agents() {
        out.push('\n');
        out.push_str(&section(&agent));
    }
    out
}

#[cfg(test)]
mod tests;
