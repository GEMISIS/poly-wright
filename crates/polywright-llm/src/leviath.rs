//! The [`Reasoner`] on Leviath's own provider implementations, in process.
//!
//! A turn runs on a Leviath [`ProviderRegistry`]: the providers the user has
//! connected, each with the request shape, streaming, reasoning replay and
//! media handling a Leviath run uses. The request names its models best
//! first, bare (`claude-sonnet-5.5`) or pinned to a provider
//! (`openrouter/claude-sonnet-5.5`); [`route`] turns them into candidates,
//! one per provider that serves each model, in the user's provider order.
//!
//! The turn tries the candidates in order. Before anything has reached the
//! sink, a failure that another route could answer moves the turn to the
//! next one, by the rule a Leviath run reroutes by ([`moves_on`]): the
//! provider is unavailable (the key was rejected, the account is out of
//! credits, the provider or the model is out of reach), it is rate-limiting
//! or failing on its own account, it does not have the model, or the model
//! cannot do what the request asks. Any other failure (the conversation
//! outgrew the context window, the reply was malformed, zero data retention
//! refused the model) ends the turn at once, since the next candidate would
//! fail the same way. Once a delta has been streamed the user has seen the
//! reply begin, so a failure ends the turn there.
//!
//! The whole exchange races the turn's cancel token, as every reasoner's
//! does: building the registry, building the request, connecting, and every
//! chunk. A Stop at any of those points ends the turn within
//! [`CANCEL_POLL`], keeping the reply text that had arrived.
//!
//! Every error message is scrubbed of every secret the registry was built
//! with before it leaves this module.

use std::sync::Arc;
use std::time::Duration;

use leviath_providers::{FailureKind, ProviderError, UnavailableReason};
use leviath_runtime::pipeline::model_key;
use leviath_runtime::{ModelDefaults, ProviderRegistry};
use polywright_backend::{
    BoxFuture, CancelToken, Reasoner, ReasonerError, TurnItem, TurnOutcome, TurnRequest, TurnSink,
};
use polywright_core::{Secret, providers};

use crate::leviath::stream::Turn;

mod request;
mod stream;

/// How often a turn checks whether it was cancelled. The token has no waker,
/// so this bounds how long a Stop takes to end the turn.
const CANCEL_POLL: Duration = Duration::from_millis(20);

/// What replaces a secret wherever a message might echo it.
const REDACTED: &str = "[redacted]";

/// What a turn runs on: the registry, the user's model defaults, and every
/// secret the registry was built with, to scrub from error messages.
pub(crate) struct Built {
    /// The connected providers.
    registry: Arc<ProviderRegistry>,
    /// The user's provider order and model defaults.
    defaults: ModelDefaults,
    /// Every key and token the providers hold.
    secrets: Vec<Secret>,
}

/// Where a reasoner gets what it runs on.
pub(crate) trait Build: Send + Sync {
    /// The registry and defaults to run the next turn on. Called on the
    /// blocking pool: building one may read the credential store.
    fn built(&self) -> Result<Arc<Built>, ReasonerError>;

    /// Drop whatever is kept between turns, so the next one builds afresh.
    fn forget(&self);
}

/// A registry built once, by the caller.
struct Fixed(Arc<Built>);

impl Build for Fixed {
    fn built(&self) -> Result<Arc<Built>, ReasonerError> {
        Ok(Arc::clone(&self.0))
    }

    /// Nothing is read, so there is nothing to read again.
    fn forget(&self) {}
}

/// The [`Reasoner`] on Leviath's providers.
pub struct LeviathReasoner {
    build: Arc<dyn Build>,
}

impl LeviathReasoner {
    /// A reasoner on `registry`, routing by `defaults`, scrubbing each of
    /// `secrets` from every error it reports.
    pub fn with_registry(
        registry: ProviderRegistry,
        defaults: ModelDefaults,
        secrets: Vec<Secret>,
    ) -> Self {
        Self {
            build: Arc::new(Fixed(Arc::new(Built {
                registry: Arc::new(registry),
                defaults,
                secrets,
            }))),
        }
    }

