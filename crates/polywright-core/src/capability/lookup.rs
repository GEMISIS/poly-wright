//! Which models can handle one content type, for an agent that picks them.
//!
//! The agent creator names each stage's models itself. A listing of every
//! model is not enough for that: a type alone does not say which model
//! serves (a music model puts out `audio/*` but cannot make a sound
//! effect), and a text format such as TOML needs no model at all.
//! [`find_models`] answers one question at a time, from what Leviath
//! reports and what PolyWright knows:
//!
//! - **text** ([`Answer::Text`]): any text model reads and writes it, so a
//!   stage declares no model for it;
//! - **unknown** ([`Answer::Unknown`]): no row of the mime registry knows
//!   the type, so the agent works out what it is and registers it;
//! - **candidates** ([`Answer::Candidates`]): every model whose types fit,
//!   ranked, each with whether it is connected, how well it suits the
//!   purpose ([`Fitness`]) and why, the unfit ones last and marked never to
//!   declare; then the providers made for the purpose that the user has not
//!   connected yet ([`purposes::makers`]), to connect before use.
//!
//! The ranking is the resolver's ([`super::resolve`]): suited before
//! unverified, then the model's place in the role lists, then the user's provider order,
//! then the price; connected models before those that need connecting.

use std::collections::BTreeMap;

use leviath_core::mime::registry::MimeRow;
use leviath_core::mime::{MimeRegistry, MimeType};
use serde::{Deserialize, Serialize};

use super::purposes::{self, Fitness};
use super::resolve::{self, Catalog, StageNeed};
use super::routing::{self, UnfitModel};
use super::{Direction, ModelInfo, ModelRoute, ProviderInfo, can_browse, suits_all};

/// What an agent asks: which models handle `mime` in `direction`, for
/// `purpose` when it makes media, on a stage that calls tools when
/// `needs_tools`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Query {
    /// The mime type, `type/subtype`, or a family such as `audio/*`.
    pub mime: String,
    /// Whether the stage's model reads it or writes it.
    pub direction: Direction,
    /// What the media is for when the stage makes it: `music`,
    /// `sound_effect`, `speech`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
    /// Whether the stage calls tools, so its model must take them.
    #[serde(default)]
    pub needs_tools: bool,
    /// One family of models to list whole (`gemini`, `gpt`), by the
    /// first word of their names ([`family_of`]); none lists the best few
    /// of every family.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
}

/// One model that handles the type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Candidate {
    /// Its provider and id.
    pub route: ModelRoute,
    /// The name a stage's model list gives it: bare, the route being
    /// Leviath's.
    pub name: String,
    /// Whether its provider is connected, so a run can use it now.
    pub configured: bool,
    /// How well it suits the purpose. An unfit model is never declared.
    pub fitness: Fitness,
    /// Why, each in a few words.
    pub reasons: Vec<String>,
}

/// A provider made for the purpose that the user has not connected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MakerOption {
    /// The Leviath provider's id.
    pub provider: String,
    /// What its models for the purpose are called, such as `Lyria`.
    pub family: String,
    /// Where the user makes a key for it, when PolyWright knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_url: Option<String>,
}

/// What [`find_models`] answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "answer")]
pub enum Answer {
    /// A text format: any text model handles it, so declare no model.
    Text {
        /// The type asked about.
        mime: String,
    },
    /// No row of the mime registry knows the type: work out what it is and
    /// register it.
    Unknown {
        /// The type asked about.
        mime: String,
    },
    /// The models that handle it, best first, the unfit last.
    Candidates {
        /// The type asked about.
        mime: String,
        /// Whether the model reads it or writes it.
        direction: Direction,
        /// The purpose asked about, normalized.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        purpose: Option<String>,
        /// The one family asked for, lowercase, when one was.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        family: Option<String>,
        /// The models, ranked.
        candidates: Vec<Candidate>,
        /// The providers made for the purpose to connect before use.
        makers: Vec<MakerOption>,
    },
}

/// What the app writes for the model tools before the agent creator runs:
/// Leviath's catalog, the models a run showed cannot do a purpose, and the
/// mime registry's rows.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ModelSnapshot {
    /// Every model Leviath knows.
    #[serde(default)]
    pub models: Vec<ModelInfo>,
    /// Every provider it knows.
    #[serde(default)]
    pub providers: Vec<ProviderInfo>,
    /// The user's provider order for bare names.
    #[serde(default)]
    pub order: Vec<String>,
    /// Models a run showed cannot do a purpose.
    #[serde(default)]
    pub unfit: Vec<UnfitModel>,
    /// The mime registry's rows, by type or pattern, as they resolve.
    #[serde(default)]
    pub mime_rows: BTreeMap<String, MimeRow>,
}

