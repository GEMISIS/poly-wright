//! What acts on its own: the smoke runs refresh the panel's items with
//! nothing pressed, and every start of work or change the engine stopped
//! because the user didn't do it is an error.

use pipeui_core::diag::Report;
use pipeui_core::doc::Source;
use pipeui_core::engine::Input;
use pipeui_core::host::HostCall;

use super::{Rule, Run, problem};

impl Run<'_> {
    /// Refresh every `items` source with nothing pressed, as a task
    /// landing does: its items marked changed, then back as they were.
    pub(super) fn refresh(&mut self) {
        let lists: Vec<HostCall> = self
            .compiled
            .doc
            .sources
            .iter()
            .filter_map(|(id, source)| match source {
                Source::Host(host) if host.kind == "items" => Some(HostCall {
                    panel: self.compiled.doc.id.clone(),
                    node: id.clone(),
                    kind: host.kind.clone(),
                    config: host.config.clone(),
                    bound: Vec::new(),
                    by_user: false,
                }),
                _ => None,
            })
            .collect();
        for call in lists {
            for result in [Ok(self.world.refreshed(&call)), self.world.subscribe(&call)] {
                let node = call.node.clone();
                self.feed(Input::Host { node, result });
            }
        }
    }
}

/// An error for each start of work or change the engine stopped because
/// the user didn't do it.
pub(super) fn alone(stopped: &[(String, String)], report: &mut Report) {
    for (at, message) in stopped {
        report.error(problem(
            Rule::OnItsOwn,
            at,
            message.clone(),
            "Start it from a button's click: pipe the click to it, or through a transform that \
             fires only on the click and reads the open item on another input (the generate \
             block builds Generate and Regenerate this way). Never pipe a selection's item, an \
             items value or any other source to it: they send whenever the panel opens or its \
             items change.",
        ));
    }
}
