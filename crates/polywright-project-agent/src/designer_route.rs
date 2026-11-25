//! Which way a request to the retired panel designer goes, held in code
//! rather than left to the Project Agent's judgement; only a small change
//! is made in place.
//!
//! - `edit_panel` is refused a change that reworks the panel
//!   ([`reworked`], read off the two specs by [`panel_spec::delta`]).
//! - The Project Agent is refused a panel designer task that makes a new
//!   panel ([`Service::routed`]): the designer builds only what
//!   PolyWright itself starts (a setup's panels), which no model's call
//!   dispatches.
//!   One that names a panel that exists runs in place ([`IN_PLACE`]): it
//!   adds no panel, and its writes may not rework one
//!   (`context_mcp::in_place`).

use panel_spec::catalog::Catalog;
use polywright_backend::tools::DispatchArgs;
use serde_json::Value;

use crate::service::Service;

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
}

#[cfg(test)]
mod tests;
