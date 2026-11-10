//! The providers PolyWright offers: one catalog, one visibility filter.
//!
//! OpenRouter is the default, a ChatGPT sign-in comes next, and Meta is kept
//! for anyone already connected but is never shown. Every list the UI draws
//! and every sentence it writes about connecting goes through [`shown`], so a
//! hidden provider cannot leak into the interface.

use crate::capability::{ConnectHow, ProviderAuth};

/// Whether the UI names a provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Visibility {
    /// Listed and named in the UI.
    Shown,
    /// Works when connected, but the UI never lists or names it.
    Hidden,
}

/// One provider PolyWright knows how to connect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProviderEntry {
    /// Leviath's id for the provider.
    pub id: &'static str,
    /// The name to show.
    pub name: &'static str,
    /// How it proves who the user is.
    pub auth: ProviderAuth,
    /// Where the user makes a key, for an API-key provider.
    pub key_url: Option<&'static str>,
    /// What the provider calls its key.
    pub key_name: &'static str,
    /// What the provider's account is called, such as `ChatGPT`.
    pub account_name: &'static str,
    /// The environment variable Leviath also reads a key from.
    pub env_var: Option<&'static str>,
    /// How to get a key, one step each.
    pub steps: &'static [&'static str],
    /// Where it ranks: lower is preferred.
    pub tier: u8,
    /// Whether the UI names it.
    pub visibility: Visibility,
}

/// Every provider PolyWright knows, best first.
pub const CATALOG: [ProviderEntry; 3] = [
    ProviderEntry {
        id: "openrouter",
        name: "OpenRouter",
        auth: ProviderAuth::ApiKey,
        key_url: Some("https://openrouter.ai/keys"),
        key_name: "API key",
        account_name: "OpenRouter",
        env_var: Some("OPENROUTER_API_KEY"),
        steps: &[
            "Create an account at openrouter.ai.",
            "Open Keys in your account menu.",
            "Create a key.",
            "Paste it here.",
        ],
        tier: 0,
        visibility: Visibility::Shown,
    },
    ProviderEntry {
        id: "codex",
        name: "ChatGPT (OpenAI)",
        auth: ProviderAuth::SignIn,
        key_url: None,
        key_name: "",
        account_name: "ChatGPT",
        env_var: None,
        steps: &[],
        tier: 1,
        visibility: Visibility::Shown,
    },
    ProviderEntry {
        id: "meta",
        name: "Meta",
        auth: ProviderAuth::ApiKey,
        key_url: Some("https://dev.meta.ai"),
        key_name: "API key",
        account_name: "Meta",
        env_var: Some("META_AI_API_KEY"),
        steps: &[],
        tier: 2,
        visibility: Visibility::Hidden,
    },
];

/// The provider a fresh install uses.
pub const DEFAULT_PROVIDER: &str = "openrouter";

/// The catalog entry for `id`, shown or not.
pub fn entry(id: &str) -> Option<&'static ProviderEntry> {
    CATALOG.iter().find(|entry| entry.id == id)
}

/// The providers the UI may name, best first. The one visibility filter.
pub fn shown() -> impl Iterator<Item = &'static ProviderEntry> {
    CATALOG
        .iter()
        .filter(|entry| entry.visibility == Visibility::Shown)
}

/// Whether the UI may name `id`.
pub fn is_shown(id: &str) -> bool {
    shown().any(|entry| entry.id == id)
}

/// Whether `id` is in the catalog and hidden: never named, never offered.
/// One outside the catalog is the user's own and may be named.
pub fn is_hidden(id: &str) -> bool {
    entry(id).is_some_and(|entry| entry.visibility == Visibility::Hidden)
}

/// What to call `id` in a sentence: its shown name, `hidden` for a hidden
/// one, and its id for one outside the catalog (the user's own).
pub fn named<'a>(id: &'a str, hidden: &'a str) -> &'a str {
    match entry(id) {
        Some(entry) if entry.visibility == Visibility::Hidden => hidden,
        Some(entry) => entry.name,
        None => id,
    }
}

/// Where `id` ranks, lower first; [`usize::MAX`] for one not in the catalog.
pub fn tier(id: &str) -> usize {
    entry(id).map_or(usize::MAX, |entry| usize::from(entry.tier))
}

/// The name to show for `id`, or `None` when it is unknown or hidden.
pub fn display_name(id: &str) -> Option<&'static str> {
    shown().find(|entry| entry.id == id).map(|entry| entry.name)
}

impl ProviderEntry {
    /// How to connect this provider. Defined for the two ways the catalog
    /// uses, [`ProviderAuth::ApiKey`] and [`ProviderAuth::SignIn`]; every
    /// catalog entry has one of them.
    pub fn connect_how(&self) -> ConnectHow {
        match self.auth {
            ProviderAuth::SignIn => ConnectHow::SignIn {
                provider: self.id.to_string(),
            },
            ProviderAuth::ApiKey | ProviderAuth::None | ProviderAuth::Other => ConnectHow::ApiKey {
                provider: self.id.to_string(),
                get_key_url: self.key_url.map(str::to_string),
                steps: self.steps.iter().map(|step| step.to_string()).collect(),
            },
        }
    }
}

/// The fewest characters a pasted key can have and still be a key.
pub const MIN_KEY_CHARS: usize = 12;

/// What is wrong with `key` as pasted, in plain words, or `None` when it
/// looks like a key: something long enough, with no spaces in it. The
/// launcher and a project's service both check a key with it before it is
/// stored.
pub fn key_problem(key: &str) -> Option<&'static str> {
    if key.is_empty() {
        Some("Paste your API key first.")
    } else if key.chars().any(char::is_whitespace) {
        Some(
            "That doesn’t look like an API key — it has spaces in it. Copy just the key and paste it again.",
        )
    } else if key.chars().count() < MIN_KEY_CHARS {
        Some("That key looks too short. Copy the whole key and paste it again.")
    } else {
        None
    }
}

/// What to say when no provider is shown.
const CONNECT_FALLBACK: &str = "Connect a model provider in Settings.";

/// The sentence that tells the user how to connect, built from the shown
/// providers: "Add an OpenRouter key or sign in with ChatGPT in Settings."
pub fn connect_sentence() -> String {
    sentence_for(&shown().collect::<Vec<_>>())
}

/// The connect sentence for `entries`, or a plain one when there are none.
fn sentence_for(entries: &[&ProviderEntry]) -> String {
    let ways: Vec<String> = entries
        .iter()
        .map(|entry| match entry.auth {
            ProviderAuth::SignIn => format!("sign in with {}", entry.account_name),
            ProviderAuth::ApiKey | ProviderAuth::None | ProviderAuth::Other => {
                add_key(entry.account_name)
            }
        })
        .collect();
    let sentence = ways.join(" or ");
    let mut letters = sentence.chars();
    let Some(first) = letters.next() else {
        return CONNECT_FALLBACK.to_string();
    };
    format!(
        "{}{} in Settings.",
        first.to_ascii_uppercase(),
        letters.as_str()
    )
}

/// "add an OpenRouter key", with the article that fits `name`.
fn add_key(name: &str) -> String {
    let article = match name.starts_with(['A', 'E', 'I', 'O', 'U']) {
        true => "an",
        false => "a",
    };
    format!("add {article} {name} key")
}

#[cfg(test)]
mod tests;
