//! What a task needs a model to handle, and which model can.
//!
//! A specialist may need a model that reads or writes a content type, such as
//! a 3D model (`model/obj`) or a picture (`image/png`). [`check`] answers
//! from what Leviath reports, its model catalog and its providers, whether a
//! configured model fits ([`CapabilityStatus::Available`]), whether a known
//! provider the user has not set up would ([`CapabilityStatus::NeedsProvider`]),
//! or neither ([`CapabilityStatus::Unknown`]).
//!
//! Connecting a provider is passed straight through to Leviath: PolyWright
//! stores nothing about it, and a key only ever travels as a
//! [`crate::Secret`].

use serde::{Deserialize, Serialize};

/// Whether a model has to take a content type in or hand it back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// The model has to read it: the type is an input.
    Read,
    /// The model has to write it: the type is an output.
    Write,
}

/// One content type a task needs a model to handle.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ContentNeed {
    /// The mime type, lowercase `type/subtype`, such as `model/obj`, or a
    /// family such as `image/*` when any type of it will do.
    pub mime: String,
    /// Whether the model reads it or writes it.
    pub direction: Direction,
    /// Why the task needs it, in a few words the user can read.
    #[serde(default)]
    pub why: String,
    /// What the media is for when the task *makes* it: `music`, `speech`,
    /// `sprite`. A type alone does not say which model serves: a speech chat
    /// model puts out `audio/*` but cannot write a song. PolyWright checks
    /// the model's family against it ([`purposes`]); `None` leaves it to the
    /// type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
}

/// One model Leviath can route to, as PolyWright reads its catalog.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ModelInfo {
    /// The provider that serves it, as a blueprint names it (`anthropic`).
    pub provider: String,
    /// The model id, as the provider names it.
    pub model: String,
    /// The name to show, when the provider gives one.
    #[serde(default)]
    pub display_name: Option<String>,
    /// The mime type patterns it takes, such as `image/*`.
    #[serde(default)]
    pub input_types: Vec<String>,
    /// The mime type patterns it produces.
    #[serde(default)]
    pub output_types: Vec<String>,
    /// Whether it takes tool definitions.
    #[serde(default)]
    pub supports_tools: bool,
    /// Its context window in tokens, when Leviath's catalog says; `None`
    /// when it does not know.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u32>,
    /// Whether its provider is set up, so a run can use it now.
    #[serde(default)]
    pub configured: bool,
    /// What it costs, when Leviath's price file knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pricing: Option<ModelPricing>,
}

/// What a model costs, as Leviath's exact decimals: per million tokens, and
/// per unit for a media model billed by the image, the second of video and
/// so on.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ModelPricing {
    /// Input tokens, per million, in US dollars. Zero for a model billed by
    /// the unit alone.
    pub input_per_mtok: String,
    /// Output tokens, per million, in US dollars. Zero for a model billed by
    /// the unit alone.
    pub output_per_mtok: String,
    /// What it charges per unit of media, for a model billed that way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<UnitPrice>,
}

/// A media model's price for one unit of what it makes or reads.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct UnitPrice {
    /// US dollars for one unit.
    pub usd: String,
    /// What is counted, in Leviath's words: `IMAGE`, `VIDEO_SECOND`,
    /// `AUDIO_HOUR`, `MILLION_CHARS` or `CLIP`.
    pub unit: String,
    /// The short label a price shows after the amount: `img`, `s`, `hr`,
    /// `M chr`, `clip`.
    pub label: String,
}

impl ModelPricing {
    /// What to compare this price with others by: the basis it is charged on
    /// (empty for tokens, else its unit, such as `IMAGE`) and the amount in
    /// millionths of a dollar, for a million input and a million output
    /// tokens together or for one unit. A price on one basis cannot be
    /// converted into another. `None` when a price does not read as a
    /// number.
    pub fn rate(&self) -> Option<(&str, u64)> {
        match &self.unit {
            Some(unit) => Some((unit.unit.as_str(), micros(dollars(&unit.usd)?))),
            None => {
                let total = dollars(&self.input_per_mtok)? + dollars(&self.output_per_mtok)?;
                Some(("", micros(total)))
            }
        }
    }
}

/// A price that reads as a number of dollars, not below zero.
fn dollars(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|v| *v >= 0.0)
}

/// `dollars` in millionths of a dollar. Saturates for an absurd price, which
/// still sorts last.
fn micros(dollars: f64) -> u64 {
    (dollars * 1_000_000.0).round() as u64
}

/// How a provider proves who the user is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderAuth {
    /// An API key.
    ApiKey,
    /// A browser sign-in to a subscription.
    SignIn,
    /// Nothing: a server on this machine, or one that asks for nothing.
    None,
    /// A way this build has no name for.
    Other,
}