    /// Run one turn, racing it against its cancel token.
    async fn run(
        &self,
        request: TurnRequest,
        sink: TurnSink,
    ) -> Result<TurnOutcome, ReasonerError> {
        let mut turn = Turn::default();
        // Biased, so a turn cancelled before it starts never builds anything.
        let ended = tokio::select! {
            biased;
            () = cancelled(&request.cancel) => None,
            ended = self.exchange(&request, &sink, &mut turn) => Some(ended),
        };
        match ended {
            Some(Ok(outcome)) => Ok(outcome),
            Some(Err(error)) if !request.cancel.is_cancelled() => Err(error),
            // Stopped, or failed once the user had pressed Stop: either way
            // the turn was cancelled, and what arrived is kept.
            _ => Ok(turn.cancelled()),
        }
    }

    /// Build what the turn runs on, then try each candidate in turn.
    async fn exchange(
        &self,
        request: &TurnRequest,
        sink: &TurnSink,
        turn: &mut Turn,
    ) -> Result<TurnOutcome, ReasonerError> {
        let build = Arc::clone(&self.build);
        let built = joined(tokio::task::spawn_blocking(move || build.built()).await)??;
        let ended = attempt(request, sink, turn, &built).await;
        if matches!(ended, Err(ReasonerError::Unauthorized(_))) {
            // Wrong, revoked or replaced: read again next turn.
            self.build.forget();
        }
        ended.map_err(|error| redacted(error, &built.secrets))
    }
}

impl Reasoner for LeviathReasoner {
    fn turn(
        &self,
        request: TurnRequest,
        sink: TurnSink,
    ) -> BoxFuture<'_, Result<TurnOutcome, ReasonerError>> {
        Box::pin(self.run(request, sink))
    }

    fn forget_credentials(&self) {
        self.build.forget();
    }
}

/// Try the candidates for `request` on `built` in order, each into a fresh
/// `turn`, until one finishes or one fails in a way the next would too.
async fn attempt(
    request: &TurnRequest,
    sink: &TurnSink,
    turn: &mut Turn,
    built: &Built,
) -> Result<TurnOutcome, ReasonerError> {
    let registry = &built.registry;
    if registry.provider_names().is_empty() {
        return Err(ReasonerError::NoCredentials(providers::connect_sentence()));
    }
    let models = match request.models.is_empty() {
        true => vec![request.model.clone()],
        false => request.models.clone(),
    };
    let candidates = route(&models, &needs(request), built);
    if candidates.is_empty() {
        return Err(no_model(registry, &models));
    }
    let mut first: Option<ReasonerError> = None;
    for candidate in candidates {
        let provider = registry
            .get(&candidate.provider)
            .expect("a candidate's provider is registered");
        let owned = request.clone();
        let model = candidate.model.clone();
        let for_request = Arc::clone(&provider);
        let inference = joined(
            tokio::task::spawn_blocking(move || {
                request::inference_request(&owned, for_request.as_ref(), &model)
            })
            .await,
        )?;
        *turn = Turn::default();
        let driven = stream::drive(provider.as_ref(), &inference, sink, turn).await;
        let started = turn.started();
        let error = match driven.and_then(|()| std::mem::take(turn).finished()) {
            Ok(outcome) => return Ok(outcome),
            Err(error) => error,
        };
        let route = route_name(&candidate);
        match (moves_on(&error), started) {
            (true, false) => {
                first.get_or_insert_with(|| reasoner_error(&error, &route));
            }
            (true, true) => {
                return Err(ReasonerError::Transport(format!(
                    "the reply broke off after it began ({route}): {error}"
                )));
            }
            (false, _) => return Err(reasoner_error(&error, &route)),
        }
    }
    Err(first.expect("every candidate that moved on left its error"))
}

