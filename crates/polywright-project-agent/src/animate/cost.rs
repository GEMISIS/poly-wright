//! What a change of an animated part costs, said before it is spent: each
//! picture it draws is paid for, and a change of a sheet redraws every
//! frame of it, so nobody approves "add an outline" thinking it is one
//! picture. The Project Agent's line about the sheet says it
//! ([`crate::media_edit`]), and so does the question asked before the
//! dispatch runs ([`Service::question_for`]).

use polywright_backend::tools::DispatchArgs;
use polywright_core::conversation::Question;
use polywright_core::kind::animation::job::{AnimationJob, KeyPose};

use crate::service::Service;
use crate::tasks::dispatch_question;

/// How many pictures `job` draws, and which, in words that follow "this
/// change": "redraws 6 pictures, each paid for: its key pose, then each of
/// the 5 frames it changes".
pub(crate) fn redraws(job: &AnimationJob) -> String {
    let frames: usize = job.states.iter().map(|state| state.frames.len()).sum();
    let each = match frames {
        1 => "the one frame it changes".to_owned(),
        _ => format!("each of the {frames} frames it changes"),
    };
    match (job.key == KeyPose::Draw, frames) {
        (true, _) => format!(
            "redraws {} pictures, each paid for: its key pose, then {each}",
            job.pictures()
        ),
        (false, 1) => format!("redraws 1 picture, paid for: {each}"),
        (false, _) => format!("redraws {frames} pictures, each paid for: {each}"),
    }
}

impl Service {
    /// The job a dispatch's `args` runs when they ask for a change of an
    /// animated part, resolved as the run resolves it
    /// ([`Service::dispatched_job`]); `None` for any other dispatch, or
    /// one that won't run (the dispatch itself says why).
    pub(crate) fn change_job(&self, args: &DispatchArgs) -> Option<AnimationJob> {
        let job = self.dispatched_job(args).ok().flatten();
        job.filter(|job| job.change)
    }

    /// The question asked before the dispatch `args` runs
    /// ([`dispatch_question`]), saying, for a change of an animated part,
    /// how many pictures it redraws ([`redraws`]).
    pub(crate) fn question_for(&self, args: &DispatchArgs) -> Question {
        let mut question = dispatch_question(args);
        if let Some(job) = self.change_job(args) {
            question
                .prompt
                .push_str(&format!("\n\nThis change {}.", redraws(&job)));
        }
        question
    }
}

#[cfg(test)]
mod tests;