/// One provider Leviath knows, set up or not.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ProviderInfo {
    /// The id a blueprint and a config write name it by, such as `openai`.
    pub id: String,
    /// The name to show.
    pub name: String,
    /// How it proves who the user is.
    pub auth: ProviderAuth,
    /// Whether it is set up, so a run may route to it.
    pub configured: bool,
}

/// Where one browser sign-in provider stands in Leviath: what its
/// `providers` query answers.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ProviderState {
    /// The provider's id, such as `codex`.
    pub provider: String,
    /// Whether Leviath's config has it turned on.
    pub enabled: bool,
    /// Whether a sign-in is stored for it.
    pub signed_in: bool,
    /// The signed-in account, when the sign-in names one.
    pub account: Option<String>,
    /// The subscription plan, when the sign-in names one.
    pub plan: Option<String>,
}

/// One model on one provider: what a stage's model list names first.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ModelRoute {
    /// The provider.
    pub provider: String,
    /// The model id on that provider.
    pub model: String,
}

/// How to connect a provider, passed straight through to Leviath.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum ConnectHow {
    /// A provider Leviath supports, which takes an API key.
    ApiKey {
        /// The provider's id.
        provider: String,
        /// Where the user gets a key, when PolyWright knows.
        #[serde(default)]
        get_key_url: Option<String>,
        /// How to get the key, one step each: signing up, picking a plan or
        /// subscription, where the key is made. Empty when PolyWright has
        /// none to give.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        steps: Vec<String>,
    },
    /// A provider Leviath supports, which takes a browser sign-in.
    SignIn {
        /// The provider's id.
        provider: String,
    },
    /// An OpenAI-compatible endpoint, such as a gateway like OpenRouter.
    Endpoint {
        /// The name stages will route to it by.
        name: String,
        /// Where it lives, such as `https://openrouter.ai/api/v1`.
        base_url: String,
        /// The model ids it serves, for when it cannot be asked.
        #[serde(default)]
        models: Vec<String>,
        /// Whether it takes an API key.
        #[serde(default)]
        needs_key: bool,
    },
    /// A Rhai provider script: code that runs on the user's machine, so it is
    /// connected only once the user has read and approved `source`.
    Script {
        /// The provider's name, which is also the script's.
        name: String,
        /// The script's full source.
        source: String,
        /// Where the API it talks to lives, when the script takes one.
        #[serde(default)]
        base_url: Option<String>,
        /// The model ids it serves.
        #[serde(default)]
        models: Vec<String>,
        /// Whether it takes an API key.
        #[serde(default)]
        needs_key: bool,
        /// How to get what it takes, one step each: signing up, picking a
        /// plan or subscription, where the key is made.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        steps: Vec<String>,
    },
}

/// What connecting a provider came to.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "outcome")]
pub enum ConnectOutcome {
    /// It is connected.
    Done,
    /// The user finishes signing in in their browser, at `url`; the provider
    /// is connected once they do.
    OpenInBrowser {
        /// Where to send them.
        url: String,
    },
}

/// A provider the user could connect, and what it would bring.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ProviderOffer {
    /// The provider.
    pub provider: ProviderInfo,
    /// Its models that fit the need, best first.
    pub models: Vec<ModelInfo>,
    /// How to connect it.
    pub how: ConnectHow,
}

/// Whether some model can handle what a task needs.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "status")]
pub enum CapabilityStatus {
    /// A configured model fits: route to it.
    Available {
        /// The model to route to.
        route: ModelRoute,
    },
    /// No configured model fits, but a provider the user has not set up has
    /// one that does.
    NeedsProvider {
        /// What to offer the user.
        offer: ProviderOffer,
    },
    /// Nothing PolyWright knows of fits.
    Unknown,
}

/// What the provider scout found on the web.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ScoutFinding {
    /// What it found, in a sentence or two.
    pub summary: String,
    /// How to connect it.
    pub how: ConnectHow,
    /// The pages it read, as URLs.
    #[serde(default)]
    pub sources: Vec<String>,
    /// What the models it found are made for, in its words, such as
    /// `music`; empty when it did not say.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub serves: Vec<String>,
}