/// A provider and the model id to ask it for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Candidate {
    /// The provider's registered name.
    pub(crate) provider: String,
    /// The model, as that provider spells it.
    pub(crate) model: String,
}

/// The candidates for `models`, best first. Each model in order, on each
/// provider that serves it, in the user's provider order and then by
/// PolyWright's ranking; a `provider/model` reference to a registered
/// provider is pinned to it. Candidates whose model takes every type in
/// `needs` move ahead of the rest, in an otherwise stable order, so an
/// attached picture lands on a model that can see it when one is listed.
pub(crate) fn route(models: &[String], needs: &[String], built: &Built) -> Vec<Candidate> {
    let registry = &built.registry;
    let order = provider_order(registry, &built.defaults);
    let mut candidates: Vec<Candidate> = Vec::new();
    let mut add = |candidate: Candidate| {
        if !candidates.contains(&candidate) {
            candidates.push(candidate);
        }
    };
    for model in models {
        if let Some((pinned, rest)) = model.split_once('/')
            && let Some(provider) = registry.get(pinned)
        {
            add(Candidate {
                provider: pinned.to_string(),
                model: provider
                    .serves_model(model_key(rest))
                    .unwrap_or_else(|| rest.to_string()),
            });
            continue;
        }
        for name in &order {
            if let Some(served) = registry
                .get(name)
                .and_then(|provider| provider.serves_model(model_key(model)))
            {
                add(Candidate {
                    provider: name.clone(),
                    model: served,
                });
            }
        }
    }
    let needs: Vec<String> = needs.iter().filter(|n| *n != "*/*").cloned().collect();
    if needs.is_empty() {
        return candidates;
    }
    let (seeing, blind): (Vec<Candidate>, Vec<Candidate>) =
        candidates.into_iter().partition(|candidate| {
            registry
                .get(&candidate.provider)
                .is_some_and(|provider| provider.mime(&candidate.model).covers(&needs))
        });
    seeing.into_iter().chain(blind).collect()
}

/// Every registered provider, the user's order first and the rest by
/// PolyWright's ranking.
fn provider_order(registry: &ProviderRegistry, defaults: &ModelDefaults) -> Vec<String> {
    let mut order: Vec<String> = defaults
        .provider_order
        .iter()
        .filter(|name| registry.has(name))
        .cloned()
        .collect();
    let mut rest: Vec<String> = registry
        .provider_names()
        .into_iter()
        .filter(|name| !order.iter().any(|named| named == name))
        .map(str::to_string)
        .collect();
    rest.sort_by(|a, b| (providers::tier(a), a).cmp(&(providers::tier(b), b)));
    order.extend(rest);
    order
}

/// The types of every stored part the request carries: those in its context
/// and those attached anywhere in its history.
fn needs(request: &TurnRequest) -> Vec<String> {
    let context = request
        .context
        .iter()
        .flat_map(|region| &region.content)
        .flat_map(|entry| entry.content.stored());
    let attached = request.history.iter().flat_map(|item| match item {
        TurnItem::User { parts, .. } => parts.as_slice(),
        _ => &[],
    });
    let mut needs: Vec<String> = Vec::new();
    for part in context.chain(attached) {
        if let Some(blob) = part.blob() {
            let mime = blob.mime_type.to_string();
            if !needs.contains(&mime) {
                needs.push(mime);
            }
        }
    }
    needs
}

/// Why nothing could run `models`: the providers the UI may name that are
/// connected, and the models asked for. A hidden provider is never named.
fn no_model(registry: &ProviderRegistry, models: &[String]) -> ReasonerError {
    let connected: Vec<&str> = providers::shown()
        .filter(|entry| registry.has(entry.id))
        .map(|entry| entry.name)
        .collect();
    let asked = models.join(", ");
    ReasonerError::NoModel(match connected.is_empty() {
        true => format!("no connected provider serves {asked}"),
        false => format!("{} does not serve {asked}", connected.join(" or ")),
    })
}

