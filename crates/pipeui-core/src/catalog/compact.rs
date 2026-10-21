//! A JSON Schema written short, for the guide: `{a, b?: string, c: x|y,
//! d: [number]}`, a field marked `?` optional, `a|b` one of them, `[T]` a
//! list, and a schema's `$defs` after it as `name = shape`.

use serde_json::Value;

/// `schema` written short.
pub(super) fn shape(schema: &Value) -> String {
    let mut text = render(schema);
    let defs = schema.get("$defs").and_then(Value::as_object);
    for (name, def) in defs.into_iter().flatten() {
        text.push_str(&format!("; {name} = {}", render(def)));
    }
    text
}

/// One schema node written short.
fn render(node: &Value) -> String {
    if let Some(name) = node.get("$ref").and_then(Value::as_str) {
        return name.rsplit('/').next().unwrap_or(name).to_owned();
    }
    if let Some(value) = node.get("const") {
        return scalar(value);
    }
    if let Some(allowed) = node.get("enum").and_then(Value::as_array) {
        return allowed.iter().map(scalar).collect::<Vec<_>>().join("|");
    }
    if let Some(choices) = node.get("oneOf").and_then(Value::as_array) {
        return choices.iter().map(render).collect::<Vec<_>>().join(" | ");
    }
    if let Some(properties) = node.get("properties").and_then(Value::as_object) {
        let required: Vec<&str> = node
            .get("required")
            .and_then(Value::as_array)
            .map(|list| list.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let fields: Vec<String> = properties
            .iter()
            .map(|(name, field)| {
                let optional = if required.contains(&name.as_str()) {
                    ""
                } else {
                    "?"
                };
                format!("{name}{optional}: {}", render(field))
            })
            .collect();
        return format!("{{{}}}", fields.join(", "));
    }
    let types: Vec<&str> = match node.get("type") {
        Some(Value::String(one)) => vec![one.as_str()],
        Some(Value::Array(many)) => many.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    if types.is_empty() {
        return "any".to_owned();
    }
    types
        .iter()
        .map(|name| match *name {
            "array" => format!("[{}]", node.get("items").map_or("any".to_owned(), render)),
            "boolean" => "bool".to_owned(),
            other => other.to_owned(),
        })
        .collect::<Vec<_>>()
        .join("|")
}

/// A literal: a string as itself, anything else as JSON.
fn scalar(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn schemas_read_short() {
        let schema = json!({
            "type": "object",
            "required": ["rows"],
            "properties": {
                "rows": {"type": "array", "items": {"type": ["object", "array"]}},
                "mode": {"enum": ["a", 1]},
                "on": {"type": "boolean"},
                "any": {},
                "list": {"type": "array"},
                "pick": {"oneOf": [{"const": "x"}, {"$ref": "#/$defs/item"}]}
            },
            "$defs": {"item": {"type": "string"}}
        });
        assert_eq!(
            shape(&schema),
            "{any?: any, list?: [any], mode?: a|1, on?: bool, pick?: x | item, rows: \
             [object|[any]]}; item = string"
        );
    }
}
