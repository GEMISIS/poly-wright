//! What a model is made for, as PolyWright knows it.
//!
//! Leviath's catalog says what a model can take in and put out, not what it
//! is for: a speech chat model counts as an `audio/*` maker, though asking it
//! for a song fails. Whether a model serves a task's *purpose* (`music`,
//! `speech`, `sprite`) is PolyWright's call, made from the curated table in
//! `purposes.toml`:
//!
//! - a model of a family that serves the purpose is [`Fitness::Verified`];
//! - one of a family known not to do it is [`Fitness::Unfit`];
//! - any other is [`Fitness::Unverified`]: it may be used when nothing
//!   verified is set up, and the user is told.
//!
//! Alongside the bundled table, fitness reads what PolyWright [`learn`]ed:
//! the models the user connected through the provider scout, each with the
//! purposes the scout found it is made for, kept in the user's settings. A
//! model learned for a purpose is [`Fitness::Verified`] for it, unless the
//! bundled table knows its family does not do it.
//!
//! The same table says which providers make a purpose's models, so a task
//! with none set up can offer to connect one ([`offer_for`]), and which words
//! in a description say what media is for ([`infer`]).

use std::sync::{LazyLock, PoisonError, RwLock};

use serde::{Deserialize, Serialize};

use super::{ConnectHow, ProviderInfo, ProviderOffer, connect_how, overlaps};

/// The bundled table.
const TABLE: &str = include_str!("purposes.toml");

/// How well a model suits a purpose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fitness {
    /// Its family is made for the purpose.
    Verified,
    /// PolyWright knows nothing either way.
    Unverified,
    /// Its family is known not to do it.
    Unfit,
}

/// One model family in the table.
#[derive(Debug, Deserialize)]
struct Family {
    pattern: String,
    #[serde(default)]
    serves: Vec<String>,
    #[serde(default)]
    avoid: Vec<String>,
    /// Globs of ids the row does not cover, though `pattern` does.
    #[serde(default)]
    exclude: Vec<String>,
    provider: String,
    family: String,
    #[serde(default)]
    key_url: Option<String>,
}

/// Words that say what media is for.
#[derive(Debug, Deserialize)]
struct Inference {
    mime: String,
    purpose: String,
    keywords: Vec<String>,
}

/// The table's file.
#[derive(Debug, Deserialize)]
struct Table {
    #[serde(default)]
    family: Vec<Family>,
    #[serde(default)]
    infer: Vec<Inference>,
}

/// The table, parsed once. It is bundled and tested, so it always parses.
static PURPOSES: LazyLock<Table> =
    LazyLock::new(|| toml::from_str(TABLE).expect("purposes.toml parses"));

/// A model the user connected, and the purposes it is made for.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Learned {
    /// The model id, as the provider names it.
    pub model: String,
    /// The purposes it is made for, such as `sound_effect`.
    pub serves: Vec<String>,
}

/// What PolyWright learned, for every project this process opens. Entries
/// are only ever added, so two projects open at once never take each
/// other's away.
static LEARNED: LazyLock<RwLock<Vec<Learned>>> = LazyLock::new(RwLock::default);

/// Add `learned` to what [`fitness`] reads alongside the bundled table.
pub fn learn(learned: &[Learned]) {
    let mut known = LEARNED.write().unwrap_or_else(PoisonError::into_inner);
    for entry in learned {
        let entry = Learned {
            model: id_of(&entry.model),
            serves: entry.serves.iter().map(|word| normalize(word)).collect(),
        };
        if !known.contains(&entry) {
            known.push(entry);
        }
    }
}

/// Whether a model learned as `id` (as [`id_of`] writes it) serves
/// `purpose` (normalized).
fn learned_for(id: &str, purpose: &str) -> bool {
    let known = LEARNED.read().unwrap_or_else(PoisonError::into_inner);
    known
        .iter()
        .any(|entry| entry.model == id && entry.serves.iter().any(|word| word == purpose))
}

/// `purpose` in the form the table uses: lowercase, words joined by `_`.
pub fn normalize(purpose: &str) -> String {
    purpose.trim().to_ascii_lowercase().replace(['-', ' '], "_")
}

/// The purpose of changing a file of the type `mime` in place, keeping its
/// type: `<medium>_edit`, the medium being the type's first half, so
/// `image/png` is `image_edit` and `audio/wav` is `audio_edit`. A model
/// the table knows nothing of for it is unverified, like any purpose.
pub fn edit_of(mime: &str) -> String {
    let medium = super::medium(mime);
    normalize(&format!("{medium}_edit"))
}

/// Whether the glob `pattern` (`*` stands for anything) covers `text`.
fn glob(pattern: &str, text: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut left) = text.strip_prefix(first) else {
        return false;
    };
    let rest: Vec<&str> = parts.collect();
    let Some((last, middle)) = rest.split_last() else {
        return pattern == text;
    };
    for part in middle {
        match left.split_once(part) {
            Some((_, after)) => left = after,
            None => return false,
        }
    }
    left.ends_with(last)
}

/// The id of `model` without a gateway's `vendor/` prefix, lowercase, a
/// model the role table knows by its one name ([`super::resolve::bare_id`]).
fn id_of(model: &str) -> String {
    super::resolve::bare_id(model).to_ascii_lowercase()
}

