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
    let request = LookRequest::for_file(root, &text, brief)
        .map_err(|error| PanelError::new(ErrorCode::ParseError, error))?;
    Ok(match look_desk::ask(root, &id, &request, wait, LOOK_POLL) {
        Looked::Skipped => {
            let mut answer = json!({"looked": false, "why": LOOKED_ENOUGH});
            let last = look_desk::read_verdict(root, &id);
            if let Some((verdict, left)) =
                last.and_then(|last| last.left().map(|left| (last, left)))
            {
                stays(&mut answer, &verdict, left);
            }
            answered(answer)
        }
        Looked::Verdict(verdict) => {
            let required = verdict.problems.clone();
            let mut answer = json!(verdict);
            // What the panel is for is the writer's own words, kept for
            // the look it may be owed as it lands: never said back.
            answer.as_object_mut().map(|fields| fields.remove("brief"));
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

/// What a write says once a panel its look passed is written again, and
/// may be looked at once more.
pub(crate) const CHANGED_SINCE: &str = "Written again after its look passed: call \
    items__look_panel once more. Only a look at the panel as it is finally written says it is \
    ready to use; one submitted without it is looked at as it lands, when nothing it finds can \
    be repaired.";

/// What a write says once a panel's looks are spent and its last one found
/// problems.
pub(crate) const FLAGGED: &str = "Its looks are spent: the problems in `flagged` stay with the \
    panel, which is added flagged as unrepaired. Submit it.";

/// What a write or a look says once the look after a panel's repair
/// couldn't judge it, before why.
pub(crate) const UNCHECKED: &str = "Its look after the repair couldn't judge it, so the problems \
    in `unchecked` weren't checked again, and no more looks can be had: the panel is added saying \
    it wasn't looked at again. Submit it. Why the look couldn't judge it:";

/// What a look at a panel whose looks are spent says.
pub(crate) const LOOKED_ENOUGH: &str = "it was looked at as often as a panel is";

/// `answer`, a clean write of the panel `id` in `root` as `text`, with what
/// its looks asked: when the look after its repair couldn't judge it, the
/// problems that weren't checked again; the problems still required when
/// this is the file a look judged; the ones to check with one more look
/// when its look found some and may look again; else what stays flagged.
/// A panel changed after a look passed it is told to look once more.
pub(super) fn with_look(answer: &mut Value, root: &Path, id: &str, text: &str) {
    let Some(verdict) = look_desk::read_verdict(root, id) else {
        return;
    };
    let same = verdict.hash == crate::run_docs::RunDocs::new(root).look_key(text);
    let Some(left) = verdict.left() else {
        // Changed after a look that passed it: not known to be the panel
        // that passed, so it is looked at once more while a look can be had.
        if !same && verdict.looks_left() {
            answer["next"] = json!(CHANGED_SINCE);
        }
        return;
    };
    let judged = verdict.judged != look_desk::Judged::Unjudged;
    if judged && same {
        answer["required"] = json!(left);
        answer["next"] = json!(STILL_BLOCKED);
        return;
    }
    match judged && verdict.looks_left() {
        true => {
            answer["repaired"] = json!(left);
            answer["next"] = json!(LOOK_AGAIN);
        }
        false => stays(answer, &verdict, left),
    }
}

/// `answer` with what stays with a panel no more look can judge, `left`
/// after its last look, `verdict`: what it found flagged as unrepaired,
/// or, when that look couldn't judge it, what it was to check again and
/// why it couldn't.
fn stays(answer: &mut Value, verdict: &look_desk::LookVerdict, left: Vec<look_desk::LookFinding>) {
    match verdict.judged {
        look_desk::Judged::Unjudged => {
            answer["unchecked"] = json!(left);
            answer["next"] = json!(format!("{UNCHECKED} {}.", verdict.unjudged_why()));
        }
        _ => {
            answer["flagged"] = json!(left);
            answer["next"] = json!(FLAGGED);
        }
    }
}
