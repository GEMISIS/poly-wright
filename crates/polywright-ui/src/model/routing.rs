//! The routing tables as the Models & media settings see them: both tables
//! and what is in effect, the models that could handle the content type
//! being edited, and a provider being set up from there.
//!
//! What the user sent and has no answer to yet shows at once: a rule being
//! saved ([`Routing::saving`]), candidates being listed
//! ([`Routing::listing`]) and a provider being connected
//! ([`Routing::connecting`]). A settings refusal ends all three; its reason
//! is the setup's, as for every other settings change.

use polywright_core::Command;
use polywright_core::capability::resolve::Scope;
use polywright_core::capability::routing::RoutingView;
use polywright_core::capability::{ConnectHow, ConnectOutcome, Direction, ModelInfo, ProviderInfo};

/// One content type, direction and use: what a rule is for.
pub(crate) type RouteKey = (String, Direction, Scope);

/// The models the worker listed for one content type, direction and use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RouteCandidates {
    /// The content type.
    pub(crate) mime: String,
    /// The direction.
    pub(crate) direction: Direction,
    /// The use they were listed for.
    pub(crate) scope: Scope,
    /// The models, set-up ones first.
    pub(crate) models: Vec<ModelInfo>,
    /// Their providers.
    pub(crate) providers: Vec<ProviderInfo>,
}

impl RouteCandidates {
    /// Whether they were listed for `key`.
    pub(crate) fn is_for(&self, key: &RouteKey) -> bool {
        self.mime == key.0 && self.direction == key.1 && self.scope == key.2
    }
}

/// What the shell knows about the routing tables.
#[derive(Debug, Default)]
pub(crate) struct Routing {
    /// Both tables and what is in effect, once the worker has read them.
    pub(crate) view: Option<Box<RoutingView>>,
    /// Whether the tables were asked for and have not arrived.
    pub(crate) loading: bool,
    /// Whether a rule change waits on the worker.
    pub(crate) saving: bool,
    /// The models that could handle one content type, as last listed.
    pub(crate) candidates: Option<RouteCandidates>,
    /// What candidates were last asked for, while the answer is on its way.
    pub(crate) listing: Option<RouteKey>,
    /// What candidates were last asked for, to list again once a provider
    /// is connected.
    asked: Option<RouteKey>,
    /// The provider being connected, by id.
    pub(crate) connecting: Option<String>,
    /// The provider waiting for the user to finish signing in, by id.
    pub(crate) signing_in: Option<String>,
    /// Sign-in pages to open in the browser, oldest first.
    urls: Vec<String>,
}

impl Routing {
    /// The worker read the tables: a change in flight is saved.
    pub(crate) fn loaded(&mut self, view: Box<RoutingView>) {
        self.view = Some(view);
        self.loading = false;
        self.saving = false;
    }

    /// The worker listed `candidates`.
    pub(crate) fn listed(&mut self, candidates: RouteCandidates) {
        if self
            .listing
            .as_ref()
            .is_some_and(|key| candidates.is_for(key))
        {
            self.listing = None;
        }
        self.candidates = Some(candidates);
    }

    /// The provider being connected was, or waits for the user to sign in
    /// at the page `outcome` names, which opens: the command that lists the
    /// candidates again, when some were asked for.
    pub(crate) fn provider_connected(&mut self, outcome: ConnectOutcome) -> Option<Command> {
        let provider = self.connecting.take();
        self.signing_in = match outcome {
            ConnectOutcome::Done => None,
            ConnectOutcome::OpenInBrowser { url } => {
                if crate::views::messages::safe_url(&url) {
                    self.urls.push(url);
                }
                provider
            }
        };
        let (mime, direction, scope) = self.asked.clone()?;
        Some(Command::ListRouteCandidates {
            mime,
            direction,
            scope,
        })
    }

    /// The sign-in pages to open since the last call.
    pub(crate) fn take_urls(&mut self) -> Vec<String> {
        std::mem::take(&mut self.urls)
    }

    /// Show the pending state of `command` at once.
    pub(crate) fn pending(&mut self, command: &Command) {
        match command {
            Command::LoadRouting => self.loading = true,
            Command::SetRouteRule { .. } | Command::ClearRouteRule { .. } => self.saving = true,
            Command::ListRouteCandidates {
                mime,
                direction,
                scope,
            } => {
                let key = (mime.clone(), *direction, *scope);
                self.listing = Some(key.clone());
                self.asked = Some(key);
            }
            Command::ConnectRouteProvider {
                how: ConnectHow::ApiKey { provider, .. } | ConnectHow::SignIn { provider },
                ..
            } => self.connecting = Some(provider.clone()),
            _ => {}
        }
    }

    /// Whether anything about the routing tables waits on the worker.
    pub(crate) fn waiting(&self) -> bool {
        self.loading || self.saving || self.listing.is_some() || self.connecting.is_some()
    }

    /// A settings refusal: nothing waits on the worker any more.
    pub(crate) fn refused(&mut self) {
        self.worker_stopped();
    }

    /// Forget everything waiting on the worker, which has stopped.
    pub(crate) fn worker_stopped(&mut self) {
        self.loading = false;
        self.saving = false;
        self.listing = None;
        self.connecting = None;
    }
}

#[cfg(test)]
mod tests;