/// How well `model` (an id, bare or with a vendor prefix) suits `purpose`.
pub fn fitness(model: &str, purpose: &str) -> Fitness {
    let id = id_of(model);
    let purpose = normalize(purpose);
    let kin: Vec<&Family> = PURPOSES
        .family
        .iter()
        .filter(|family| {
            glob(&family.pattern, &id) && !family.exclude.iter().any(|skip| glob(skip, &id))
        })
        .collect();
    let listed = |words: &[String]| words.iter().any(|word| normalize(word) == purpose);
    if kin.iter().any(|family| listed(&family.serves)) {
        Fitness::Verified
    } else if kin.iter().any(|family| listed(&family.avoid)) {
        Fitness::Unfit
    } else if learned_for(&id, &purpose) {
        Fitness::Verified
    } else {
        Fitness::Unverified
    }
}

/// Every purpose PolyWright knows a word for: those the bundled table
/// says a family serves or avoids, those its keywords infer, and those
/// learned from the scout, in the table's form, each once, sorted.
pub fn known() -> Vec<String> {
    let learned = LEARNED.read().unwrap_or_else(PoisonError::into_inner);
    let mut all: Vec<String> = PURPOSES
        .family
        .iter()
        .flat_map(|family| family.serves.iter().chain(&family.avoid))
        .chain(PURPOSES.infer.iter().map(|entry| &entry.purpose))
        .chain(learned.iter().flat_map(|entry| &entry.serves))
        .map(|word| normalize(word))
        .collect();
    all.sort();
    all.dedup();
    all
}

/// A provider whose models are made for a purpose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Maker {
    /// The Leviath provider's id.
    pub provider: String,
    /// What its models for the purpose are called, such as `Lyria`.
    pub family: String,
    /// Where the user makes a key for it, when the table knows.
    pub key_url: Option<String>,
}

/// The providers whose model families serve `purpose`, in the table's order,
/// each once.
pub fn makers(purpose: &str) -> Vec<Maker> {
    let purpose = normalize(purpose);
    let mut found: Vec<Maker> = Vec::new();
    for family in &PURPOSES.family {
        let serves = family.serves.iter().any(|word| normalize(word) == purpose);
        if serves && !found.iter().any(|maker| maker.provider == family.provider) {
            found.push(Maker {
                provider: family.provider.clone(),
                family: family.family.clone(),
                key_url: family.key_url.clone(),
            });
        }
    }
    found
}

/// What may follow a keyword and still be that word: `song` in `songs`,
/// `narrat` in `narration`, but not `score` in `scoreboard`.
const ENDINGS: [&str; 10] = ["", "s", "es", "d", "ed", "ing", "r", "rs", "ion", "ions"];

/// The lowercase words of `text`, split at anything that is not a letter or
/// digit.
fn words_of(text: &str) -> Vec<String> {
    text.to_ascii_lowercase()
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect()
}

/// Whether `keyword` (one word or a phrase, never empty: the table's tests
/// see to it) is in `text`: it starts a word, and only an ordinary ending
/// follows it.
fn mentions(text: &str, keyword: &str) -> bool {
    let (text, keyword) = (words_of(text), words_of(keyword));
    let last = keyword.len();
    text.windows(last).any(|window| {
        window
            .iter()
            .zip(&keyword)
            .enumerate()
            .all(|(at, (word, key))| match at + 1 == last {
                true => word
                    .strip_prefix(key.as_str())
                    .is_some_and(|ending| ENDINGS.contains(&ending)),
                false => word == key,
            })
    })
}

/// The purpose `text` (the words that describe a stage, or an agent or its
/// kinds) says the media `mime` is for, when a keyword in the table is in it
/// as a word: the first of [`infer_all`].
pub fn infer(mime: &str, text: &str) -> Option<String> {
    infer_all(mime, text).into_iter().next()
}

/// Every purpose `text` says the media `mime` is for, in the table's order:
/// a stage that "makes music and sound effects" says two.
pub fn infer_all(mime: &str, text: &str) -> Vec<String> {
    PURPOSES
        .infer
        .iter()
        .filter(|entry| overlaps(&entry.mime, mime))
        .filter(|entry| entry.keywords.iter().any(|word| mentions(text, word)))
        .map(|entry| entry.purpose.clone())
        .collect()
}

/// An offer to connect the first provider that makes `purpose`'s models that
/// is in `providers` and not set up yet, with the key page the table knows
/// for it, and the family it brings. The offer lists no models: the table
/// names families, and Leviath's catalog may not list them until the
/// provider is connected.
pub fn offer_for(purpose: &str, providers: &[ProviderInfo]) -> Option<(ProviderOffer, Maker)> {
    makers(purpose).into_iter().find_map(|maker| {
        let provider = providers
            .iter()
            .find(|known| known.id == maker.provider && !known.configured)?;
        let how = match connect_how(provider)? {
            ConnectHow::ApiKey {
                provider,
                get_key_url,
                steps,
            } => ConnectHow::ApiKey {
                provider,
                get_key_url: maker.key_url.clone().or(get_key_url),
                steps,
            },
            other => other,
        };
        let offer = ProviderOffer {
            provider: provider.clone(),
            models: Vec::new(),
            how,
        };
        Some((offer, maker))
    })
}

#[cfg(test)]
mod tests;
