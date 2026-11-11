//! The app's side of `register_mime_type`: a type the agent creator worked
//! out, added to Leviath's mime registry as a recorded project decision.
//!
//! Adding a type is a two-way door: it adds a row, changes nothing already
//! there, and the row can be taken out again. So it is decided as a
//! low-impact assumption under the user's autonomy setting, like other
//! two-way doors ([`policy::assumption`]): Balanced and Autonomous add it
//! and show the assumption; Guide me (or a rule that always asks) has the
//! agent ask the user first, and adds it once the user said yes.
//!
//! That yes is one PolyWright saw ([`Confirmed`]), never the agent's word
//! for it: a review found the registry took a type on the model's own
//! `user_confirmed` flag, so a model that never asked, or was told no, could
//! still add it and the decision log said the user had decided. The user's
//! answer to an agent creator's yes-or-no question passes through
//! PolyWright ([`Service::answer_task`]), which keeps it on the task while
//! the task runs; a registration under a setting that asks goes through
//! only on a yes to a question naming the type.
//!
//! Each agent creator run gets a desk of its own ([`ModelDesk`]) when it
//! launches ([`Service::model_tools_for`]): the snapshot `find_models`
//! answers from, written then, and the folder registrations are asked in.
//! The app reads it every [`DESK_EVERY_MS`] while an agent creator runs,
//! and takes it away once none does.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use leviath_core::mime::MimeType;
use leviath_core::mime::registry::MimeRow;
use polywright_backend::{Interaction, InteractionAnswer, InteractionKind};
use polywright_core::ConversationId;
use polywright_core::DecisionId;
use polywright_core::decision::{
    DecidedBy, DecisionCategory, DecisionRecord, DecisionStatus, Door, Impact,
};

use polywright_core::capability::lookup::ModelSnapshot;
use polywright_core::task::DENY;

use crate::calls::agent_decision;
use crate::capabilities::Snapshot;
use crate::context_mcp::own_program;
use crate::design_check::DesignAsk;
use crate::model_tools::{self, ModelDesk, Registered, Registration};
use crate::policy::{self, Verdict};
use crate::service::Service;
use crate::tasks::Launch;

/// How often a model desk is read for registrations, in milliseconds.
pub(crate) const DESK_EVERY_MS: u64 = 500;

/// How long a desk waits for its agent creator to be seen running before
/// it is taken away: a run that never started asks nothing.
pub(crate) const DESK_GRACE: Duration = Duration::from_secs(120);

/// How a registration is undone.
pub(crate) const REMOVE_ROW: &str = "Take its row out of Leviath's mime_types.toml.";

/// A yes-or-no question a task asked the user, and the answer the user gave
/// it through PolyWright.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Confirmed {
    /// The question, in the agent's words.
    pub(crate) question: String,
    /// Whether the user said yes.
    pub(crate) yes: bool,
    /// When the answer was passed on, so the latest one counts.
    pub(crate) at: chrono::DateTime<chrono::Utc>,
}

/// `answer`, kept as seen when `asked` is a yes-or-no question: yes is
/// Approve, or an offered answer other than a refusal.
pub(crate) fn confirmed(
    asked: Option<&Interaction>,
    answer: &InteractionAnswer,
) -> Option<Confirmed> {
    let asked = asked.filter(|asked| asked.kind == InteractionKind::Confirm)?;
    let yes = match answer {
        InteractionAnswer::Approve => true,
        InteractionAnswer::Option { id, .. } => !id.starts_with(DENY),
        _ => false,
    };
    Some(Confirmed {
        question: asked.prompt.clone(),
        yes,
        at: chrono::Utc::now(),
    })
}

