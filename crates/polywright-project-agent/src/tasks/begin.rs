//! Starting or following a task's run on the backend: a built-in's
//! blueprint is resolved first ([`crate::agent_blueprints`]), and a start by
//! name Leviath refuses goes inline instead.

use std::sync::Arc;

use polywright_backend::{TaskRequest, TaskSink};
use polywright_core::{TaskId, TaskStatus};

use super::{Begin, ORPHANED, failed};
use crate::agent_blueprints::session::Resolved;
use crate::service::Service;

/// What starting or following a task on the backend came to.
pub(super) enum Begun {
    /// Its events follow.
    Running,
    /// It is over already.
    Ended(TaskStatus),
    /// Leviath could not be reached to follow its run, for this reason; it
    /// is tried again later.
    Unfollowed(String),
    /// It waits for its agent's installed copy to be settled, which
    /// starts it.
    Waiting,
}

impl Service {
    /// Start or follow the task on the backend.
    pub(super) fn begin(self: &Arc<Self>, task: &TaskId, begin: Begin, sink: TaskSink) -> Begun {
        match begin {
            Begin::Start(request) => {
                // A built-in's blueprint first: installed, asked about or
                // kept, which may name it on the request.
                // An installed agent's, by its name.
                let request = self.name_installed(task, *request);
                let resolved = self.resolve_blueprint(task, request);
                self.set_resolving(task, false);
                match resolved {
                    Resolved::Go(request) => self.start(task, *request, sink),
                    Resolved::Cancelled => Begun::Ended(TaskStatus::Cancelled),
                    Resolved::Waiting => Begun::Waiting,
                }
            }
            Begin::Ready(request) => self.start(task, *request, sink),
            // Following fails only when Leviath cannot be reached: a run that
            // already ended reports its end at once.
            Begin::Follow(run) => {
                let followed = self.backend.follow(task.clone(), run, sink);
                match self.runtime.block_on(followed) {
                    Ok(()) => Begun::Running,
                    Err(error) => Begun::Unfollowed(error.to_string()),
                }
            }
            Begin::Orphaned => Begun::Ended(failed(ORPHANED.to_string())),
        }
    }

    /// Start `request` on the backend; a start by name whose installed copy
    /// Leviath could not use goes inline instead.
    fn start(&self, task: &TaskId, request: TaskRequest, sink: TaskSink) -> Begun {
        {
            let started = self.backend.start(request.clone(), sink.clone());
            let error = match self.runtime.block_on(started) {
                Ok(()) => return Begun::Running,
                Err(error) => error,
            };
            // Refused by name: its own copy goes inline instead.
            let Some(inline) = self.inline_instead(task, &request, &error) else {
                return Begun::Ended(failed(error.to_string()));
            };
            match self.runtime.block_on(self.backend.start(inline, sink)) {
                Ok(()) => Begun::Running,
                Err(error) => Begun::Ended(failed(error.to_string())),
            }
        }
    }
}