/// Whether the mime type pattern `pattern` covers `mime`.
///
/// `*/*` (or `*`) covers every type, `model/*` covers every `model/...`
/// type, and anything else must be the same type. Case and any parameters
/// (`; charset=utf-8`) are ignored, and an empty pattern covers nothing.
pub fn matches(pattern: &str, mime: &str) -> bool {
    let pattern = essence(pattern);
    let mime = essence(mime);
    if pattern.is_empty() || mime.is_empty() {
        return false;
    }
    if pattern == "*" || pattern == "*/*" {
        return true;
    }
    match pattern.split_once('/') {
        Some((kind, "*")) => mime
            .split_once('/')
            .is_some_and(|(mime_kind, _)| mime_kind == kind),
        _ => pattern == mime,
    }
}

/// Whether a model whose types include `pattern` handles a need for
/// `need`: `pattern` covers it ([`matches()`]), or `need` is a family such as
/// `image/*` and `pattern` is in it, so the model handles some type of that
/// family.
pub fn overlaps(pattern: &str, need: &str) -> bool {
    matches(pattern, need) || (essence(need).ends_with("/*") && matches(need, pattern))
}

/// The medium of `mime`: its first half, in lowercase, without parameters
/// or surrounding space (`image` for ` Image/PNG; q=1`).
pub fn medium(mime: &str) -> String {
    let essence = essence(mime);
    essence.split('/').next().unwrap_or_default().to_owned()
}

/// `mime` without parameters or surrounding space, in lowercase.
fn essence(mime: &str) -> String {
    let bare = mime.split(';').next().unwrap_or_default();
    bare.trim().to_ascii_lowercase()
}

/// How well `model` suits `need`: its family against the purpose of a
/// need to make media; any other need is suited by the type alone.
pub fn suits(model: &ModelInfo, need: &ContentNeed) -> Fitness {
    match (need.direction, need.purpose.as_deref()) {
        (Direction::Write, Some(purpose)) => purposes::fitness(&model.model, purpose),
        _ => Fitness::Verified,
    }
}

/// How well `model` suits the worst of `needs`.
pub fn suits_all(model: &ModelInfo, needs: &[ContentNeed]) -> Fitness {
    needs
        .iter()
        .map(|need| suits(model, need))
        .max()
        .unwrap_or(Fitness::Verified)
}

/// The purpose of the first of `needs` that makes media for one.
pub fn make_purpose(needs: &[ContentNeed]) -> Option<&str> {
    needs
        .iter()
        .filter(|need| need.direction == Direction::Write)
        .find_map(|need| need.purpose.as_deref())
}

/// The least context window, in tokens, a model needs to work a project by
/// browsing it with tools: reading files, searching, following what it
/// finds. A model whose window is not known passes.
pub const BROWSING_CONTEXT: u32 = 64_000;

/// Whether `model` can drive a stage that works with tools: it takes tool
/// definitions, and its context window, when Leviath reports one, is at
/// least [`BROWSING_CONTEXT`].
pub fn can_browse(model: &ModelInfo) -> bool {
    model.supports_tools
        && model
            .context_window
            .is_none_or(|window| window >= BROWSING_CONTEXT)
}

/// Whether `model` can handle every one of `needs`: it takes and puts out
/// their types, and its family is not known to fail a need's purpose.
pub fn handles(model: &ModelInfo, needs: &[ContentNeed]) -> bool {
    needs.iter().all(|need| {
        let patterns = match need.direction {
            Direction::Read => &model.input_types,
            Direction::Write => &model.output_types,
        };
        patterns.iter().any(|pattern| overlaps(pattern, &need.mime))
            && suits(model, need) != Fitness::Unfit
    })
}

/// How good a fitting model is: lower is better. A model made for the
/// purpose comes before one nothing is known of, then the user's provider
/// order decides, with providers it does not name last. (A specialist that
/// uses tools gets only models that [`can_browse`]: that is a filter in
/// [`ranked`], not a rank.)
fn rank(model: &ModelInfo, needs: &[ContentNeed], provider_order: &[String]) -> (Fitness, usize) {
    let place = provider_order
        .iter()
        .position(|provider| *provider == model.provider)
        .unwrap_or(provider_order.len());
    (suits_all(model, needs), place)
}

/// The models of `models` that `keep` accepts and that fit `needs`, best
/// first; equally good ones keep the catalog's order.
fn ranked<'a>(
    models: &'a [ModelInfo],
    needs: &[ContentNeed],
    provider_order: &[String],
    uses_tools: bool,
    keep: &dyn Fn(&ModelInfo) -> bool,
) -> Vec<&'a ModelInfo> {
    let mut fitting: Vec<&ModelInfo> = models
        .iter()
        .filter(|model| keep(model) && handles(model, needs) && (!uses_tools || can_browse(model)))
        .collect();
    fitting.sort_by_key(|model| rank(model, needs, provider_order));
    fitting
}

