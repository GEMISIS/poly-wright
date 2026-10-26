//! The app's side of `register_mime_type`: a type the agent creator worked
//! out, added to Leviath's mime registry as a recorded project decision.
//!
//! Adding a type is a two-way door: it adds a row, changes nothing already
//! there, and the row can be taken out again. So it is decided as a
//! low-impact assumption under the user's autonomy setting, like other
//! two-way doors ([`policy::assumption`]): Balanced and Autonomous add it
//! and show the assumption; Guide me (or a rule that always asks) has the
//! agent ask the user first, and adds it once the user said yes.

use leviath_core::mime::MimeType;
use leviath_core::mime::registry::MimeRow;
use polywright_core::ConversationId;
use polywright_core::DecisionId;
use polywright_core::decision::{
    DecidedBy, DecisionCategory, DecisionRecord, DecisionStatus, Door, Impact,
};

use crate::calls::agent_decision;
use crate::model_tools::{self, ModelDesk, Registered, Registration};
use crate::policy::{self, Verdict};
use crate::service::Service;

/// How a registration is undone.
pub(crate) const REMOVE_ROW: &str = "Take its row out of Leviath's mime_types.toml.";

/// Why `registration` can't be added as it is, if it can't.
fn problem(registration: &Registration) -> Option<String> {
    let mime = registration.mime.trim();
    if mime.ends_with("/*") || MimeType::parse(mime).is_err() {
        return Some(format!(
            "\"{mime}\" is not one type: write it as type/subtype, lowercase."
        ));
    }
    if registration.family.trim().is_empty() {
        return Some(
            "Name its family: text, image, audio, video, model, document or binary.".to_string(),
        );
    }
    None
}

/// The row `registration` adds.
fn row_of(registration: &Registration) -> MimeRow {
    let extensions = registration
        .extensions
        .iter()
        .map(|ext| ext.trim().trim_start_matches('.').to_ascii_lowercase())
        .filter(|ext| !ext.is_empty())
        .collect();
    MimeRow {
        family: Some(registration.family.trim().to_ascii_lowercase()),
        text: Some(registration.is_text),
        extensions: Some(extensions),
        ..MimeRow::default()
    }
}

/// `registration`'s type, family and extensions in words.
fn described(registration: &Registration, row: &MimeRow) -> String {
    let kind = match registration.is_text {
        true => "text",
        false => "not text",
    };
    let extensions: Vec<String> = row
        .extensions
        .iter()
        .flatten()
        .map(|ext| format!(".{ext}"))
        .collect();
    let files = match extensions.is_empty() {
        true => String::new(),
        false => format!(", files {}", extensions.join(", ")),
    };
    format!(
        "{} (family {}, {kind}{files})",
        registration.mime.trim().to_ascii_lowercase(),
        row.family.as_deref().unwrap_or_default()
    )
}

impl Service {
    /// Answer every registration asked for in `desk`, for the conversation
    /// `id` the agent creator works for.
    pub(crate) fn answer_registrations(&self, desk: &ModelDesk, id: &ConversationId) {
        for (request, registration) in model_tools::requests(desk) {
            let answer = self.register_mime_type(desk, id, &registration);
            model_tools::write_answer(desk, &request, &answer);
        }
    }

    /// Add `registration`'s type to Leviath's mime registry when the user's
    /// autonomy setting allows it (or the user said yes), record the
    /// decision in the conversation `id`, and keep `desk`'s snapshot
    /// knowing it; say what came of it.
    pub(crate) fn register_mime_type(
        &self,
        desk: &ModelDesk,
        id: &ConversationId,
        registration: &Registration,
    ) -> Registered {
        if let Some(problem) = problem(registration) {
            return Registered {
                text: format!("Not registered: {problem}"),
                error: true,
            };
        }
        let row = row_of(registration);
        let what = described(registration, &row);
        let verdict = policy::assumption(
            &self.preferences(),
            DecisionCategory::Other,
            Door::TwoWay,
            Impact::Low,
        );
        let asked_user = match verdict {
            Verdict::Proceed => false,
            Verdict::Ask(_) if registration.user_confirmed => true,
            Verdict::Ask(reason) => {
                return Registered {
                    text: format!(
                        "Not registered yet: {}. Ask the user (ask_user_confirm) whether to \
                         register {what}, then call again with \"user_confirmed\": true. If \
                         you can't ask, say in the design that it needs registering.",
                        reason.explain()
                    ),
                    error: true,
                };
            }
        };
        let mime = registration.mime.trim().to_ascii_lowercase();
        let written = self
            .runtime
            .block_on(self.backend.upsert_mime_row(mime.clone(), row));
        let row = match written {
            Ok(row) => row,
            Err(error) => {
                return Registered {
                    text: format!("Leviath didn't register {mime}: {error}"),
                    error: true,
                };
            }
        };
        self.refresh_mime_rows();
        if let Ok(mut snapshot) = desk.snapshot() {
            snapshot.mime_rows.insert(mime.clone(), row);
            if let Err(error) = desk.write_snapshot(&snapshot) {
                tracing::warn!(%error, "the model snapshot could not be updated");
            }
        }
        let summary = format!("Registered the type {mime}");
        let choice = format!("Add {what} to Leviath's mime registry");
        let why = registration.why.trim();
        let record = match asked_user {
            false => agent_decision(
                id,
                summary,
                choice,
                format!(
                    "The agent creator met a type nothing knew, worked out what it is ({why}), \
                     and the user's autonomy setting lets it add one: it only adds a row."
                ),
                (DecisionCategory::Other, Impact::Low),
                REMOVE_ROW.to_string(),
            ),
            true => DecisionRecord {
                id: DecisionId::generate(),
                at: chrono::Utc::now(),
                conversation: Some(id.clone()),
                task: None,
                summary,
                choice,
                rationale: format!("The user said yes when the agent creator asked ({why})."),
                door: Door::TwoWay,
                category: DecisionCategory::Other,
                impact: Impact::Low,
                decided_by: DecidedBy::User,
                status: DecisionStatus::Accepted,
                revert: Some(REMOVE_ROW.to_string()),
            },
        };
        // An assumption is shown where the agent creator works, when that
        // conversation is open; the user's own yes was said in the run.
        let open = self.state().conversations.contains_key(id);
        match (asked_user, open) {
            (false, true) => self.note_assumption(id, record),
            _ => {
                let mut state = self.state();
                self.record_decision(&mut state, record);
            }
        }
        Registered {
            text: format!(
                "Registered {what} in Leviath's mime registry, and recorded it as a project \
                 decision. find_models knows it now: ask it again."
            ),
            error: false,
        }
    }
}

#[cfg(test)]
mod tests;
