//! An agent's whole definition as text, for power users: its file's fields
//! and its graph as one JSON document, the graph nested rather than held as
//! a string the way the file keeps it. What they write is read back into
//! the draft, and goes through the same check as any change.

use polywright_core::specialist::ProjectSpecialist;
use serde_json::Value;

/// `agent` as the definition editor shows it: pretty JSON, its graph
/// nested.
pub(crate) fn definition_text(agent: &ProjectSpecialist) -> String {
    let mut value = serde_json::to_value(agent).expect("an agent is JSON");
    value["graph"] = agent.graph.clone();
    serde_json::to_string_pretty(&value).expect("JSON writes")
}

/// The agent `text` defines, as the agent `id`, or what is wrong with it
/// in words the user can act on.
pub(crate) fn parse_definition(text: &str, id: &str) -> Result<ProjectSpecialist, String> {
    let mut value: Value = serde_json::from_str(text).map_err(|error| {
        format!(
            "Line {}, column {}: {}.",
            error.line(),
            error.column(),
            plain_error(&error.to_string())
        )
    })?;
    let Some(table) = value.as_object_mut() else {
        return Err("The definition is a JSON object, in braces.".to_string());
    };
    // The file keeps the graph as JSON text.
    let graph = table.remove("graph").unwrap_or(Value::Null);
    table.insert("graph".to_string(), Value::String(graph.to_string()));
    let agent: ProjectSpecialist = serde_json::from_value(value)
        .map_err(|error| format!("{}.", plain_error(&error.to_string())))?;
    if agent.id != id {
        return Err(format!(
            "Its id names its file, so it stays \"{id}\" here. Ask the Project Agent for a new \
             agent instead."
        ));
    }
    Ok(agent)
}

/// A JSON reader's error without where it was, which the caller says.
fn plain_error(error: &str) -> String {
    let error = error.split(" at line ").next().unwrap_or(error);
    crate::views::agents::words::sentence(error)
}

#[cfg(test)]
mod tests;
