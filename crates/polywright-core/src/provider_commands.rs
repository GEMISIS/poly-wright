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
use crate::setup::{
    BackendStatus, LEVIATH_OUTDATED, LEVIATH_UPDATE_REMEDY, PreferenceChange, ProviderPreference,
};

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

/// Whether specialists may be let use `provider`, or why a command may not
/// name it: any provider Leviath may hold but a hidden one (or no name at
/// all). One outside the catalog is the user's own, connected in Leviath
/// themselves; Leviath answers whether it has anything set up for it.
pub fn let_use_target(provider: &str) -> Result<(), String> {
    let hidden = providers::entry(provider).is_some() && offered(provider).is_err();
    match hidden || provider.trim().is_empty() {
        true => Err(UNKNOWN_PROVIDER.to_string()),
        false => Ok(()),
    }
}

/// What a text may call `provider`: a shown provider's name, a provider
/// outside the catalog by its id (the user's own), and `fallback` for a
/// hidden one.
fn named<'a>(provider: &'a str, fallback: &'a str) -> &'a str {
    match providers::entry(provider) {
        Some(_) => providers::display_name(provider).unwrap_or(fallback),
        None => provider,
    }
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
    let what = named(provider, "your key");
    format!(
        "Leviath didn’t take the change, so specialists still can’t use {what}. Check Leviath, then try again."
    )
}

/// Why specialists cannot use `provider` when Leviath has nothing set up
/// for it: the fix is connecting it, not checking Leviath. A hidden
/// provider is "that provider".
pub fn nothing_set_up(provider: &str) -> String {
    let what = named(provider, "that provider");
    format!(
        "Leviath has nothing set up for {what} yet, so specialists can’t use it. Connect it first."
    )
}

/// The action that lets specialists use the provider called `name`, and
/// its button: "Let specialists use OpenRouter".
pub fn let_specialists_use(name: &str) -> String {
    format!("Let specialists use {name}")
}

/// Why specialists cannot use the connected provider called `name` yet.
pub fn specialists_left_out(name: &str) -> String {
    format!(
        "Specialists can’t use {name} yet: it isn’t in your Leviath provider list. Adding it \
         puts it last, so your other providers still come first."
    )
}

/// Why Leviath did not take a provider change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeviathError {
    /// Its `lev` is too old for the change: it lacks what `needs` names,
    /// such as "sign out of a provider". The user's remedy is updating
    /// Leviath, a setup item of its own.
    Outdated {
        /// What it could not do, as "too old to …" ends.
        needs: String,
    },
    /// Anything else, for the log.
    Failed(String),
}

impl std::fmt::Display for LeviathError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Outdated { needs } => write!(f, "Leviath (lev) is too old to {needs}"),
            Self::Failed(why) => f.write_str(why),
        }
    }
}

impl From<String> for LeviathError {
    fn from(why: String) -> Self {
        Self::Failed(why)
    }
}

impl From<&str> for LeviathError {
    fn from(why: &str) -> Self {
        Self::Failed(why.to_string())
    }
}

/// The setup item a Leviath too old for PolyWright's provider settings
/// shows until it is checked again: a window's own check cannot see that,
/// since Leviath shows its settings requests only to a settings server.
pub fn outdated_status() -> BackendStatus {
    BackendStatus::NeedsAttention {
        problem: LEVIATH_OUTDATED.to_string(),
        remedy: LEVIATH_UPDATE_REMEDY.to_string(),
    }
}

/// What the user is told when a change needed a newer `lev` than theirs:
/// what it could not do, and how to update.
pub fn outdated_message(needs: &str) -> String {
    format!("{LEVIATH_OUTDATED}: this lev is too old to {needs}. {LEVIATH_UPDATE_REMEDY}")
}