/// A candidate as an error message names it: the model, and the provider
/// when the UI may name it.
fn route_name(candidate: &Candidate) -> String {
    match providers::display_name(&candidate.provider) {
        Some(name) => format!("{} on {name}", candidate.model),
        None => candidate.model.clone(),
    }
}

/// Whether `error` says this route cannot serve the turn while another
/// might, as a Leviath run decides it: the provider or the model is
/// unavailable, the provider does not have the model, the model cannot do
/// what was asked, or the failure is a passing one (a rate limit, a server
/// error). Leviath retries a passing failure first; a turn the user is
/// waiting on moves on at once.
fn moves_on(error: &ProviderError) -> bool {
    error.unavailable_reason().is_some()
        || error.failure_kind() == Some(FailureKind::NotFound)
        || error.is_capability_refusal()
        || error.is_transient()
}

/// `error` from the candidate `route` names, as the reasoner reports it.
fn reasoner_error(error: &ProviderError, route: &str) -> ReasonerError {
    let text = format!("{route}: {error}");
    match error {
        ProviderError::Unavailable {
            reason: UnavailableReason::AuthFailed,
            ..
        } => ReasonerError::Unauthorized(text),
        _ if error.retry_advice().capacity => ReasonerError::RateLimited(text),
        ProviderError::TokenLimitExceeded { .. } => ReasonerError::Protocol(format!(
            "the conversation no longer fits the model's context window ({text})"
        )),
        ProviderError::InvalidResponse(_) => ReasonerError::Protocol(text),
        ProviderError::RetentionRefused(_) => ReasonerError::NoModel(text),
        ProviderError::RequestFailed(_) | ProviderError::ClientBuild(_) => {
            ReasonerError::Transport(text)
        }
        _ if error.unavailable_reason().is_some() => ReasonerError::Unavailable(text),
        _ if error.failure_kind() == Some(FailureKind::NotFound)
            || error.is_capability_refusal() =>
        {
            ReasonerError::NoModel(text)
        }
        _ if error.is_transient() => ReasonerError::Transport(text),
        _ => ReasonerError::Protocol(text),
    }
}

/// Resolves once `cancel` is set, checking every [`CANCEL_POLL`].
async fn cancelled(cancel: &CancelToken) {
    while !cancel.is_cancelled() {
        tokio::time::sleep(CANCEL_POLL).await;
    }
}

/// What a blocking job came back with; one that panicked is a bug, said as
/// one, never passed on as a panic of this task's own.
fn joined<T>(joined: Result<T, tokio::task::JoinError>) -> Result<T, ReasonerError> {
    joined.map_err(|error| ReasonerError::Bug(format!("preparing the turn failed: {error}")))
}

/// `error` with every copy of every one of `secrets` scrubbed out.
fn redacted(error: ReasonerError, secrets: &[Secret]) -> ReasonerError {
    let scrub = |mut text: String| {
        for secret in secrets {
            let secret = secret.expose().trim();
            if !secret.is_empty() {
                text = text.replace(secret, REDACTED);
            }
        }
        text
    };
    match error {
        ReasonerError::NoCredentials(text) => ReasonerError::NoCredentials(scrub(text)),
        ReasonerError::Unauthorized(text) => ReasonerError::Unauthorized(scrub(text)),
        ReasonerError::RateLimited(text) => ReasonerError::RateLimited(scrub(text)),
        ReasonerError::Transport(text) => ReasonerError::Transport(scrub(text)),
        ReasonerError::Protocol(text) => ReasonerError::Protocol(scrub(text)),
        ReasonerError::Unavailable(text) => ReasonerError::Unavailable(scrub(text)),
        ReasonerError::NoModel(text) => ReasonerError::NoModel(scrub(text)),
        ReasonerError::Bug(text) => ReasonerError::Bug(scrub(text)),
    }
}

#[cfg(test)]
mod fake;
#[cfg(test)]
mod tests;
