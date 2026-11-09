//! What each provider waits on, and what to tell the user about it. A
//! provider command ends only with its own outcome: the worker's
//! `ProviderDone` for that provider, or a refusal about it. Another
//! provider's command, a report asked for with Check again, or a refusal
//! about something else never ends it.

use polywright_core::setup::{ProviderCredential, ProviderReport, SetupReport};

use super::SetupState;
use crate::views::provider_words::{account_name, origin_text};

/// What the user is waiting on for one provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProviderPending {
    /// Its key is being stored.
    SavingKey,
    /// The user is signing in, in the browser.
    SigningIn,
    /// Its key or sign-in is being forgotten.
    Forgetting,
    /// It is becoming the provider the Project Agent runs on.
    MakingDefault,
    /// It is being added to Leviath's provider preference.
    Preferring,
}

/// What kind of thing a note says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NoteKind {
    /// The command was refused: nothing changed.
    Refused,
    /// The change took, with something the user should know.
    Caution,
    /// Something to know, such as where a key still comes from.
    Info,
    /// The outcome is not visible yet: Check again.
    CheckAgain,
}

/// What to tell the user about one provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProviderNote {
    /// What kind of thing it says.
    pub(crate) kind: NoteKind,
    /// The words.
    pub(crate) text: String,
}

/// What a saved key that the next report does not show says.
pub(crate) const KEY_NOT_FOUND: &str =
    "Your key was saved, but PolyWright couldn’t find it afterwards. Check again.";

/// What a finished sign-in the next report does not show says.
pub(crate) const SIGN_IN_NOT_SEEN: &str =
    "Signed in, but PolyWright can’t see it yet. Check again.";

/// What a sign-in the user stopped waiting for says.
pub(crate) const STOPPED_WAITING: &str = "You can finish in the browser and press Check again.";

/// `provider`'s row in `report`, if it has one.
fn row<'a>(report: &'a SetupReport, provider: &str) -> Option<&'a ProviderReport> {
    report.providers.iter().find(|row| row.id == provider)
}

/// Whether `report` shows `provider` connected.
pub(crate) fn connected_in(report: &SetupReport, provider: &str) -> bool {
    row(report, provider).is_some_and(|row| {
        matches!(
            row.state,
            ProviderCredential::Key { .. } | ProviderCredential::Grant { .. }
        )
    })
}

/// Where a connection that outlived a Remove still comes from, or `None`
/// when the row is no longer connected.
fn still_connected(row: &ProviderReport) -> Option<String> {
    match &row.state {
        ProviderCredential::Key { origin } => {
            Some(format!("Still connected {}.", origin_text(origin)))
        }
        ProviderCredential::Grant { .. } => {
            Some(format!("Still signed in to {}.", account_name(row)))
        }
        ProviderCredential::Missing { .. } | ProviderCredential::StoreUnavailable { .. } => None,
    }
}

impl SetupState {
    /// `provider` now waits on `pending`; its last note is old news.
    pub(crate) fn wait_on(&mut self, provider: &str, pending: ProviderPending) {
        self.providers.insert(provider.to_string(), pending);
        self.notes.remove(provider);
    }

    /// What `provider` waits on, if anything.
    pub(crate) fn pending(&self, provider: &str) -> Option<ProviderPending> {
        self.providers.get(provider).copied()
    }

    /// What to tell the user about `provider`, if anything.
    pub(crate) fn note(&self, provider: &str) -> Option<&ProviderNote> {
        self.notes.get(provider)
    }

    /// Note `text` about `provider`.
    fn tell(&mut self, provider: &str, kind: NoteKind, text: String) {
        self.notes
            .insert(provider.to_string(), ProviderNote { kind, text });
    }

    /// A command about `provider` was refused: it waits on nothing, and the
    /// reason shows beside it.
    pub(crate) fn provider_refused(&mut self, provider: &str, message: String) {
        self.providers.remove(provider);
        self.tell(provider, NoteKind::Refused, message);
    }

    /// A command about `provider` finished, after the report that shows it.
    /// A key or sign-in the report does not show, and a connection a Remove
    /// left in place, are said; so is the command's own `note`.
    pub(crate) fn provider_done(&mut self, provider: &str, note: Option<String>) {
        let pending = self.providers.remove(provider);
        let row = self
            .report
            .as_ref()
            .and_then(|report| row(report, provider));
        let connected = self
            .report
            .as_ref()
            .is_some_and(|report| connected_in(report, provider));
        let signed_in =
            row.is_some_and(|row| matches!(row.state, ProviderCredential::Grant { .. }));
        let said = match pending {
            Some(ProviderPending::SavingKey) if !connected => {
                Some((NoteKind::CheckAgain, KEY_NOT_FOUND.to_string()))
            }
            Some(ProviderPending::SigningIn) if !signed_in => {
                Some((NoteKind::CheckAgain, SIGN_IN_NOT_SEEN.to_string()))
            }
            Some(ProviderPending::Forgetting) => row
                .and_then(still_connected)
                .map(|text| (NoteKind::Info, text)),
            _ => None,
        };
        let said = note.map(|text| (NoteKind::Caution, text)).or(said);
        if let Some((kind, text)) = said {
            self.tell(provider, kind, text);
        }
    }

    /// The user stopped waiting for `provider`'s sign-in: it may still
    /// finish in the browser, and Check again will show it.
    pub(crate) fn stop_waiting(&mut self, provider: &str) {
        self.providers.remove(provider);
        self.tell(provider, NoteKind::CheckAgain, STOPPED_WAITING.to_string());
    }
}
