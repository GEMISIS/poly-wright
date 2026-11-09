//! What a project's Setup panel and the start page say about providers,
//! built from what was found for each and what Leviath said at its last
//! read. A project's service and the launcher both build their reports
//! here, so they say the same thing and both keep a hidden provider out of
//! it: only [`providers::shown`] providers get a row, and a preference a
//! standing names leaves hidden ones out. Readiness ("a model is
//! connected") still counts every connected provider, hidden included.

use crate::capability::{ProviderAuth, ProviderInfo, ProviderState};
use crate::providers::{self, Visibility};
use crate::setup::{
    CredentialStatus, KeyOrigin, ProviderCredential, ProviderPreference, ProviderReport,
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
    /// Each shown, connected provider the preference leaves out.
    pub specialists: Vec<SpecialistStanding>,
    /// Where [`providers::LEGACY_PROVIDER`] stands, for the deprecated
    /// `meta_preference` field.
    pub legacy_standing: ProviderPreference,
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
            is_ready_for_specialists: matches!(standing, ProviderPreference::Preferred { .. }),
        });
    }
    ProviderReports {
        providers: rows,
        specialists,
        legacy_standing: view.standing(providers::LEGACY_PROVIDER),
        connected,
        store_problem,
    }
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

impl ProviderReports {
    /// The deprecated single-key `credentials` field, from `status` as the
    /// credential provider found it: found when any provider is connected,
    /// hidden included. Its detail is kept (where the key was found, or why
    /// the store refused); a store's refusal for any provider is said when
    /// the status has none; the connect sentence is used only when nothing
    /// is connected and nothing went wrong; and a key found for another
    /// provider leaves no detail about the one that is missing.
    pub fn legacy_credentials(&self, status: CredentialStatus) -> CredentialStatus {
        let found = status.found.clone().or_else(|| self.connected.clone());
        let detail = match (&status.found, &found, status.detail.is_empty()) {
            (Some(_), _, _) => status.detail,
            (None, Some(_), _) => String::new(),
            (None, None, false) => status.detail,
            (None, None, true) => self
                .store_problem
                .clone()
                .unwrap_or_else(providers::connect_sentence),
        };
        CredentialStatus {
            source: status.source,
            found,
            detail,
        }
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
