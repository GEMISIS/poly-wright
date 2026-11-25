//! The inputs PolyWright gives every task, beyond what its caller set:
//! each added only to a graph that takes it, in this order.

use std::sync::Arc;

use crate::policy;
use crate::service::Service;
use crate::tasks::{AUTONOMY, Launch};

impl Service {
    /// Give `launch`'s task what every task is given: the designer's and
    /// the creator's inputs, the project's media, its focus, the project's
    /// map, how a shell here calls the project's programs, and how much the
    /// user wants to be consulted.
    pub(crate) fn give_inputs(self: &Arc<Self>, launch: &mut Launch) {
        // The panel builder reads exactly the regions its launch filled,
        // in their order, so its head is the same for every run: it has
        // no tool to ask with and no shell to call a program from.
        let own = [&self.catalog.panel_builder.id, &self.catalog.agent_maker.id];
        if own.contains(&&launch.definition.id) {
            return;
        }
        self.designer_inputs(launch);
        self.creator_inputs(launch);
        self.media_input(launch);
        self.focus_input(launch);
        self.project_map_input(launch);
        self.programs_input(launch);
        // Every specialist hears how much the user wants to be consulted, so
        // it asks about what they would want a say in, and decides the rest.
        let autonomy = policy::for_specialists(&self.preferences());
        launch.context.push((AUTONOMY.to_string(), autonomy));
    }
}
