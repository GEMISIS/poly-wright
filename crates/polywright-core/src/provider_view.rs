//! What a project's Setup panel and the start page say about providers,
//! built from what was found for each and what Leviath said at its last
//! read. A project's service and the launcher both build their reports
//! here, so they say the same thing and both keep a hidden provider out of
//! it: only [`providers::shown`] providers get a row, and a preference a
//! standing names leaves hidden ones out. Readiness ("a model is
//! connected") still counts every connected provider, hidden included.

use crate::capability::{ProviderAuth, ProviderInfo, ProviderState};
use crate::provider_commands;
use crate::providers::{self, Visibility};
use crate::setup::{
    BackendStatus, KeyOrigin, ProviderCredential, ProviderPreference, ProviderReport,
    SpecialistStanding,
};

/// What Leviath said about providers at its last read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LeviathView {
    /// Every provider Leviath knows, set up or not.
    pub known: Vec<ProviderInfo>,
    /// Its provider preference for a bare model name, best first.
    pub order: Vec<String>,
    /// Each browser sign-in provider's state.
    pub states: Vec<ProviderState>,
    /// Whether the providers and the preference were read at all; until
    /// they are, every standing is [`ProviderPreference::Unknown`].
    pub read: bool,
}

impl LeviathView {
    /// A view of `known` providers and `order`, as Leviath's `config`
    /// answered them, with no sign-in states yet.
    pub fn of(known: Vec<ProviderInfo>, order: Vec<String>) -> Self {
        Self {
            known,
            order,
            states: Vec::new(),
            read: true,
        }
    }

    /// Where `provider` stands in the preference, naming no hidden
    /// provider.
    pub fn standing(&self, provider: &str) -> ProviderPreference {
        if !self.read {
            return ProviderPreference::Unknown;
        }
        match ProviderPreference::of(provider, &self.known, &self.order) {
            ProviderPreference::LeftOut { mut preference } => {
                preference.retain(|name| !is_hidden(name));
                ProviderPreference::LeftOut { preference }
            }
            standing => standing,
        }
    }

    /// Whether Leviath, as read, has a provider it can run specialists on:
    /// one that is set up and in its preference. True while it was never
    /// read, since nothing is known then.
    pub fn runs_specialists(&self) -> bool {
        !self.read
            || self.order.iter().any(|name| {
                self.known
                    .iter()
                    .any(|known| &known.id == name && known.configured)
            })
    }

    /// The sign-in Leviath holds for `provider`, when it holds one.
    fn grant(&self, provider: &str) -> Option<ProviderCredential> {
        self.states
            .iter()
            .find(|state| state.provider == provider && state.signed_in)
            .map(|state| ProviderCredential::Grant {
                account: state.account.clone(),
                plan: state.plan.clone(),
            })
    }
}

/// Whether `provider` is in the catalog and hidden. One outside the catalog
/// is the user's own and may be named.
fn is_hidden(provider: &str) -> bool {
    providers::entry(provider).is_some_and(|entry| entry.visibility == Visibility::Hidden)
}

/// Everything a report says about providers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderReports {
    /// One row per shown provider, best first.
    pub providers: Vec<ProviderReport>,
    /// Each connected provider the preference leaves out: shown ones, then
    /// ones set up in Leviath outside the catalog; never a hidden one.
    pub specialists: Vec<SpecialistStanding>,
    /// Where the first connected provider's credential is, hidden ones
    /// included, or `None` when nothing is connected.
    pub connected: Option<KeyOrigin>,
    /// What the credential store said when it refused, for the first
    /// provider it refused for.
    pub store_problem: Option<String>,
}

/// The reports for every provider: `found` says what is set up for each,
/// `default_provider` is the one the Project Agent runs on, and `view` is
/// what Leviath said.
pub fn reports(
    found: &dyn Fn(&str) -> ProviderCredential,
    default_provider: &str,
    view: &LeviathView,
) -> ProviderReports {
    let state = |id: &str| match (found(id), view.grant(id)) {
        (ProviderCredential::Missing { .. }, Some(grant)) => grant,
        (found, _) => found,
    };
    let connected = providers::CATALOG
        .iter()
        .find_map(|entry| origin(&state(entry.id)));
    let store_problem = providers::CATALOG
        .iter()
        .find_map(|entry| match state(entry.id) {
            ProviderCredential::StoreUnavailable { detail } => Some(detail),
            _ => None,
        });
    let mut rows = Vec::new();
    let mut specialists = Vec::new();
    for entry in providers::shown() {
        let standing = view.standing(entry.id);
        let credential = state(entry.id);
        if standing.left_out().is_some() && origin(&credential).is_some() {
            specialists.push(SpecialistStanding {
                provider: entry.id.to_string(),
                name: entry.name.to_string(),
                standing: standing.clone(),
            });
        }
        rows.push(ProviderReport {
            id: entry.id.to_string(),
            name: entry.name.to_string(),
            auth: entry.auth,
            state: credential,
            is_default: entry.id == default_provider,
            is_ready_for_specialists: matches!(standing, ProviderPreference::Preferred),
        });
    }
    specialists.extend(connected_elsewhere(view));
    ProviderReports {
        providers: rows,
        specialists,
        connected,
        store_problem,
    }
}

