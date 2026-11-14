//! The Project Agent's `runs` context: how each of the project's command
//! items last ran, from the `last_run` its run's end records on it
//! ([`crate::panel_host`]'s `record_run`: how it ended, when, the words its
//! button says, its error lines), and which wait for the user's approval or
//! run now. So asked "why did it fail?" after a run it started, or one a
//! button started, the agent knows.
//!
//! A command never run, and not going now, has no line; with nothing to
//! tell there is no region. It changes at every run's end, so it sits in
//! the request after the regions that change less (the `commands` list
//! among them), beside the `tasks` it is like.

use polywright_core::command::CommandSpec;
use polywright_core::kind::COMMAND;
use serde_json::Value;

use crate::service::Service;

/// What the `runs` region says before its lines.
pub(crate) const RUNS_LEAD: &str = "How the project's command items last ran, and which wait \
    for the user's approval or run now:";

/// How a run that ended `status` (a [`polywright_core::command::RunStatus`]
/// as its record writes it) went, in a word or two.
fn ended_words(status: &str) -> &str {
    match status {
        "succeeded" => "succeeded",
        "failed" => "failed",
        "cancelled" => "was stopped",
        "timed_out" => "ran out of time",
        other => other,
    }
}

/// What `last`, a command's `last_run`, says: how it ended, when, the
/// words its button says, and a failed run's error lines.
fn last_run_text(last: &Value) -> String {
    let field = |name: &str| last.get(name).and_then(Value::as_str).unwrap_or_default();
    let mut text = format!(
        "last run {} at {}: {}",
        ended_words(field("status")),
        field("ended"),
        field("said")
    );
    let errors: Vec<&str> = last
        .get("errors")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    if field("status") != "succeeded" && !errors.is_empty() {
        text.push_str("; its error lines:");
        for line in errors {
            text.push_str(&format!("\n    {line}"));
        }
    }
    text
}

impl Service {
    /// The `runs` region's text ([`RUNS_LEAD`] and a line per command with
    /// something to tell); `None` when none has.
    pub(crate) fn runs_input(&self) -> Option<String> {
        let items = self.model().backend().load_all_items().unwrap_or_default();
        let lines: Vec<String> = items
            .iter()
            .filter(|item| item.kind.as_str() == COMMAND)
            .filter_map(|item| {
                // One that declares nothing runnable is left out, as
                // `commands` leaves it out.
                let title = CommandSpec::from_fields(&item.fields).ok()?.label();
                let key = item.key().to_string();
                let mut said = Vec::new();
                if let Some((panel, waiting)) = self.panels.runs.standing(&key) {
                    let on = self.panel_named(&panel);
                    said.push(match waiting {
                        true => format!("waiting for the user's approval on {on}"),
                        false => format!("running now on {on}"),
                    });
                }
                said.extend(item.fields.get("last_run").map(last_run_text));
                (!said.is_empty()).then(|| format!("- {key} ({title}): {}", said.join("; ")))
            })
            .collect();
        (!lines.is_empty()).then(|| format!("{RUNS_LEAD}\n{}", lines.join("\n")))
    }
}

#[cfg(test)]
mod tests;
