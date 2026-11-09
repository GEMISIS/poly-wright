//! The rules and words of the provider commands, shared by a project's
//! service and the launcher: which providers a command may name, what a
//! key must look like, which way a provider connects, and where a key
//! goes. Both callers implement [`ProviderOps`] over their own Leviath and
//! credential store and say exactly the same thing, so there is one set of
//! texts, and none of them names a hidden provider.

use crate::capability::ProviderAuth;
use crate::provider_view;
use crate::providers::{self, ProviderEntry};
use crate::secret::Secret;
use crate::setup::PreferenceChange;

/// Why a provider command names a provider PolyWright does not offer.
pub const UNKNOWN_PROVIDER: &str =
    "PolyWright doesn’t offer that provider. Choose one from Settings › Providers.";

/// Why a sign-in waits for Leviath.
pub const SIGN_IN_NEEDS_LEVIATH: &str =
    "Signing in goes through Leviath, which isn’t ready yet. Check it in Settings, then try again.";

/// Why a sign-in came to nothing.
pub const SIGN_IN_UNFINISHED: &str =
    "The sign-in wasn’t finished in the browser, so nothing changed. Try again when you’re ready.";

/// Why PolyWright stopped waiting for a sign-in it could no longer check.
pub const SIGN_IN_INTERRUPTED: &str = "PolyWright stopped checking whether the sign-in finished. Check Settings › Providers, and sign in again if it isn’t connected.";

/// The shown provider `provider`, or why a command may not name it.
pub fn offered(provider: &str) -> Result<&'static ProviderEntry, String> {
    provider_view::offered(provider).ok_or_else(|| UNKNOWN_PROVIDER.to_string())
}

/// The provider a key is for, and the key as pasted with its edges
/// trimmed, or why it cannot be stored: an unknown provider, one that signs
/// in instead, or something that is not a key.
pub fn key_command(
    provider: &str,
    key: &Secret,
) -> Result<(&'static ProviderEntry, Secret), String> {
    let entry = offered(provider)?;
    if entry.auth != ProviderAuth::ApiKey {
        return Err(format!(
            "{} connects with a sign-in, not a key.",
            entry.name
        ));
    }
    let text = key.expose().trim();
    if let Some(problem) = providers::key_problem(text) {
        return Err(problem.to_string());
    }
    Ok((entry, Secret::new(text.to_string())))
}

/// The provider to sign in to, or why it cannot be: an unknown provider,
/// or one that takes a key instead.
pub fn sign_in_command(provider: &str) -> Result<&'static ProviderEntry, String> {
    let entry = offered(provider)?;
    match entry.auth {
        ProviderAuth::SignIn => Ok(entry),
        ProviderAuth::ApiKey | ProviderAuth::None | ProviderAuth::Other => Err(format!(
            "{} connects with a key, not a sign-in.",
            entry.name
        )),
    }
}

/// Why a sign-in did not go through.
pub fn sign_in_failed(entry: &ProviderEntry) -> String {
    format!(
        "Signing in to {} didn’t go through. Check Leviath, then try again.",
        entry.account_name
    )
}

/// Why a sign-out did not go through.
pub fn sign_out_failed(entry: &ProviderEntry) -> String {
    format!(
        "Couldn’t sign out of {}. Check Leviath, then try again.",
        entry.account_name
    )
}

/// Why PolyWright's copy of a key could not be forgotten.
pub fn key_not_forgotten(entry: &ProviderEntry) -> String {
    format!(
        "Couldn’t forget the {} key — this computer’s password storage didn’t answer. Unlock it and try again.",
        entry.name
    )
}

/// What is said when Leviath kept its copy of a key PolyWright forgot,
/// because it refused or was not ready.
pub fn leviath_keeps_key(entry: &ProviderEntry) -> String {
    format!(
        "PolyWright forgot its copy, but Leviath may still hold a key for {}. Check Leviath, then forget it again.",
        entry.name
    )
}

/// Why specialists still cannot use `provider` after the user asked; a
/// hidden provider is "your key".
pub fn not_preferred(provider: &str) -> String {
    let what = providers::display_name(provider).unwrap_or("your key");
    format!(
        "Leviath didn’t take the change, so specialists still can’t use {what}. Check Leviath, then try again."
    )
}

