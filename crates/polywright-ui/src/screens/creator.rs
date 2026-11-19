//! What planning a project and setting it up show, wherever they are
//! drawn: the page frame the start page and onboarding share ([`frame`]),
//! the plan the Project Creator proposes ([`proposal`]) and how setting up
//! goes ([`generation`]).
//!
//! There is no flow of its own any more: a project opens on its workspace,
//! and both cards live in the Project Agent's chat
//! ([`crate::screens::project::drawer`]), where the interview runs like
//! any conversation while the rest of the window stays usable.

pub(crate) mod frame;
pub(crate) mod generation;
pub(crate) mod proposal;

use polywright_core::worker::StepState;

use super::project::Ctx;

/// A generation step's state as a progress row shows it, with the words
/// beside it.
pub(crate) fn row_state(state: &StepState) -> (crate::widgets::ProgressState, Option<&str>) {
    use crate::widgets::ProgressState;
    match state {
        StepState::Pending => (ProgressState::Pending, None),
        StepState::Running => (ProgressState::Running, None),
        StepState::Done => (ProgressState::Done, None),
        StepState::Failed(message) => (ProgressState::Failed, Some(message.as_str())),
        StepState::Skipped => (ProgressState::Skipped, None),
    }
}

/// The project's name as the cards say it: its configuration's, once
/// there is one, or its folder's.
pub(crate) fn project_name(ctx: &Ctx<'_>) -> String {
    match &ctx.model.project_config {
        Some(config) if !config.name.trim().is_empty() => config.name.clone(),
        _ => ctx.project.name.clone(),
    }
}