/// The providers set up in Leviath outside PolyWright's catalog (an xAI
/// key the user gave Leviath themselves) that its preference leaves out,
/// by the name Leviath gives them: offered the same one-click append as a
/// shown provider, so none of their models sits unreachable. A catalog
/// provider is never one of them: a shown one has its own row, and a
/// hidden one is never named.
fn connected_elsewhere(view: &LeviathView) -> Vec<SpecialistStanding> {
    let outside = view
        .known
        .iter()
        .filter(|known| known.configured && providers::entry(&known.id).is_none());
    outside
        .filter_map(|known| {
            let standing = view.standing(&known.id);
            standing.left_out()?;
            Some(SpecialistStanding {
                provider: known.id.clone(),
                name: known.name.clone(),
                standing,
            })
        })
        .collect()
}

/// Where a connected credential is: its key's origin, or Leviath's own
/// store for a sign-in. `None` when it is not connected.
fn origin(credential: &ProviderCredential) -> Option<KeyOrigin> {
    match credential {
        ProviderCredential::Key { origin } => Some(origin.clone()),
        ProviderCredential::Grant { .. } => Some(KeyOrigin::LeviathFile),
        ProviderCredential::Missing { .. } | ProviderCredential::StoreUnavailable { .. } => None,
    }
}

/// What the Leviath line says when Leviath can serve but no provider is
/// connected at all.
pub const NO_PROVIDER: &str = "Specialists need a model provider, and none is connected yet.";

/// What to do when Leviath lacks a key only PolyWright keeps.
pub const GIVE_KEY_REMEDY: &str =
    "Press Check again, and PolyWright gives Leviath the key it keeps, so specialists can use it.";

/// `status` as the report shows it: a Leviath that only lacks a provider is
/// said in PolyWright's words, from `reports`, never in Leviath's own (`lev
/// setup` and its config's default provider mean nothing in PolyWright).
/// With nothing connected the remedy is connecting one; with a key only
/// PolyWright keeps, giving it to Leviath; otherwise, letting specialists
/// use the connected provider. Any other status is shown as it is.
pub fn leviath_status(status: BackendStatus, reports: &ProviderReports) -> BackendStatus {
    if !matches!(status, BackendStatus::NeedsProvider { .. }) {
        return status;
    }
    let connected = reports
        .providers
        .iter()
        .find_map(|row| origin(&row.state).map(|found| (row, found)));
    let (problem, remedy) = match connected {
        None => (NO_PROVIDER.to_string(), providers::connect_sentence()),
        Some((row, KeyOrigin::PolyWrightKeychain)) => (
            format!(
                "Leviath doesn’t have your {} key yet, so specialists can’t run.",
                row.name
            ),
            GIVE_KEY_REMEDY.to_string(),
        ),
        Some((row, _)) => (
            format!("Leviath doesn’t run specialists on {} yet.", row.name),
            format!(
                "Choose “{}” in Settings › Providers.",
                provider_commands::let_specialists_use(&row.name)
            ),
        ),
    };
    BackendStatus::NeedsProvider { problem, remedy }
}

/// `status` once `view` was read after a key or sign-in was taken away: a
/// Leviath whose server still answers but that has no provider left to run
/// specialists on is short of a provider, not ready. (A window's server is
/// checked without Leviath's doctor, so only the view can tell.)
pub fn after_removal(status: BackendStatus, view: &LeviathView) -> BackendStatus {
    match status {
        BackendStatus::Ready { .. } if !view.runs_specialists() => BackendStatus::NeedsProvider {
            problem: NO_PROVIDER.to_string(),
            remedy: providers::connect_sentence(),
        },
        other => other,
    }
}

/// Whether `provider` is one the user can be offered: shown in the catalog.
pub fn offered(provider: &str) -> Option<&'static providers::ProviderEntry> {
    providers::shown().find(|entry| entry.id == provider)
}

/// Whether `provider` connects with a browser sign-in.
pub fn signs_in(provider: &str) -> bool {
    offered(provider).is_some_and(|entry| entry.auth == ProviderAuth::SignIn)
}

#[cfg(test)]
mod tests;
