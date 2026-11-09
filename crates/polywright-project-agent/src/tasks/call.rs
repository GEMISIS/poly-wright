//! Starting a task for a call: the context every dispatch gives its
//! specialist, and a note of each panel request the Project Agent
//! dispatches, as it was made, in case it needs kinds the project lacks
//! ([`crate::kinds_first`]).

use std::sync::Arc;

use polywright_backend::SpecialistDefinition;
use polywright_backend::tools::DispatchArgs;
use polywright_core::{ConversationId, TaskId};

use super::{After, Caller, Launch};
use crate::kinds_first::Dispatched;
use crate::panels::PANEL_DESIGNER;
use crate::service::Service;
use crate::turn::conversation;
use crate::{context, live_view};

impl Service {
    /// Start `definition` on `args` for `call` in the conversation `id`,
    /// with the project manifest and the user's latest messages as context.
    /// The call waits for the result unless `after` is a report: the
    /// Project Agent's own dispatches run on their own ([`Caller::waits`]).
    /// Returns the task. A panel request the Project Agent dispatched is
    /// noted as it was made, with the user's words then.
    pub(crate) fn begin_call(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        args: DispatchArgs,
        after: After,
        definition: SpecialistDefinition,
    ) -> Result<TaskId, String> {
        let requests = context::latest_requests(&conversation(&mut self.state(), id).records);
        let context = self.call_context(&args, requests.clone());
        let panels = matches!(after, After::Report) && args.specialist == PANEL_DESIGNER;
        let noted = panels.then(|| Dispatched {
            conversation: id.clone(),
            args: args.clone(),
            request: requests,
        });
        let task = self.launch_task(Launch {
            args,
            definition,
            conversation: id.clone(),
            caller: Some(Caller {
                conversation: id.clone(),
                call: call.to_string(),
                after,
            }),
            scout: None,
            context,
            allow: Vec::new(),
            filing: false,
            resolving: None,
        })?;
        if let Some(noted) = noted {
            self.kind_routes().dispatched(&task, noted);
        }
        Ok(task)
    }

    /// What a dispatch of `args` gives its specialist: the project
    /// manifest, the user's words (`requests`), and the app view protocol
    /// for a task that writes a live view's client.
    pub(crate) fn call_context(
        &self,
        args: &DispatchArgs,
        requests: String,
    ) -> Vec<(String, String)> {
        let project = context::project_block(self.manifest().as_ref(), &self.project.name);
        let mut context = vec![
            ("project".to_string(), project),
            ("request".to_string(), requests),
        ];
        let program = std::env::current_exe().ok();
        context.extend(live_view::give(args, program.as_deref()));
        context
    }
}