/// Where keys go: Leviath's own settings, and PolyWright's own item; and
/// what the caller remembers of Leviath.
pub trait ProviderOps {
    /// Whether Leviath, at its last check, can start a settings server:
    /// installed, new enough and its daemon this `lev`'s build. It need not
    /// be ready: a Leviath with no provider gets its first one this way.
    fn leviath_can_serve(&self) -> bool;
    /// Give Leviath `key` for `provider`, adding it to the end of the
    /// provider order unless it is already there.
    fn share_key(&self, provider: &str, key: &Secret) -> Result<PreferenceChange, LeviathError>;
    /// Keep `key` for `provider` in PolyWright's own item.
    fn store_own(&self, provider: &str, key: &Secret) -> Result<(), String>;
    /// The key PolyWright's own item keeps for `provider` when Leviath holds
    /// none for it, or `None`.
    fn own_only_key(&self, provider: &str) -> Option<Secret>;
    /// Record what giving Leviath a key added to its provider order.
    fn took(&self, change: &PreferenceChange);
    /// What PolyWright has added to Leviath's provider order so far, as
    /// recorded.
    fn by_polywright(&self) -> Vec<String>;
    /// Take `provider` out of Leviath's provider order when Leviath can no
    /// longer use it. Whether it is gone from Leviath.
    fn withdraw(&self, provider: &str) -> Result<bool, LeviathError>;
    /// Record that `provider`, gone from Leviath, left the provider order.
    fn withdrawn(&self, provider: &str);
    /// Remember `status` as Leviath's until it is checked again.
    fn remember(&self, status: BackendStatus);
    /// Check Leviath again, and remember what it says.
    fn recheck(&self);
}

/// Remember a Leviath too old for a change as a setup item, when `error`
/// says so. Whether it did.
pub fn note_refusal(ops: &dyn ProviderOps, error: &LeviathError) -> bool {
    let outdated = matches!(error, LeviathError::Outdated { .. });
    if outdated {
        ops.remember(outdated_status());
    }
    outdated
}

/// What to tell the user when Leviath refused a change with `error`: how to
/// update it when it is too old (and that is remembered as a setup item),
/// otherwise `otherwise`.
pub fn refusal_text(ops: &dyn ProviderOps, error: &LeviathError, otherwise: String) -> String {
    note_refusal(ops, error);
    match error {
        LeviathError::Outdated { needs } => outdated_message(needs),
        LeviathError::Failed(_) => otherwise,
    }
}

/// After an attempt to take `provider`'s key or sign-in away from
/// Leviath, whether or not it reported success: when PolyWright added it to
/// the provider order and Leviath, read now, can no longer use it, take it
/// back out and drop it from the record, so bare model names never wait on
/// a provider that is gone. One Leviath can still use (a key an environment
/// variable gives, a copy Leviath kept) stays where it is, and one the user
/// put there is left alone. The default provider is never touched. A
/// refusal is only logged (and remembered, when Leviath is too old).
pub fn withdraw(ops: &dyn ProviderOps, provider: &str) {
    if !ops.by_polywright().iter().any(|name| name == provider) {
        return;
    }
    match ops.withdraw(provider) {
        Ok(true) => ops.withdrawn(provider),
        Ok(false) => {}
        Err(error) => {
            tracing::warn!(provider, %error, "Leviath kept a provider in its preference");
            note_refusal(ops, &error);
        }
    }
}

/// What letting specialists use `provider` came to, from Leviath's
/// `answer` to adding it to the end of the provider order: the change,
/// recorded, when it is now preferred; otherwise the words to refuse with:
/// connect it first when Leviath has nothing set up for it, how to update
/// a Leviath too old for the change (remembered as a setup item), or to
/// check Leviath.
pub fn let_use_answer(
    ops: &dyn ProviderOps,
    provider: &str,
    answer: Result<PreferenceChange, LeviathError>,
) -> Result<PreferenceChange, String> {
    match answer {
        Ok(change) if change.standing == ProviderPreference::Preferred => {
            ops.took(&change);
            Ok(change)
        }
        Ok(change) => {
            tracing::warn!(provider, standing = ?change.standing, "Leviath had nothing to add");
            Err(nothing_set_up(provider))
        }
        Err(error) => {
            tracing::warn!(provider, %error, "Leviath did not let specialists use a provider");
            Err(refusal_text(ops, &error, not_preferred(provider)))
        }
    }
}