/// How the user would connect `provider`, or `None` when it is not
/// connected with a key or a sign-in, and so cannot be offered.
pub(crate) fn connect_how(provider: &ProviderInfo) -> Option<ConnectHow> {
    match provider.auth {
        ProviderAuth::ApiKey => Some(ConnectHow::ApiKey {
            provider: provider.id.clone(),
            get_key_url: guide(&provider.id).map(|guide| guide.key_url.to_string()),
            steps: Vec::new(),
        }),
        ProviderAuth::SignIn => Some(ConnectHow::SignIn {
            provider: provider.id.clone(),
        }),
        ProviderAuth::None | ProviderAuth::Other => None,
    }
}

/// Whether a model can handle `needs`, and which.
///
/// A configured model that fits comes first: one with tools when
/// `uses_tools` (a filter: one that cannot [`can_browse`] never fits), then the earliest provider in `provider_order` (the user's
/// preference; a provider it leaves out comes after those it names), then
/// the catalog's own order. Failing that, the best fitting model on a
/// provider that is not set up but that `providers` lists as connected with a
/// key or a sign-in is offered, with all of that provider's fitting models.
/// Otherwise the answer is [`CapabilityStatus::Unknown`].
pub fn check(
    needs: &[ContentNeed],
    models: &[ModelInfo],
    providers: &[ProviderInfo],
    provider_order: &[String],
    uses_tools: bool,
) -> CapabilityStatus {
    let configured = ranked(models, needs, provider_order, uses_tools, &|m| m.configured);
    if let Some(best) = configured.first() {
        return CapabilityStatus::Available {
            route: ModelRoute {
                provider: best.provider.clone(),
                model: best.model.clone(),
            },
        };
    }
    let unconfigured = ranked(models, needs, provider_order, uses_tools, &|m| {
        !m.configured
    });
    // A provider the table says makes the purpose's models comes before a
    // model nothing is known of.
    let verified = unconfigured
        .first()
        .is_some_and(|model| suits_all(model, needs) == Fitness::Verified);
    if let Some((offer, _)) = make_purpose(needs)
        .filter(|_| !verified)
        .and_then(|purpose| purposes::offer_for(purpose, providers))
    {
        return CapabilityStatus::NeedsProvider { offer };
    }
    for candidate in &unconfigured {
        let Some(provider) = providers.iter().find(|p| p.id == candidate.provider) else {
            continue;
        };
        let Some(how) = connect_how(provider) else {
            continue;
        };
        let models = unconfigured
            .iter()
            .filter(|model| model.provider == provider.id)
            .map(|model| (*model).clone())
            .collect();
        return CapabilityStatus::NeedsProvider {
            offer: ProviderOffer {
                provider: provider.clone(),
                models,
                how,
            },
        };
    }
    CapabilityStatus::Unknown
}

/// Where a user gets an API key for one provider, and what the key is
/// called there: data, so every prompt and screen says the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProviderGuide {
    /// The provider's id in Leviath.
    pub provider: &'static str,
    /// The page where the user makes a key.
    pub key_url: &'static str,
    /// What the provider calls the key.
    pub key_name: &'static str,
}

/// The providers PolyWright can say where to get a key for.
pub const PROVIDER_GUIDES: [ProviderGuide; 7] = [
    ProviderGuide {
        provider: "anthropic",
        key_url: "https://console.anthropic.com/settings/keys",
        key_name: "API key",
    },
    ProviderGuide {
        provider: "openai",
        key_url: "https://platform.openai.com/api-keys",
        key_name: "API key",
    },
    ProviderGuide {
        provider: "google",
        key_url: "https://aistudio.google.com/apikey",
        key_name: "Gemini API key",
    },
    ProviderGuide {
        provider: "openrouter",
        key_url: "https://openrouter.ai/keys",
        key_name: "API key",
    },
    ProviderGuide {
        provider: "grok",
        key_url: "https://console.x.ai",
        key_name: "xAI API key",
    },
    ProviderGuide {
        provider: "meshy",
        key_url: "https://www.meshy.ai/settings/api",
        key_name: "API key",
    },
    ProviderGuide {
        provider: "cerebras",
        key_url: "https://cloud.cerebras.ai",
        key_name: "API key",
    },
];

/// Where to get a key for `provider`, when PolyWright knows.
pub fn guide(provider: &str) -> Option<&'static ProviderGuide> {
    PROVIDER_GUIDES
        .iter()
        .find(|guide| guide.provider == provider)
}

pub mod choices;
pub mod clarity;
pub mod formats;
pub mod limits;
pub mod lookup;
pub mod purposes;
pub mod resolve;
pub mod roles;
pub mod routing;
pub mod tools_refused;

pub use purposes::Fitness;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod purpose_tests;
