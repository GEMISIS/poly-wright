//! `values@1`: an item's values file, the record the project's code reads
//! instead of PolyWright's own: one JSON object whose members are the
//! item's fields, each holding a value its field's schema takes.

use serde_json::Value;

use super::ContractError;

/// What is wrong with the values file `doc` of an item whose kind's fields
/// are `fields` (a fields schema with `properties`; `None` takes any
/// members): it must be an object, and each member a field, its value one
/// the field takes.
pub(super) fn check(doc: &Value, fields: Option<&Value>) -> Vec<ContractError> {
    let Some(members) = doc.as_object() else {
        return vec![
            ContractError::new(
                "",
                "a JSON object of the item's fields",
                crate::pointer::describe(doc),
            )
            .fix("write the values as one object, a member per field"),
        ];
    };
    let Some(properties) = fields.and_then(|fields| fields["properties"].as_object()) else {
        return Vec::new();
    };
    let mut errors = Vec::new();
    for (name, value) in members {
        let at = crate::pointer::push("", name);
        let Some(schema) = properties.get(name) else {
            let known: Vec<&str> = properties.keys().map(String::as_str).collect();
            errors.push(
                ContractError::new(
                    &at,
                    format!("one of the fields {}", known.join(", ")),
                    format!("{name:?}"),
                )
                .fix("keep only the item's fields in its values file"),
            );
            continue;
        };
        let found = crate::schema::validate(schema, value);
        errors.extend(
            super::from_schema(found, value)
                .into_iter()
                .map(|e| e.under(&at)),
        );
    }
    errors
}