/// Where the snapshot's rows say they come from.
pub const SNAPSHOT_SOURCE: &str = "snapshot";

impl ModelSnapshot {
    /// The rows of `registry`, every key it holds, as written.
    pub fn rows_of(registry: &MimeRegistry) -> BTreeMap<String, MimeRow> {
        registry
            .keys()
            .into_iter()
            .filter_map(|(key, _)| registry.row(&key).cloned().map(|row| (key, row)))
            .collect()
    }

    /// The registry its rows make. Rows that don't load leave the built-in
    /// registry.
    pub fn registry(&self) -> MimeRegistry {
        // Every field of a row is a plain value, so writing it as TOML
        // cannot fail.
        let table = toml::Table::try_from(&self.mime_rows).unwrap_or_default();
        MimeRegistry::empty()
            .layered(&table, SNAPSHOT_SOURCE)
            .unwrap_or_default()
    }

    /// [`find_models`] for `query` against it.
    pub fn find(&self, query: &Query) -> Answer {
        let catalog = Catalog {
            models: &self.models,
            providers: &self.providers,
            order: &self.order,
        };
        find_models(query, &catalog, &self.unfit, &self.registry())
    }
}

/// What the registry says a type is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Known {
    /// Text any text model handles.
    Text,
    /// Media a model has to handle.
    Media,
    /// Nothing in the registry knows it.
    Unknown,
}

/// What `registry` knows of `mime`: a row for the type itself, for its
/// family (`audio/*`) or for a structured suffix (`+json`) makes it known,
/// and the row it resolves to says whether it is text. The floor row
/// (`*/*`), which treats any type as text, does not make a type known.
fn known(mime: &str, registry: &MimeRegistry) -> Known {
    let as_known = |text: bool| match text {
        true => Known::Text,
        false => Known::Media,
    };
    if mime.ends_with("/*") {
        return registry
            .row(mime)
            .map_or(Known::Unknown, |row| as_known(row.text.unwrap_or(false)));
    }
    let Ok(parsed) = MimeType::parse(mime) else {
        return Known::Unknown;
    };
    let suffix = parsed
        .subtype()
        .rsplit_once('+')
        .map(|(_, suffix)| format!("application/{suffix}"));
    let keys = [
        Some(mime.to_string()),
        Some(parsed.family_pattern()),
        suffix,
    ];
    let found = keys.iter().flatten().any(|key| registry.row(key).is_some());
    match found {
        true => as_known(registry.info(&parsed).text),
        false => Known::Unknown,
    }
}

/// `mime` without parameters or surrounding space, in lowercase.
fn essence(mime: &str) -> String {
    let bare = mime.split(';').next().unwrap_or_default();
    bare.trim().to_ascii_lowercase()
}

