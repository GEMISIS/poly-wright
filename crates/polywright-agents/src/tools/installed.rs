//! The `inputs` an agent installed in Leviath is dispatched with, on
//! `dispatch_specialist` and `follow_up_task`.

use serde_json::{Value, json};

/// The `inputs` property; for a follow-up, that the earlier task's carry on.
pub(super) fn inputs(follow_up: bool) -> Value {
    let carried = match follow_up {
        true => " Left out, the earlier task's inputs carry on; those named here replace them.",
        false => "",
    };
    json!({
        "type": "object",
        "additionalProperties": { "type": "string" },
        "description": format!(
            "Only for an agent the specialists context marks as installed in Leviath: text \
             values for the inputs it lists, by name. Its work still goes in task, and \
             PolyWright sends project, request, constraints and acceptance itself.{carried} \
             Leave it out for every other agent."
        )
    })
}