/// Whether `question` names `mime` (lowercase) whole: not as the start or
/// the end of a longer type, such as `text/x-pdb` inside `text/x-pdb2`.
fn names(question: &str, mime: &str) -> bool {
    let question = question.to_ascii_lowercase();
    let inside = |c: char| c.is_ascii_alphanumeric() || "-+_/.".contains(c);
    let around: Vec<&str> = question.split(mime).collect();
    around.windows(2).any(|pair| {
        let before = pair[0].chars().next_back();
        let rest = pair[1];
        let longer = match rest.strip_prefix('.') {
            Some(after) => after.starts_with(|c: char| c.is_ascii_alphanumeric()),
            None => rest.starts_with(inside),
        };
        !before.is_some_and(inside) && !longer
    })
}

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
    /// Give the agent creator's `launch` the model tools: a desk with a
    /// snapshot of `catalog` (empty when it couldn't be read), the unfit
    /// marks and the project's mime registry, the server on
    /// its graph, and a watch on the desk for registrations. A desk that
    /// can't be written leaves the graph as it is.
    pub(crate) fn model_tools_for(
        self: &Arc<Self>,
        launch: &mut Launch,
        catalog: Option<&Snapshot>,
    ) {
        let (models, providers, order) = catalog.cloned().unwrap_or_default();
        let unfit = self.unfit_marks().unfit;
        let registry = match self.kinds() {
            Ok((_, registry)) => registry,
            Err(_) => self.base_registry(),
        };
        let snapshot = ModelSnapshot {
            models,
            providers,
            order,
            unfit,
            mime_rows: ModelSnapshot::rows_of(&registry),
        };
        let desk = model_tools::new_desk(&self.project.root);
        if let Err(error) = desk.write_snapshot(&snapshot) {
            tracing::warn!(%error, "the agent creator's model snapshot could not be written");
            return;
        }
        polywright_agents::model_tools::with_model_tools(
            &mut launch.definition.graph,
            &own_program(),
            &desk.args(),
        );
        let asked = launch.caller.as_ref().and_then(|caller| {
            let request = caller.after.design_request();
            request.map(|(args, id)| DesignAsk {
                args,
                id: id.map(str::to_string),
                said: self.said_by_user(&caller.conversation),
                call: caller.call.clone(),
            })
        });
        self.watch_model_desk(desk, launch.conversation.clone(), asked);
    }

    /// The user's latest answer, as PolyWright passed it on, to a
    /// yes-or-no question naming `mime` that an agent creator task working
    /// for the conversation `id` asked; `None` when none was seen. Answers
    /// go with their task, so a finished run's are forgotten.
    fn seen_answer(&self, id: &ConversationId, mime: &str) -> Option<bool> {
        let creator = &self.catalog.agent_creator.id;
        let state = self.state();
        state
            .tasks
            .values()
            .filter(|live| live.record.specialist == *creator)
            .filter(|live| live.record.conversation.as_ref() == Some(id))
            .flat_map(|live| &live.confirmed)
            .filter(|seen| names(&seen.question, mime))
            .max_by_key(|seen| seen.at)
            .map(|seen| seen.yes)
    }

    /// Whether an agent creator task is running.
    fn creator_running(&self) -> bool {
        let creator = &self.catalog.agent_creator.id;
        self.state()
            .tasks
            .values()
            .any(|live| live.record.specialist == *creator)
    }

    /// Read `desk` for registrations and design checks every
    /// [`Service::model_desk_poll_ms`], answering registrations for the
    /// conversation `id` and checks of the design `asked` for, on the async
    /// runtime, each read on a blocking thread; once no agent creator runs
    /// (or none was seen within [`DESK_GRACE`]), take the desk away.
    pub(crate) fn watch_model_desk(
        self: &Arc<Self>,
        desk: ModelDesk,
        id: ConversationId,
        asked: Option<DesignAsk>,
    ) {
        let service = Arc::clone(self);
        let asked = Arc::new(asked);
        self.runtime.spawn(async move {
            let started = Instant::now();
            let mut seen = false;
            let mut refusals = crate::design_check::Refusals::default();
            loop {
                let every = service.model_desk_poll_ms.load(Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(every)).await;
                let running = service.creator_running();
                seen |= running;
                if (seen && !running) || (!seen && started.elapsed() >= DESK_GRACE) {
                    let _ = std::fs::remove_dir_all(&desk.dir);
                    break;
                }
                let reader = Arc::clone(&service);
                let (read, asker, design) = (desk.clone(), id.clone(), Arc::clone(&asked));
                let answer = move || {
                    reader.answer_registrations(&read, &asker);
                    reader.answer_designs(&read, design.as_ref().as_ref(), refusals)
                };
                refusals = tokio::task::spawn_blocking(answer)
                    .await
                    .unwrap_or(refusals);
            }
        });
    }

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
        let mime = registration.mime.trim().to_ascii_lowercase();
        let unregistered = |text: String| Registered { text, error: true };
        let asked_user = match verdict {
            Verdict::Proceed => false,
            Verdict::Ask(reason) => match self.seen_answer(id, &mime) {
                Some(true) => true,
                Some(false) => {
                    return unregistered(format!(
                        "Not registered: the user said no when asked whether to register \
                         {mime}. Leave it unregistered, say so in the design, and don't ask \
                         again."
                    ));
                }
                // The agent says it asked, but no yes came through here: a
                // second go would only be refused the same way.
                None if registration.user_confirmed => {
                    return unregistered(format!(
                        "Not registered: PolyWright saw no yes from the user to a question \
                         naming {mime}, and under this setting it registers a type only on a \
                         yes it saw. Leave it unregistered and say in the design that it \
                         needs registering."
                    ));
                }
                None => {
                    return unregistered(format!(
                        "Not registered yet: {}. Ask the user with ask_user_confirm whether \
                         to register {what}, naming {mime} in the question, then call again. \
                         If you can't ask, say in the design that it needs registering.",
                        reason.explain()
                    ));
                }
            },
        };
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
                rationale: format!(
                    "The user said yes, through PolyWright, when the agent creator asked ({why})."
                ),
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
