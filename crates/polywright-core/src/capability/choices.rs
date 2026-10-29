//! Which models a stage can run on, for the user who picks them on an
//! agent's page.
//!
//! A stage that reads or makes media can run on a model that handles every
//! one of its types: [`super::lookup::find_models`] is asked for each, and
//! only the models every answer offers stay, in the order of the first
//! (what it makes before what it reads), with its reasons, which say what
//! it makes. A model known not to serve the stage's purpose is never
//! offered.
//! A type the registry calls text, or does not know, takes no model of its
//! own.
//!
//! A stage that handles only text can run on any model that writes text
//! and, when it calls tools, takes them: ranked as the resolver ranks
//! ([`super::resolve`]), connected models first.
//!
//! Every model is offered by its bare name, the route being Leviath's.

use super::lookup::{Answer, Candidate, ModelSnapshot, Query};
use super::resolve::{self, Catalog, StageNeed, bare_id};
use super::{ContentNeed, Direction, Fitness, ModelInfo, ModelRoute};

/// The models `need`'s stage can run on, as `snapshot` reports them, best
/// first, each named once.
pub fn stage_options(need: &StageNeed, snapshot: &ModelSnapshot) -> Vec<Candidate> {
    let writes = need.writes.iter().map(|mime| (mime, Direction::Write));
    let reads = need.reads.iter().map(|mime| (mime, Direction::Read));
    let mut answers = writes.chain(reads).filter_map(|(mime, direction)| {
        let query = Query {
            mime: mime.clone(),
            direction,
            purpose: need
                .purpose
                .clone()
                .filter(|_| direction == Direction::Write),
            needs_tools: need.tools,
            family: None,
        };
        match snapshot.find(&query) {
            Answer::Candidates { candidates, .. } => Some(candidates),
            Answer::Text { .. } | Answer::Unknown { .. } => None,
        }
    });
    let Some(first) = answers.next() else {
        return text_options(need, snapshot);
    };
    let rest: Vec<Vec<Candidate>> = answers.collect();
    let mut offered: Vec<Candidate> = Vec::new();
    for candidate in first {
        if candidate.fitness == Fitness::Unfit || named(&offered, &candidate.name) {
            continue;
        }
        let everywhere = rest.iter().all(|answer| {
            answer
                .iter()
                .any(|other| other.name == candidate.name && other.fitness != Fitness::Unfit)
        });
        if everywhere {
            offered.push(candidate);
        }
    }
    offered
}

/// Whether `offered` names `name` already.
fn named(offered: &[Candidate], name: &str) -> bool {
    offered.iter().any(|candidate| candidate.name == name)
}

/// The models a stage that handles only text can run on: those that write
/// text and, when it calls tools, take them; best first.
fn text_options(need: &StageNeed, snapshot: &ModelSnapshot) -> Vec<Candidate> {
    let text = [ContentNeed {
        mime: "text/plain".to_string(),
        direction: Direction::Write,
        why: String::new(),
        purpose: None,
    }];
    let catalog = Catalog {
        models: &snapshot.models,
        providers: &snapshot.providers,
        order: &snapshot.order,
    };
    let mut fitting: Vec<&ModelInfo> = catalog
        .models
        .iter()
        .filter(|model| need.runs_on(model, &text))
        .collect();
    fitting.sort_by(|a, b| {
        let a_key = resolve::key(a, &text, catalog.order, need);
        let b_key = resolve::key(b, &text, catalog.order, need);
        (!a.configured, a_key).cmp(&(!b.configured, b_key))
    });
    let mut offered: Vec<Candidate> = Vec::new();
    for model in fitting {
        let name = bare_id(&model.model).to_string();
        if named(&offered, &name) {
            continue;
        }
        let mut reasons = vec![match model.configured {
            true => "connected".to_string(),
            false => format!("connect {} to use", model.provider),
        }];
        if model.supports_tools {
            reasons.push("takes tools".to_string());
        }
        offered.push(Candidate {
            route: ModelRoute {
                provider: model.provider.clone(),
                model: model.model.clone(),
            },
            name,
            configured: model.configured,
            fitness: resolve::key(model, &text, catalog.order, need).0,
            reasons,
        });
    }
    offered
}

#[cfg(test)]
mod tests;