/// Which models can handle what `query` asks, as `catalog` reports, with
/// the models in `unfit` (each marked for a purpose a run showed it can't
/// do) unfit for that purpose, and `registry` saying what the type is.
pub fn find_models(
    query: &Query,
    catalog: &Catalog<'_>,
    unfit: &[UnfitModel],
    registry: &MimeRegistry,
) -> Answer {
    let mime = essence(&query.mime);
    match known(&mime, registry) {
        Known::Text => return Answer::Text { mime },
        Known::Unknown => return Answer::Unknown { mime },
        Known::Media => {}
    }
    let purpose = query
        .purpose
        .as_deref()
        .map(purposes::normalize)
        .filter(|purpose| !purpose.is_empty() && query.direction == Direction::Write);
    let (reads, writes) = match query.direction {
        Direction::Read => (vec![mime.clone()], Vec::new()),
        Direction::Write => (Vec::new(), vec![mime.clone()]),
    };
    let stage = StageNeed {
        stage: "the stage".to_string(),
        reads,
        writes,
        tools: query.needs_tools,
        purpose: purpose.clone(),
        ..StageNeed::default()
    };
    let needs = stage.content();
    // A mark that lapsed (a model its provider couldn't serve a while ago)
    // counts as none.
    let now = crate::clock::Timestamp::now();
    let mut fitting: Vec<(Fitness, Option<&UnfitModel>, ModelInfo)> =
        routing::candidates(&mime, query.direction, catalog)
            .into_iter()
            .filter(|model| !stage.browses() || can_browse(model))
            .map(|model| {
                let marked = purpose.as_deref().and_then(|purpose| {
                    let id = resolve::bare_id(&model.model);
                    unfit.iter().find(|mark| mark.marks(id, purpose, now))
                });
                let fitness = match marked {
                    Some(_) => Fitness::Unfit,
                    None => suits_all(&model, &needs),
                };
                (fitness, marked, model)
            })
            .collect();
    fitting.sort_by(|(a_fit, _, a), (b_fit, _, b)| {
        let a_key = resolve::key(a, &needs, catalog.order, &stage);
        let b_key = resolve::key(b, &needs, catalog.order, &stage);
        (*a_fit == Fitness::Unfit, !a.configured, a_key).cmp(&(
            *b_fit == Fitness::Unfit,
            !b.configured,
            b_key,
        ))
    });
    let family = query
        .family
        .as_deref()
        .map(|family| family.trim().to_ascii_lowercase())
        .filter(|family| !family.is_empty());
    let candidates = fitting
        .iter()
        .filter(|(_, _, model)| {
            let name = resolve::bare_id(&model.model);
            family
                .as_ref()
                .is_none_or(|family| family_of(name) == *family)
        })
        .map(|(fitness, marked, model)| candidate(model, *fitness, *marked, purpose.as_deref()))
        .collect();
    let makers = purpose
        .as_deref()
        .map(purposes::makers)
        .unwrap_or_default()
        .into_iter()
        .filter(|maker| {
            !catalog
                .providers
                .iter()
                .any(|known| known.id == maker.provider && known.configured)
        })
        .map(|maker| MakerOption {
            provider: maker.provider,
            family: maker.family,
            key_url: maker.key_url,
        })
        .collect();
    Answer::Candidates {
        mime,
        direction: query.direction,
        purpose,
        family,
        candidates,
        makers,
    }
}

/// `model` as a candidate that suits the purpose as `fitness` says,
/// `marked` when a run showed it can't do it.
fn candidate(
    model: &ModelInfo,
    fitness: Fitness,
    marked: Option<&UnfitModel>,
    purpose: Option<&str>,
) -> Candidate {
    let mut reasons = Vec::new();
    match (purpose, marked, fitness) {
        (Some(purpose), Some(mark), _) => reasons.push(format!(
            "a run showed it can't do {purpose} ({}): never declare it",
            mark.reason.trim().trim_end_matches('.')
        )),
        (Some(purpose), None, Fitness::Unfit) => {
            reasons.push(format!("known not to do {purpose}: never declare it"));
        }
        (Some(purpose), None, Fitness::Verified) => reasons.push(format!("made for {purpose}")),
        (Some(purpose), None, Fitness::Unverified) => {
            reasons.push(format!("not known to be made for {purpose}"));
        }
        (None, _, _) => {}
    }
    reasons.push(match model.configured {
        true => "connected".to_string(),
        false => format!("connect {} to use", model.provider),
    });
    if model.supports_tools {
        reasons.push("takes tools".to_string());
    }
    Candidate {
        route: ModelRoute {
            provider: model.provider.clone(),
            model: model.model.clone(),
        },
        name: resolve::bare_id(&model.model).to_string(),
        configured: model.configured,
        fitness,
        reasons,
    }
}

/// The family of the model `name` (bare): the letters its name starts
/// with, lowercase (`gemini` for `gemini-3-pro`, `qwen` for `qwen2.5-vl`),
/// or its first word when it starts with none.
pub fn family_of(name: &str) -> String {
    let letters: String = name.chars().take_while(char::is_ascii_alphabetic).collect();
    let word: String = name
        .chars()
        .take_while(|c| !matches!(c, '-' | '.' | '_' | ':'))
        .collect();
    match letters.is_empty() {
        true => word,
        false => letters,
    }
    .to_ascii_lowercase()
}

/// How many models of each family an answer lists in words, the best
/// ([`Answer::words`]); the rest of the family are counted.
pub const PER_FAMILY: usize = 3;

/// How many families an answer lists in words, the best first; the rest
/// are named and counted on one line.
pub const MAX_FAMILIES: usize = 10;

/// The most models one family asked for whole lists in words.
pub const MAX_IN_FAMILY: usize = 40;

