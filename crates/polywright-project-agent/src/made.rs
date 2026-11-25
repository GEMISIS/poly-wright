//! Routing what a stage's model makes to where PolyWright reads it back.
//!
//! An agent creator's design may make its media in a stage of its own and
//! end the run in a report stage after it, whose answer is text: the model
//! makes the file, the report names none, and the run hands nothing back,
//! so nothing lands. Each stage whose declared model makes a media type
//! the agent's produced kinds keep, and that routes none of what it makes,
//! has those types routed to [`MADE_REGION`], a pinned region taking them.
//! The parts held there are the run's outputs when its answer names no file
//! (the Leviath backend reads them with the run's result), and they land as
//! the agent's items ([`crate::outputs`]). An output stage so routed
//! declares them as its artifacts too, so Leviath hands them back as its
//! answer without a `submit_output` call.
//!
//! Such a stage calls no tool but `submit_output`: its model is a media
//! generator, which takes no tool definitions (Lyria answers a stage that
//! names any with the text `<instrumental>` and no audio, since a stage
//! that routes nothing asks for no audio), so every other tool it names is
//! dropped, with its routing. A stage that already routes what it makes
//! has its tools dropped the same way. Every stage routed to
//! [`MADE_REGION`] runs at most [`MEDIA_ITERATIONS`] times: each one is a
//! paid generation.
//!
//! It runs on the creator's design and again on each dispatch, so an agent
//! saved before the rule makes its files the same way. Routing also makes
//! the stage a media stage for every later repair: prompted from its brief
//! ([`crate::repair::media_stages`]), and given a purpose.

use leviath_core::mime::MimeRegistry;
use panel_spec::contract::media::{AudioSpec, VideoSpec};
use polywright_backend::Parameters;
use polywright_core::capability::resolve::bare_id;
use polywright_core::item::ItemKey;
use polywright_core::kind::Contract;
use polywright_core::specialist::stage_models;
use serde_json::{Value, json};

use crate::repair::stage_needs;
use crate::service::Service;

/// The model parameter Leviath's providers read a sound's or clip's length
/// from, in whole seconds.
pub(crate) const DURATION: &str = "duration";

/// Send each stage of `graph` that makes a sound or clip (its writes are
/// audio or video) the length `seconds`, as [`DURATION`] in its model's
/// `params.extra`, rounded up to a whole second (Leviath refuses a
/// fraction, and a provider asked for nothing runs at its own default,
/// which can be longer and cost more); the stages set. Only a stage whose
/// first model `takes` the parameter is sent it: a provider drops one its
/// model doesn't list (a music model on a gateway makes what it makes
/// whatever it is sent), so a stage whose model isn't known to take it is
/// sent nothing, and its brief states the length alone. A design never
/// bakes one in: it would be the same for every item.
pub(crate) fn set_length(
    graph: &mut Value,
    registry: &MimeRegistry,
    seconds: f64,
    takes: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    let whole = seconds.ceil().max(1.0);
    let timed = |pattern: &String| pattern.starts_with("audio/") || pattern.starts_with("video/");
    let named = stage_models(graph);
    let makers: Vec<usize> = stage_needs(graph, registry)
        .iter()
        .enumerate()
        .filter(|(_, need)| need.writes.iter().any(timed))
        .map(|(at, _)| at)
        .filter(|at| {
            let first = named.get(*at).and_then(|stage| stage.models.first());
            first.is_some_and(|model| takes(model))
        })
        .collect();
    let mut set = Vec::new();
    for at in makers {
        let stage = &mut graph["stages"][at];
        stage["model"]["params"]["extra"][DURATION] = json!(whole);
        set.push(stage["name"].as_str().unwrap_or_default().to_string());
    }
    set
}

impl Service {
    /// [`Service::send_length`] for a task filling the part `slot` of the
    /// item `target` (`kind/id`): the stages of `graph` it was sent to.
    pub(crate) fn length_to(
        &self,
        (target, slot): (Option<&str>, Option<&str>),
        graph: &mut Value,
    ) -> Vec<String> {
        let seconds = self.spec_length(target, slot);
        let (Some(seconds), Ok((_, registry))) = (seconds, self.kinds()) else {
            return Vec::new();
        };
        let known = self.model_parameters();
        let takes = |model: &str| {
            let listed = known.get(bare_id(model));
            listed.is_some_and(|listed| listed.iter().any(|name| name == DURATION))
        };
        set_length(graph, &registry, seconds, &takes)
    }

    /// The request parameters each model takes, by its bare name, where the
    /// backend lists them; none when it lists none or can't be read.
    fn model_parameters(&self) -> Parameters {
        let listed = self.runtime.block_on(self.backend.model_parameters());
        listed.unwrap_or_else(|error| {
            tracing::warn!(%error, "the models' parameters could not be read");
            Parameters::new()
        })
    }

    /// The length the part a task fills on `target` (`kind/id`) is made
    /// at: the item's `audio@1` or `video@1` spec's `seconds`, resolved as
    /// the item is saved (the part `slot`, else the first such part of its
    /// kind). `None` with no target, no such part, or no `seconds`.
    pub(crate) fn spec_length(&self, target: Option<&str>, slot: Option<&str>) -> Option<f64> {
        let target = ItemKey::parse(target?).ok()?;
        let (catalog, _) = self.kinds().ok()?;
        let fields = self
            .item(&target)
            .ok()
            .flatten()
            .map(|item| item.fields)
            .unwrap_or_default();
        let def = catalog.get(target.kind.as_str())?;
        let slot = crate::limits::timed_slot(def, slot)?;
        let spec = catalog
            .part_spec(target.kind.as_str(), &slot.name, &fields)
            .and_then(Result::ok)?;
        match spec.contract.contract {
            Contract::Audio => AudioSpec::of(&spec.spec).and_then(|audio| audio.seconds),
            _ => VideoSpec::of(&spec.spec).and_then(|video| video.seconds),
        }
    }
}

#[cfg(test)]
mod tests;