/// The action that lets specialists use the provider called `name`, and
/// the button that confirms it: "Let specialists use OpenRouter".
pub fn let_specialists_use(name: &str) -> String {
    format!("Let specialists use {name}")
}

/// What letting specialists use the provider called `name` asks first: it
/// changes the user's Leviath setup, a one-way door.
pub fn let_specialists_use_confirm(name: &str) -> String {
    format!(
        "This adds {name} to the end of your Leviath provider preference, so the providers you \
         already put first still come first wherever they serve a model. It changes your \
         Leviath setup, which PolyWright can’t undo for you."
    )
}

/// Why specialists cannot use the connected provider called `name` yet.
pub fn specialists_left_out(name: &str) -> String {
    format!(
        "Specialists can’t use {name} yet: Leviath only runs them on the providers it prefers, \
         and {name} isn’t one of them."
    )
}

/// What is said when PolyWright filled Leviath's empty provider preference
/// with `added`, or `None` when it added nothing shown. True whenever a
/// fill happened: Leviath had no preference before.
pub fn filled_notice(change: &PreferenceChange) -> Option<String> {
    let name = change
        .added
        .iter()
        .find_map(|id| providers::display_name(id))?;
    Some(format!(
        "Specialists will use {name}, since Leviath had no provider preference yet."
    ))
}

/// Where keys go: Leviath's own settings, and PolyWright's own item.
pub trait ProviderOps {
    /// Whether Leviath was ready at its last check.
    fn leviath_ready(&self) -> bool;
    /// Give Leviath `key` for `provider`, filling an empty preference.
    fn share_key(&self, provider: &str, key: &Secret) -> Result<PreferenceChange, String>;
    /// Keep `key` for `provider` in PolyWright's own item.
    fn store_own(&self, provider: &str, key: &Secret) -> Result<(), String>;
}

/// What storing a key came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyStored {
    /// Leviath keeps it, in its own store, with what it added to the
    /// preference.
    InLeviath(PreferenceChange),
    /// PolyWright keeps it, in its own item: Leviath was not ready, or it
    /// refused the key (why, then).
    Own {
        /// Why Leviath refused it, when it was asked.
        refused: Option<String>,
    },
    /// Neither kept it.
    Lost {
        /// Why Leviath refused it, when it was asked.
        refused: Option<String>,
        /// Why PolyWright's own item refused it.
        store: String,
    },
}

impl KeyStored {
    /// What to tell the user about `entry`'s key, or `None` when all went
    /// well. Error text from Leviath or the store is for the log, never
    /// these words.
    pub fn problem(&self, entry: &ProviderEntry) -> Option<String> {
        match self {
            Self::InLeviath(_) | Self::Own { refused: None } => None,
            Self::Own { refused: Some(_) } => Some(format!(
                "Leviath didn’t take your {} key, so specialists can’t use it yet. It is saved for the Project Agent; check Leviath, then save it again.",
                entry.name
            )),
            Self::Lost { .. } => Some(format!(
                "Couldn’t save your {} key — this computer’s password storage didn’t answer. Unlock it and try again.",
                entry.name
            )),
        }
    }

    /// What Leviath and the store said, for the log.
    pub fn errors(&self) -> Vec<String> {
        match self {
            Self::InLeviath(_) => Vec::new(),
            Self::Own { refused } => refused.iter().cloned().collect(),
            Self::Lost { refused, store } => {
                refused.iter().cloned().chain([store.clone()]).collect()
            }
        }
    }
}

/// Store `key` for `provider`: in Leviath's own store when it is ready,
/// otherwise, or when Leviath refuses it, in PolyWright's own item.
pub fn store_key(ops: &dyn ProviderOps, provider: &str, key: &Secret) -> KeyStored {
    let refused = match ops.leviath_ready() {
        true => match ops.share_key(provider, key) {
            Ok(change) => return KeyStored::InLeviath(change),
            Err(why) => Some(why),
        },
        false => None,
    };
    match ops.store_own(provider, key) {
        Ok(()) => KeyStored::Own { refused },
        Err(store) => KeyStored::Lost { refused, store },
    }
}

#[cfg(test)]
mod tests;
