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
    Withdrawal,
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
/// with `added`, or `None` when it added nothing shown or did not fill one
/// (it added to a preference that was already there). True whenever a fill
/// happened: Leviath had no preference before.
pub fn filled_notice(change: &PreferenceChange) -> Option<String> {
    let name = change
        .filled_default()
        .then_some(change)?
        .added
        .iter()
        .find_map(|id| providers::display_name(id))?;
    Some(format!(
        "Specialists will use {name}, since Leviath had no provider preference yet."
    ))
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
    /// Give Leviath `key` for `provider`, filling an empty preference.
    fn share_key(&self, provider: &str, key: &Secret) -> Result<PreferenceChange, LeviathError>;
    /// Keep `key` for `provider` in PolyWright's own item.
    fn store_own(&self, provider: &str, key: &Secret) -> Result<(), String>;
    /// The key PolyWright's own item keeps for `provider` when Leviath holds
    /// none for it, or `None`.
    fn own_only_key(&self, provider: &str) -> Option<Secret>;
    /// Record what giving Leviath a key added to its preference.
    fn took(&self, change: &PreferenceChange);
    /// What PolyWright has put into Leviath's preference so far, as
    /// recorded.
    fn by_polywright(&self) -> Vec<String>;
    /// Add `provider` to Leviath's preference after every entry PolyWright
    /// did not add; `by_polywright` is what it added before.
    fn prefer(
        &self,
        provider: &str,
        by_polywright: &[String],
    ) -> Result<PreferenceChange, LeviathError>;
    /// Whether PolyWright filled Leviath's default provider, as recorded.
    fn default_filled(&self) -> bool;
    /// Take `provider` out of Leviath's preference when Leviath can no
    /// longer use it; when it was the default and PolyWright filled it
    /// (`default_filled`), the default moves to the best provider left, or
    /// is cleared when there is none. What it came to.
    fn withdraw(&self, provider: &str, default_filled: bool) -> Result<Withdrawal, LeviathError>;
    /// Record that PolyWright took `provider` back out of the preference.
    fn dropped(&self, provider: &str);
    /// Record that PolyWright cleared the default provider it had filled.
    fn default_cleared(&self);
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

/// Whether `change` left its provider out of a preference that holds only
/// providers PolyWright put there (`by_polywright`). Then there is no
/// preference of the user's to keep, so PolyWright adds the provider
/// itself, by tier, without asking: OpenRouter's key and then a ChatGPT
/// sign-in end as `["openrouter", "codex"]` either way round. A preference
/// with any entry the user put there is theirs, and is only added to once
/// they confirm.
pub fn only_ours(change: &PreferenceChange, by_polywright: &[String]) -> bool {
    change.standing.left_out().is_some_and(|preference| {
        !preference.is_empty() && preference.iter().all(|name| by_polywright.contains(name))
    })
}

/// Record what a change to Leviath's preference about `provider` added,
/// and, when it left `provider` out of a preference that is PolyWright's
/// alone ([`only_ours`]), add it there too, best first by tier, and record
/// that. What the preference came to for `provider`; a refusal of the
/// addition is only logged (and remembered, when Leviath is too old).
pub fn settle(ops: &dyn ProviderOps, provider: &str, change: PreferenceChange) -> PreferenceChange {
    ops.took(&change);
    let ours = ops.by_polywright();
    if !only_ours(&change, &ours) {
        return change;
    }
    match ops.prefer(provider, &ours) {
        Ok(added) => {
            ops.took(&added);
            added
        }
        Err(error) => {
            tracing::warn!(provider, %error, "Leviath did not add a provider to PolyWright's own preference");
            note_refusal(ops, &error);
            change
        }
    }
}

/// After an attempt to take `provider`'s key or sign-in away from
/// Leviath, whether or not it reported success: when PolyWright put it in
/// the preference and Leviath, read now, can no longer use it, take it
/// back out (the default moving to the best provider left) and record
/// that, the provider promoted to default as PolyWright's own (or, with
/// none to promote, the default PolyWright had filled cleared, and that
/// recorded); a default the user or Leviath set stays; so bare
/// model names never wait on a provider that is gone, and a later change
/// may move what PolyWright wrote. One Leviath can still use (a key an
/// environment variable gives, a copy Leviath kept) stays where it is, and
/// one the user put there is left alone. A refusal is only logged (and
/// remembered, when Leviath is too old).
pub fn withdraw(ops: &dyn ProviderOps, provider: &str) {
    if !ops.by_polywright().iter().any(|name| name == provider) {
        return;
    }
    match ops.withdraw(provider, ops.default_filled()) {
        Ok(withdrawal) => {
            if withdrawal.removed {
                ops.dropped(provider);
            }
            if withdrawal.cleared {
                ops.default_cleared();
            }
            if let Some(promoted) = withdrawal.promoted {
                ops.took(&PreferenceChange {
                    standing: ProviderPreference::Preferred {
                        made_default: false,
                    },
                    added: vec![promoted],
                });
            }
        }
        Err(error) => {
            tracing::warn!(provider, %error, "Leviath kept a provider in its preference");
            note_refusal(ops, &error);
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
                settle(ops, entry.id, change);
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
    /// preference.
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
/// key ([`store_key`]), recording what Leviath added (and adding it to a
/// preference that is PolyWright's alone, [`settle`]) and remembering a
/// Leviath too old for it; Leviath is checked again once at the end, when
/// it took anything.
pub fn store_new_key(ops: &dyn ProviderOps, provider: &str, key: &Secret) -> KeyStored {
    let others = offer_own_keys(ops, Some(provider));
    let stored = match store_key(ops, provider, key) {
        KeyStored::InLeviath(change) => KeyStored::InLeviath(settle(ops, provider, change)),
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
