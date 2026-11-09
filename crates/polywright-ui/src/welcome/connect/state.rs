//! What the connection cards remember between frames, and how each
//! launcher answer moves it. A key being saved or a sign-in under way ends
//! only with that provider's own outcome, the launcher's `ProviderDone` or
//! a refusal about it, never with another report such as a task runner
//! check.

use std::collections::BTreeMap;

use polywright_core::capability::ProviderAuth;
use polywright_core::launcher::UserSetup;
use polywright_core::providers;
use polywright_core::setup::ProviderCredential;

use crate::model::setup::{KEY_NOT_FOUND, SIGN_IN_NOT_SEEN, STOPPED_WAITING};

/// What the connection cards remember between frames.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct ConnectUi {
    /// The key being pasted for each API-key provider, by its id, so a key
    /// pasted for one is never shown for another. Sent as a secret and
    /// cleared at once.
    pub(crate) keys: BTreeMap<String, String>,
    /// Whether the user asked to connect another way than the one found.
    pub(crate) replacing: bool,
    /// The provider whose key is being stored.
    pub(crate) saving: Option<String>,
    /// The provider the user is signing in to, in the browser.
    pub(crate) signing_in: Option<String>,
    /// Whether the user took the connection found, or made one here.
    pub(crate) connected: bool,
    /// Whether the connection was made here, rather than found.
    pub(crate) saved: bool,
    /// Why the last key was not taken.
    pub(crate) refusal: Option<String>,
    /// Why the last sign-in did not go through.
    pub(crate) sign_in_refusal: Option<String>,
    /// What the user should know about the last key or sign-in, such as
    /// that it is not visible yet: shown with Check again.
    pub(crate) notice: Option<String>,
    /// Whether Check again asked the launcher for the user's setup and it
    /// has not answered.
    pub(crate) rechecking: bool,
    /// Whether the task runner is being checked again.
    pub(crate) checking: bool,
    /// When the install command was copied.
    pub(crate) copied: Option<f64>,
    /// Whether the task runner's card showed while it was not ready, so
    /// it stays to say when it is.
    pub(crate) show_runner: bool,
    /// The provider whose "Let specialists use" is asking to be confirmed.
    pub(crate) confirming: Option<String>,
    /// The provider being added to Leviath's provider preference.
    pub(crate) preferring: Option<String>,
    /// Why Leviath did not take that change, and for which provider.
    pub(crate) prefer_refusal: Option<(String, String)>,
}

/// `provider`'s state in `setup`, if it has a row.
fn state_of<'a>(setup: Option<&'a UserSetup>, provider: &str) -> Option<&'a ProviderCredential> {
    setup?
        .providers
        .iter()
        .find(|row| row.id == provider)
        .map(|row| &row.state)
}

impl ConnectUi {
    /// A new report came: the checks in flight are done. A key being
    /// stored or a sign-in under way waits for its own outcome.
    pub(crate) fn settle(&mut self) {
        self.checking = false;
        self.rechecking = false;
    }

    /// A connection was made here.
    fn made_here(&mut self) {
        self.connected = true;
        self.saved = true;
        self.replacing = false;
    }

    /// `provider`'s command finished, after `setup` showed what it did: a
    /// key or sign-in it shows is connected; one it does not show yet says
    /// so, with Check again; and the command's own `note` is said.
    pub(crate) fn provider_done(
        &mut self,
        provider: &str,
        note: Option<String>,
        setup: Option<&UserSetup>,
    ) {
        let state = state_of(setup, provider);
        let key = matches!(state, Some(ProviderCredential::Key { .. }));
        let grant = matches!(state, Some(ProviderCredential::Grant { .. }));
        let mut unseen = None;
        if self.saving.as_deref() == Some(provider) {
            self.saving = None;
            match key || grant {
                true => self.made_here(),
                false => unseen = Some(KEY_NOT_FOUND),
            }
        }
        if self.signing_in.as_deref() == Some(provider) {
            self.signing_in = None;
            match grant {
                true => self.made_here(),
                false => unseen = Some(SIGN_IN_NOT_SEEN),
            }
        }
        if self.preferring.as_deref() == Some(provider) {
            self.preferring = None;
        }
        self.notice = note.or(unseen.map(str::to_string));
    }

    /// `provider`'s command was refused, for `message`: said beside what
    /// was under way for it, its key or its sign-in, or its specialists.
    pub(crate) fn provider_refused(&mut self, provider: String, message: String) {
        if self.preferring.as_deref() == Some(provider.as_str()) {
            self.preferring = None;
            self.prefer_refusal = Some((provider, message));
            return;
        }
        let signs_in =
            providers::entry(&provider).is_some_and(|entry| entry.auth == ProviderAuth::SignIn);
        match signs_in {
            true => {
                self.signing_in = None;
                self.sign_in_refusal = Some(message);
            }
            false => {
                self.saving = None;
                self.refusal = Some(message);
            }
        }
    }

    /// The user stopped waiting for a sign-in, which may still finish in
    /// the browser: Check again will show it.
    pub(crate) fn stop_waiting(&mut self) {
        self.signing_in = None;
        self.notice = Some(STOPPED_WAITING.to_string());
    }

    /// The user is trying a key or a sign-in: what was said about the last
    /// one is old news.
    pub(crate) fn trying(&mut self) {
        self.refusal = None;
        self.sign_in_refusal = None;
        self.notice = None;
    }

    /// Whether the model is connected: some provider is, hidden ones
    /// included, and the user took it.
    pub(crate) fn key_ready(&self, setup: Option<&UserSetup>) -> bool {
        self.connected && setup.is_some_and(|setup| setup.connected)
    }
}
