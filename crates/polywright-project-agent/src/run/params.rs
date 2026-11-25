//! The model parameters one run of a block is sent, beyond its inputs.
//!
//! Leviath has no input that sets a stage's model parameter, so a block
//! can't be told through a typed input how long a sound or a clip is to
//! be: a provider reads that from the request's `params.extra.duration`,
//! and a provider asked for none runs at its own default. A whole-graph
//! agent's dispatch writes it into its graph ([`Service::length_to`]).
//!
//! A hooked-up agent keeps that by the same means, and this is the one
//! place it does. When the piece its run fills says a length (the
//! `seconds` of its `audio@1` or `video@1` spec, as the item is saved) and
//! a stage of its block makes audio or video on a model that takes
//! `duration`, the block's graph is sent inline for that run with the
//! length written into that stage, in place of a start by name. Every
//! other run starts the installed blueprint by name.
//!
//! That is all it covers: `duration` is the only parameter any dispatch
//! writes. An input bound to a stage's model parameter in Leviath would
//! replace this file: the length would go as a typed input, and every run
//! would start by name.

use serde_json::Value;

use crate::service::Service;

impl Service {
    /// Write into `graph`, a block's, the model parameters a run filling
    /// the piece `slot` of the item `target` (`kind/id`) is sent; whether
    /// it wrote any, which is when the run is sent this graph.
    pub(crate) fn run_params(
        &self,
        (target, slot): (Option<&str>, Option<&str>),
        graph: &mut Value,
    ) -> bool {
        !self.length_to((target, slot), graph).is_empty()
    }
}
