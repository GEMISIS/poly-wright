//! Which way a panel request goes, held in code rather than left to the
//! Project Agent's judgement: a new panel, and a change that reworks one,
//! is agreed with the user as a proposal; only a small change is made in
//! place.
//!
//! - `propose_panel` ([`Service::propose_panel`]) opens the proposal, with
//!   the user's own words and what the Project Agent passed on.
//! - `edit_panel` is refused a change that reworks the panel
//!   ([`reworked`], read off the two specs by [`panel_spec::delta`]).
//! - The Project Agent is refused a panel designer task that makes a new
//!   panel ([`Service::routed`]): the designer builds what a proposal
//!   agreed, and what PolyWright itself starts (a setup's panels, a
//!   proposal's build), neither of which is dispatched by a model's call.
//!   One that names a panel that exists runs in place ([`IN_PLACE`]): it
//!   adds no panel, and its writes may not rework one
//!   (`context_mcp::in_place`).

use std::sync::Arc;

use panel_spec::catalog::Catalog;
use polywright_backend::tools::{DispatchArgs, ProposePanelArgs};
use polywright_core::ConversationId;
use serde_json::Value;

use crate::context;
use crate::service::Service;
use crate::turn::conversation;

/// Why the Project Agent's dispatch of the panel designer is refused.
pub(crate) const DESIGNER_REFUSED: &str = "The panel designer isn't dispatched for a new panel: \
    a new panel, or a rework of one, is agreed with the user first. Call propose_panel with \
    what they asked for (and `panel`, for one that exists). To have the designer change a \
    panel that exists in place, name that panel's id in the task and name no new panel; a \
    small change you make yourself with edit_panel.";

/// The constraint PolyWright adds to a panel designer task the Project
/// Agent dispatched: its run changes the panels it names in place
/// ([`crate::fence::Scope::in_place`]).
pub(crate) const IN_PLACE: &str = "Change the panels this task names in place: add no panel, \
    and keep each one's parts, what each shows and the kind each is bound to. PolyWright \
    refuses a write that reworks one: say in your summary what was asked that you could not do.";

/// Why changing the panel document `before` into `after` reworks the
/// panel, in words; `None` for a small change, and for a document that is
/// no panel spec, which the check that follows speaks for.
pub(crate) fn reworked(before: &Value, after: &Value) -> Option<String> {
    let spec = |doc: &Value| panel_spec::yaml::parse_panel(&panel_spec::yaml::to_yaml(doc)).ok();
    panel_spec::delta::reworks(&spec(before)?, &spec(after)?, &Catalog::builtin())
}

/// What `edit_panel` is told of a change to the panel `id` that reworks
/// it, `why` being what makes it one.
pub(crate) fn rework_refused(id: &str, why: &str) -> String {
    format!(
        "The panel \"{id}\" wasn't changed: this reworks it ({why}), and a rework is agreed with \
         the user before it is made. Call propose_panel with `panel` \"{id}\" and what they \
         asked for."
    )
}

impl Service {
    /// A task the Project Agent dispatches, as it may run: any but the
    /// panel designer's as it is; the panel designer's only on panels that
    /// exist, named in the task, and then in place ([`IN_PLACE`]).
    pub(crate) fn routed(&self, mut args: DispatchArgs) -> Result<DispatchArgs, String> {
        if args.specialist != polywright_agents::PANEL_DESIGNER_ID {
            return Ok(args);
        }
        if !self.legacy_panels() {
            return Err(crate::retired_panels::DESIGNER_GONE.to_owned());
        }
        let mut texts = vec![args.title.as_str(), args.task.as_str()];
        texts.extend(args.constraints.iter().map(String::as_str));
        let names = !self.designer_scope(&texts).panels.is_empty();
        if !names || !args.new_panels.is_empty() {
            return Err(DESIGNER_REFUSED.to_owned());
        }
        args.constraints.push(IN_PLACE.to_owned());
        Ok(args)
    }

    /// propose_panel: open a proposal for the panel the user asked for in
    /// the conversation `id`, with their own words there and what the
    /// Project Agent passed on. Answers at once: the proposer takes it from
    /// here, in the proposal's own conversation.
    pub(crate) fn propose_panel(
        self: &Arc<Self>,
        id: &ConversationId,
        args: &ProposePanelArgs,
    ) -> Result<String, String> {
        let words = context::requests(&conversation(&mut self.state(), id).records).latest;
        let mut passed = format!("What they want it for: {}", args.goal.trim());
        if let Some(findings) = args.findings.as_deref().map(str::trim) {
            passed.push_str(&format!("\nWhat it found: {findings}"));
        }
        let panel = args.panel.clone().filter(|panel| !panel.trim().is_empty());
        let what = match &panel {
            Some(panel) => format!("a rework of the panel \"{panel}\""),
            None => "a new panel".to_owned(),
        };
        self.begin_proposal(Some(id.clone()), &words, panel, Some(&passed), false)?;
        Ok(format!(
            "Opened a proposal for {what}. The Panel Proposer is working it out with the user in \
             the proposal's own window, and nothing is built until they press Build it. Say so \
             in a sentence and leave the panel to it: don't describe the panel or ask about it \
             yourself."
        ))
    }
}