/// Give Leviath every shown key provider's key that only PolyWright's own
/// item keeps, when Leviath can serve: a key stored before Leviath could
/// take it. Runs only from the user's gesture (a provider command, Check
/// again, `polywright setup` or `polywright key`), never on a passive load.
/// `except` is a provider the command deals with itself, left out. What
/// Leviath added is recorded, and a refusal only logged (and remembered,
/// when Leviath is too old). Whether Leviath took any.
pub fn offer_own_keys(ops: &dyn ProviderOps, except: Option<&str>) -> bool {
    if !ops.leviath_can_serve() {
        return false;
    }
    let mut took = false;
    let offered = providers::shown()
        .filter(|entry| entry.auth == ProviderAuth::ApiKey && Some(entry.id) != except);
    for entry in offered {
        let Some(key) = ops.own_only_key(entry.id) else {
            continue;
        };
        match ops.share_key(entry.id, &key) {
            Ok(change) => {
                ops.took(&change);
                took = true;
            }
            Err(error) => {
                tracing::warn!(provider = entry.id, %error, "Leviath did not take a key PolyWright keeps");
                note_refusal(ops, &error);
            }
        }
    }
    took
}

/// [`offer_own_keys`], checking Leviath again when it took any.
pub fn offer_and_recheck(ops: &dyn ProviderOps, except: Option<&str>) {
    if offer_own_keys(ops, except) {
        ops.recheck();
    }
}

/// What storing a key came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyStored {
    /// Leviath keeps it, in its own store, with what it added to the
    /// provider order.
    InLeviath(PreferenceChange),
    /// PolyWright keeps it, in its own item: Leviath could not serve, or it
    /// refused the key (why, then).
    Own {
        /// Why Leviath refused it, when it was asked.
        refused: Option<LeviathError>,
    },
    /// Neither kept it.
    Lost {
        /// Why Leviath refused it, when it was asked.
        refused: Option<LeviathError>,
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
            Self::Own {
                refused: Some(LeviathError::Outdated { .. }),
            } => Some(format!(
                "{LEVIATH_OUTDATED}: specialists can’t use your {} key until then. It is saved for the Project Agent.",
                entry.name
            )),
            Self::Own {
                refused: Some(LeviathError::Failed(_)),
            } => Some(format!(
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
            Self::Own { refused } => refused.iter().map(ToString::to_string).collect(),
            Self::Lost { refused, store } => refused
                .iter()
                .map(ToString::to_string)
                .chain([store.clone()])
                .collect(),
        }
    }

    /// Why Leviath refused it, when it was asked and refused.
    fn refused(&self) -> Option<&LeviathError> {
        match self {
            Self::InLeviath(_) => None,
            Self::Own { refused } | Self::Lost { refused, .. } => refused.as_ref(),
        }
    }
}

/// Store `key` for `provider`: in Leviath's own store when it can serve,
/// ready or not, otherwise, or when Leviath refuses it, in PolyWright's own
/// item.
pub fn store_key(ops: &dyn ProviderOps, provider: &str, key: &Secret) -> KeyStored {
    let refused = match ops.leviath_can_serve() {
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

/// The StoreProviderKey command after its key was checked: first give
/// Leviath every other provider's key only PolyWright keeps (never
/// `provider`'s old one, which the new key replaces), then store the new
/// key ([`store_key`]), recording what Leviath added to the provider order
/// and remembering a
/// Leviath too old for it; Leviath is checked again once at the end, when
/// it took anything.
pub fn store_new_key(ops: &dyn ProviderOps, provider: &str, key: &Secret) -> KeyStored {
    let others = offer_own_keys(ops, Some(provider));
    let stored = match store_key(ops, provider, key) {
        KeyStored::InLeviath(change) => {
            ops.took(&change);
            KeyStored::InLeviath(change)
        }
        other => other,
    };
    for error in stored.errors() {
        tracing::warn!(%error, "a key did not go where it was meant to");
    }
    if let Some(error) = stored.refused() {
        note_refusal(ops, error);
    }
    let shared = matches!(stored, KeyStored::InLeviath(_));
    if others || shared {
        ops.recheck();
    }
    stored
}

#[cfg(test)]
mod tests;
