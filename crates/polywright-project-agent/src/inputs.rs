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
        self.designer_inputs(launch);
        self.creator_inputs(launch);
        self.media_input(launch);
        self.focus_input(launch);
        self.project_map_input(launch);
        self.programs_input(launch);
        // Every specialist hears how much the user wants to be consulted, so
        // it asks about what they would want a say in, and decides the rest.
        // A media sample is sent its brief alone: a media model is given
        // everything its stage sees as the prompt.
        if launch.args.specialist != crate::probe::PROBE {
            let autonomy = policy::for_specialists(&self.preferences());
            launch.context.push((AUTONOMY.to_string(), autonomy));
        }
    }
}
