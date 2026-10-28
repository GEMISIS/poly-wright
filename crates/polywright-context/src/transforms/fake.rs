//! A [`HeavyRunner`] for tests: it records what it is asked and finishes
//! jobs when the test says so.

use std::sync::{Mutex, PoisonError};

use super::{Completion, HeavyRequest, HeavyRunner, JobId, Output};

/// A runner that holds every job until [`FakeRunner::finish`].
#[derive(Default)]
pub struct FakeRunner {
    /// What it was asked and how to answer, in the order asked.
    jobs: Mutex<Vec<(HeavyRequest, Option<Completion>)>>,
    /// Whether `start` refuses.
    refuse: Mutex<Option<String>>,
}

impl FakeRunner {
    /// A runner with no jobs.
    pub fn new() -> Self {
        Self::default()
    }

    /// Make every later `start` fail with `message` (`None` to stop).
    pub fn refuse(&self, message: Option<&str>) {
        *self.refuse.lock().unwrap_or_else(PoisonError::into_inner) = message.map(str::to_owned);
    }

    /// The requests it has been given, oldest first.
    pub fn requests(&self) -> Vec<HeavyRequest> {
        let jobs = self.jobs.lock().unwrap_or_else(PoisonError::into_inner);
        jobs.iter().map(|(request, _)| request.clone()).collect()
    }

    /// End job `job` (as [`HeavyRunner::start`] numbered it, from 1) with
    /// `outcome`. Does nothing when it already ended.
    pub fn finish(&self, job: JobId, outcome: Result<Output, String>) {
        if let Some(done) = self.take(job) {
            done(outcome);
        }
    }

    /// Lose job `job`, as a runner that crashed would: its completion is
    /// dropped unanswered.
    pub fn forget(&self, job: JobId) {
        drop(self.take(job));
    }

    /// Job `job`'s completion, when it has not ended.
    fn take(&self, job: JobId) -> Option<Completion> {
        let mut jobs = self.jobs.lock().unwrap_or_else(PoisonError::into_inner);
        usize::try_from(job.0)
            .ok()
            .and_then(|n| n.checked_sub(1))
            .and_then(|n| jobs.get_mut(n))
            .and_then(|(_, done)| done.take())
    }
}

impl HeavyRunner for FakeRunner {
    fn start(&self, request: HeavyRequest, done: Completion) -> Result<JobId, String> {
        if let Some(message) = self
            .refuse
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
        {
            return Err(message);
        }
        let mut jobs = self.jobs.lock().unwrap_or_else(PoisonError::into_inner);
        jobs.push((request, Some(done)));
        Ok(JobId(jobs.len() as u64))
    }
}
