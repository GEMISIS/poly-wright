//! `look_panel`: a written panel drawn and judged, and what a write of it
//! says while its looks ask for changes ([`with_look`]).

use std::path::Path;

use panel_spec::error::{ErrorCode, PanelError};
use serde_json::{Value, json};

use super::{Run, answered, args, copy, storage};
use crate::look_desk::{self, LOOK_POLL, LookRequest, Looked};

/// look_panel: have the panel the run wrote drawn and judged, and wait up
/// to `wait` for the verdict ([`look_desk::ask`]). A panel judged once
/// already is not looked at again.
pub(super) fn look_panel(
    run: &Run,
    args: &Value,
    wait: std::time::Duration,
) -> Result<Value, PanelError> {
    let args::Look { panel: id, brief } = args::parse(args)?;
    if !polywright_core::panel::valid_panel_id(&id) {
        return Err(PanelError::new(
            ErrorCode::SchemaViolation,
            format!("{id:?} is not a panel id"),
        ));
    }
    let root = copy(run)?;
    let path = polywright_core::panel::panel_path(root, storage(&run.desk), &id);
    let text = std::fs::read_to_string(&path).map_err(|_| {
        PanelError::new(
            ErrorCode::BindingUnresolvable,
            format!("there is no panel {id} written yet: write it with write_panel_spec first"),
        )
    })?;
    let file = polywright_core::panel::from_text(&text)
        .map_err(|error| PanelError::new(ErrorCode::ParseError, error.to_string()))?;
    let request = LookRequest {
        hash: crate::run_docs::RunDocs::new(root).look_key(&text),
        title: file.title,
        description: file.description,
        brief,
        round: 0,
        repairing: Vec::new(),
    };
    Ok(match look_desk::ask(root, &id, &request, wait, LOOK_POLL) {
        Looked::Skipped => {
            let mut answer = json!({"looked": false, "why": LOOKED_ENOUGH});
            if let Some(left) = look_desk::unrepaired(root, &id) {
                answer["flagged"] = json!(left);
                answer["next"] = json!(FLAGGED);
            }
            answered(answer)
        }
        Looked::Verdict(verdict) => {
            let required = verdict.problems.clone();
            let mut answer = json!(verdict);
            if !required.is_empty() {
                answer["required"] = json!(required);
                answer["next"] = json!(REPAIR_FIRST);
            }
            answered(answer)
        }
    })
}

/// What a look that found problems says to do next.
pub(crate) const REPAIR_FIRST: &str = "Required before you submit: make each change in \
    `required`, write the panel again with items__write_panel_spec, then call \
    items__look_panel once more. That look checks each of them again: the panel counts as \
    repaired only when it finds them gone. A panel submitted with them is added flagged as \
    unrepaired.";

/// What a write says when the panel it wrote is still the one a look found
/// problems in.
pub(crate) const STILL_BLOCKED: &str = "This is still the panel the look found problems in: \
    make each change in `required` and write it again before you submit.";

/// What a write says once a panel a look found problems in is written
/// again, and may be looked at once more.
pub(crate) const LOOK_AGAIN: &str = "Written again after its look: call items__look_panel once \
    more. It checks each problem in `repaired` again, and the panel counts as repaired only \
    when none is left.";

/// What a write says once a panel's looks are spent and its last one found
/// problems.
pub(crate) const FLAGGED: &str = "Its looks are spent: the problems in `flagged` stay with the \
    panel, which is added flagged as unrepaired. Submit it.";

/// What a look at a panel whose looks are spent says.
pub(crate) const LOOKED_ENOUGH: &str = "it was looked at as often as a panel is";

/// `answer`, a clean write of the panel `id` in `root` as `text`, with what
/// its looks asked: the problems still required when this is the file a
/// look judged; the ones to check with one more look when its look found
/// some and may look again; else what stays flagged.
pub(super) fn with_look(answer: &mut Value, root: &Path, id: &str, text: &str) {
    let Some(verdict) = look_desk::read_verdict(root, id) else {
        return;
    };
    let Some(left) = verdict.left() else {
        return;
    };
    if verdict.hash == crate::run_docs::RunDocs::new(root).look_key(text) {
        answer["required"] = json!(left);
        answer["next"] = json!(STILL_BLOCKED);
        return;
    }
    let again =
        verdict.judged == look_desk::Judged::Repair && verdict.round.max(1) < look_desk::MOST_LOOKS;
    match again {
        true => {
            answer["repaired"] = json!(left);
            answer["next"] = json!(LOOK_AGAIN);
        }
        false => {
            answer["flagged"] = json!(left);
            answer["next"] = json!(FLAGGED);
        }
    }
}