/// `candidates`, best first, each name once (a model several providers
/// serve is one name: a stage names it bare and Leviath picks the route),
/// grouped by family ([`family_of`]) in the order of each family's best.
fn by_family(candidates: &[Candidate]) -> Vec<(String, Vec<&Candidate>)> {
    let mut families: Vec<(String, Vec<&Candidate>)> = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for candidate in candidates {
        if !seen.insert(candidate.name.as_str()) {
            continue;
        }
        let family = family_of(&candidate.name);
        match families.iter_mut().find(|(known, _)| *known == family) {
            Some((_, members)) => members.push(candidate),
            None => families.push((family, vec![candidate])),
        }
    }
    families
}

/// `candidate` as a line of an answer.
fn line(candidate: &Candidate) -> String {
    format!(
        "- {} ({}): {}",
        candidate.name,
        candidate.route.provider,
        candidate.reasons.join("; ")
    )
}

impl Answer {
    /// The answer in words, for the agent that asked.
    pub fn words(&self) -> String {
        match self {
            Self::Text { mime } => format!(
                "{mime} is text: any text model reads and writes it. Declare no model and no \
                 need for it."
            ),
            Self::Unknown { mime } => format!(
                "{mime} is an unknown type: no row of the mime registry knows it. Work out what \
                 it is (its family, whether it is text, its file extensions) and register it \
                 with register_mime_type, then ask again."
            ),
            Self::Candidates {
                mime,
                direction,
                purpose,
                family,
                candidates,
                makers,
            } => {
                let verb = match direction {
                    Direction::Read => "read",
                    Direction::Write => "make",
                };
                let what = purpose
                    .as_deref()
                    .map(|purpose| format!(" for {purpose}"))
                    .unwrap_or_default();
                let families = by_family(candidates);
                let mut lines = match family {
                    Some(family) => {
                        let mut lines = vec![format!(
                            "Models of the {family} family that {verb} {mime}{what}, best first:"
                        )];
                        let members = families.iter().flat_map(|(_, members)| members);
                        lines.extend(members.clone().take(MAX_IN_FAMILY).map(|c| line(c)));
                        let more = members.count().saturating_sub(MAX_IN_FAMILY);
                        if more > 0 {
                            lines.push(format!("- and {more} more, not listed"));
                        }
                        if candidates.is_empty() {
                            lines.push(format!("- none in the {family} family"));
                        }
                        lines
                    }
                    None => everyone((verb, mime, &what), &families),
                };
                if !makers.is_empty() {
                    lines.push("Providers made for it that are not connected:".to_string());
                }
                lines.extend(makers.iter().map(|maker| {
                    let key = maker
                        .key_url
                        .as_deref()
                        .map(|url| format!(" (key: {url})"))
                        .unwrap_or_default();
                    format!(
                        "- {} on {}: connect to use{key}",
                        maker.family, maker.provider
                    )
                }));
                lines.join("\n")
            }
        }
    }
}

/// The lines of an answer for no one family: the best [`PER_FAMILY`] of
/// each of the first [`MAX_FAMILIES`] `families`, then the rest counted.
/// Live run 9's answer for image/* ran to 456 lines and run 10's for
/// reading image/* to 22,634 characters: every connected model, many twice,
/// once per provider serving it.
fn everyone(
    (verb, mime, what): (&str, &str, &str),
    families: &[(String, Vec<&Candidate>)],
) -> Vec<String> {
    let models: usize = families.iter().map(|(_, members)| members.len()).sum();
    let mut lines = vec![format!(
        "Models that {verb} {mime}{what}, best first: {models} in {} families, the best \
         {PER_FAMILY} of each listed:",
        families.len()
    )];
    let mut unlisted = Vec::new();
    for (family, members) in families.iter().take(MAX_FAMILIES) {
        lines.extend(members.iter().take(PER_FAMILY).map(|c| line(c)));
        if members.len() > PER_FAMILY {
            unlisted.push(format!("{} more {family}", members.len() - PER_FAMILY));
        }
    }
    if !unlisted.is_empty() {
        lines.push(format!("Not listed: {}.", unlisted.join(", ")));
    }
    let rest: Vec<String> = families
        .iter()
        .skip(MAX_FAMILIES)
        .map(|(family, members)| format!("{family} ({})", members.len()))
        .collect();
    if !rest.is_empty() {
        lines.push(format!(
            "{} more families: {}.",
            rest.len(),
            rest.join(", ")
        ));
    }
    if families.is_empty() {
        lines.push("- none PolyWright knows of".to_string());
    }
    if !unlisted.is_empty() || !rest.is_empty() {
        lines.push(
            r#"Ask again with "family" (such as "gemini") to list one family whole."#.to_string(),
        );
    }
    lines
}

#[cfg(test)]
mod tests;
