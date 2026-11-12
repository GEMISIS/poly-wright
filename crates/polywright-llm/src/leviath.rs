//! The [`Reasoner`] on Leviath's own provider implementations, in process.
//!
//! A turn runs on a Leviath [`ProviderRegistry`] built from the user's own
//! credentials ([`LeviathReasoner::new`]): the providers they have connected,
//! each with the request shape, streaming, reasoning replay and media
//! handling a Leviath run uses. The request names its models best first,
//! bare (`claude-sonnet-5.5`) or pinned to a provider
//! (`openrouter/claude-sonnet-5.5`); Leviath's own resolver
//! ([`resolve_stage_candidates_named`]) turns them into candidates, one per
//! provider that serves each model, in the user's provider order.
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
//! Every error message is scrubbed of every key and token the user's
//! credentials hold before it leaves this module.

use std::sync::Arc;
use std::time::Duration;

use leviath_core::names::{ModelId, ModelRef};
use leviath_providers::{FailureKind, ProviderError, UnavailableReason};
use leviath_runtime::pipeline::{Candidate, model_key, resolve_stage_candidates_named};
use leviath_runtime::spec::graph::ModelChoice;
use leviath_runtime::{ModelDefaults, ProviderRegistry};
use polywright_backend::{
    BoxFuture, CancelToken, CredentialProvider, Reasoner, ReasonerError, TurnFailure, TurnItem,
    TurnOutcome, TurnRequest, TurnSink,
};
use polywright_core::provider_errors::without_sent_tags;
use polywright_core::{Secret, providers};

use crate::leviath::stream::Turn;

mod build;
mod request;
mod stream;

/// How often a turn checks whether it was cancelled. The token has no waker,
/// so this bounds how long a Stop takes to end the turn.
const CANCEL_POLL: Duration = Duration::from_millis(20);

/// What replaces a secret wherever a message might echo it.
const REDACTED: &str = "[redacted]";

/// The stage name Leviath's resolver reports the Project Agent's turns
/// under.
const STAGE: &str = "project agent";

/// What a turn says when no provider holds a key or a sign-in.
pub(crate) use polywright_backend::NOT_CONNECTED;

/// What a turn runs on: the registry, the user's model defaults, every
/// secret the user's credentials hold, and whether any provider is really
/// connected.
pub(crate) struct Built {
    /// The connected providers.
    registry: Arc<ProviderRegistry>,
    /// The user's provider order and model defaults, every registered
    /// provider in the order ([`ordered`]).
    defaults: ModelDefaults,
    /// Every key and token the credentials hold, to scrub from errors.
    secrets: Vec<Secret>,
    /// Whether any provider holds a key or a sign-in. A keyless local
    /// provider that merely answers its port does not count: with nothing
    /// else, the user is asked to connect one.
    connected: bool,
}

/// Where a reasoner gets what it runs on.
pub(crate) trait Build: Send + Sync {
    /// The registry and defaults to run the next turn on.
    fn built(&self) -> BoxFuture<'_, Result<Arc<Built>, ReasonerError>>;

    /// Drop whatever is kept between turns, so the next one builds afresh.
    fn forget(&self);

    /// Every key and token the credentials hold now, to scrub from an error.
    fn keys(&self) -> BoxFuture<'_, Vec<Secret>>;
}

/// A registry built once, by the caller.
struct Fixed(Arc<Built>);

impl Build for Fixed {
    fn built(&self) -> BoxFuture<'_, Result<Arc<Built>, ReasonerError>> {
        Box::pin(std::future::ready(Ok(Arc::clone(&self.0))))
    }

    /// Nothing is read, so there is nothing to read again.
    fn forget(&self) {}

    /// The secrets it was given.
    fn keys(&self) -> BoxFuture<'_, Vec<Secret>> {
        Box::pin(std::future::ready(self.0.secrets.clone()))
    }
}

/// The [`Reasoner`] on Leviath's providers.
pub struct LeviathReasoner {
    build: Arc<dyn Build>,
}

impl LeviathReasoner {
    /// A reasoner on the providers `credentials` hold
    /// ([`CredentialProvider::secrets`]), scrubbing every one of their keys
    /// and tokens ([`CredentialProvider::all_keys`]) from the errors it
    /// reports.
    ///
    /// Nothing is read until the first turn, and then on the blocking pool.
    /// What is built is kept for the turns that follow, and built again when
    /// the credentials change (read again each turn when that is cheap),
    /// after [`Reasoner::forget_credentials`], or after a provider rejects
    /// its key.
    pub fn new(credentials: Arc<dyn CredentialProvider>) -> Self {
        Self {
            build: Arc::new(build::Live::new(credentials)),
        }
    }

    /// A reasoner on `registry`, routing by `defaults`, scrubbing each of
    /// `secrets` from every error it reports. Every registered provider
    /// counts as connected.
    pub fn with_registry(
        registry: ProviderRegistry,
        defaults: ModelDefaults,
        secrets: Vec<Secret>,
    ) -> Self {
        let connected = !registry.provider_names().is_empty();
        let defaults = ordered(defaults, &registry);
        Self {
            build: Arc::new(Fixed(Arc::new(Built {
                registry: Arc::new(registry),
                defaults,
                secrets,
                connected,
            }))),
        }
    }

    /// Run one turn, racing it against its cancel token.
    async fn run(&self, request: TurnRequest, sink: TurnSink) -> Result<TurnOutcome, TurnFailure> {
        let mut turn = Turn::default();
        // Biased, so a turn cancelled before it starts never builds anything.
        let ended = tokio::select! {
            biased;
            () = cancelled(&request.cancel) => None,
            ended = self.exchange(&request, &sink, &mut turn) => Some(ended),
        };
        match ended {
            Some(Ok(outcome)) => Ok(outcome),
            // Failed: with what its calls were billed before it did.
            Some(Err(error)) if !request.cancel.is_cancelled() => Err(TurnFailure {
                error,
                usage: turn.spent(),
            }),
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
        let built = self.build.built().await?;
        let mut rejected = false;
        let ended = attempt(request, sink, turn, &built, &mut rejected).await;
        if rejected {
            // A key or sign-in was rejected, even if another route answered:
            // read the credentials again next turn, so a corrected key is
            // picked up and the dead route weighed again.
            tracing::warn!(
                "a model provider rejected its key or sign-in; the credentials are read \
                 again next turn"
            );
            self.build.forget();
        }
        match ended {
            Ok(outcome) => Ok(outcome),
            Err(error) => {
                // The keys as they are now: a sign-in's tokens refresh.
                let mut keys = built.secrets.clone();
                keys.extend(self.build.keys().await);
                Err(redacted(error, &keys))
            }
        }
    }
}

impl Reasoner for LeviathReasoner {
    fn turn(
        &self,
        request: TurnRequest,
        sink: TurnSink,
    ) -> BoxFuture<'_, Result<TurnOutcome, TurnFailure>> {
        Box::pin(self.run(request, sink))
    }

    fn forget_credentials(&self) {
        self.build.forget();
    }
}

/// Try the candidates for `request` on `built` in order, each into a fresh
/// `turn`, until one finishes or one fails in a way the next would too.
/// `rejected` is set when any candidate's provider rejected its key or
/// sign-in.
async fn attempt(
    request: &TurnRequest,
    sink: &TurnSink,
    turn: &mut Turn,
    built: &Built,
    rejected: &mut bool,
) -> Result<TurnOutcome, ReasonerError> {
    if !built.connected {
        return Err(ReasonerError::NoCredentials(NOT_CONNECTED.to_string()));
    }
    if request.models.is_empty() {
        return Err(ReasonerError::NoModel(
            "the turn named no model to run on".to_string(),
        ));
    }
    let registry = &built.registry;
    let routes = route(&request.models, &needs(request), built);
    if routes.run.is_empty() {
        return Err(match routes.silent.is_empty() {
            true => no_model(registry, &request.models),
            false => no_text(&routes.silent),
        });
    }
    let mut first: Option<ReasonerError> = None;
    for candidate in routes.run {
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
        *turn = std::mem::take(turn).next(provider.pricing(&inference.model));
        let driven = stream::drive(provider.as_ref(), &inference, sink, turn).await;
        let started = turn.started();
        // Checked before the turn is taken: a route that ended wrong still
        // carries what it was billed to the next.
        let error = match driven.and_then(|()| turn.ended()) {
            Ok(finish) => {
                tracing::info!(
                    provider = %candidate.provider,
                    model = %candidate.model,
                    "a model served the Project Agent's turn"
                );
                return Ok(std::mem::take(turn).closed(finish));
            }
            Err(error) => error,
        };
        *rejected |= error.unavailable_reason() == Some(UnavailableReason::AuthFailed);
        let route = route_name(&candidate);
        match (moves_on(&error), started) {
            (true, false) => {
                // Never the error's text: only what kind of failure it was.
                let (reason, kind) = (error.unavailable_reason(), error.failure_kind());
                tracing::debug!(
                    provider = %candidate.provider,
                    model = %candidate.model,
                    ?reason,
                    ?kind,
                    "a route could not serve the turn; trying the next"
                );
                first.get_or_insert_with(|| reasoner_error(&error, &route));
            }
            (true, true) => {
                return Err(ReasonerError::Transport(format!(
                    "the reply broke off after it began ({route}): {}",
                    shown(&error)
                )));
            }
            (false, _) => return Err(reasoner_error(&error, &route)),
        }
    }
    Err(first.expect("every candidate that moved on left its error"))
}

/// The candidates for `models`, best first, as Leviath's resolver orders
/// them: each model in order, on each provider that serves it in the user's
/// provider order, then Leviath's own failover chain; a `provider/model`
/// reference to a registered provider is pinned to it. Candidates whose
/// model takes every type in `needs` move ahead of the rest, in an otherwise
/// stable order, so an attached picture lands on a model that can see it
/// when one is listed. Only candidates a registered provider serves, or the
/// request pinned, are kept.
///
/// A candidate whose model answers in no text, by what its provider says it
/// makes
/// ([`ModelMime::answers_in_text`](leviath_providers::capabilities::ModelMime::answers_in_text)),
/// is never run but kept apart in
/// [`Routes::silent`]. The Project Agent holds a conversation, and since
/// Leviath #1117 OpenRouter answers a chat call for an images-only model by
/// drawing on its paid Images API: such a turn would pay for a picture,
/// stream no text and never move on, where before it failed on chat and
/// moved to the next candidate. A Leviath run guards this in its own
/// pipeline; these turns call the provider directly, so they guard it here.
/// A model nothing has described reads as text and stays.
pub(crate) fn route(models: &[String], needs: &[String], built: &Built) -> Routes {
    let registry = &built.registry;
    let choice = ModelChoice {
        models: models
            .iter()
            .filter_map(|model| model_ref(model, registry))
            .collect(),
        allow_user_default: false,
        ..ModelChoice::default()
    };
    let (run, silent): (Vec<_>, Vec<_>) =
        resolve_stage_candidates_named(STAGE, &choice, None, &built.defaults, registry, needs)
            .into_iter()
            .filter_map(|candidate| {
                let provider = registry.get(&candidate.provider)?;
                let pinned = format!("{}/{}", candidate.provider, candidate.model);
                let served = models.contains(&pinned)
                    || provider.serves_model(model_key(&candidate.model)).is_some();
                served.then(|| (provider.mime(&candidate.model).answers_in_text(), candidate))
            })
            .partition(|(talks, _)| *talks);
    let candidates = |found: Vec<(bool, Candidate)>| found.into_iter().map(|(_, c)| c).collect();
    Routes {
        run: candidates(run),
        silent: candidates(silent),
    }
}

/// The routes a turn may take, and the ones it may not.
pub(crate) struct Routes {
    /// The candidates the turn tries, best first.
    pub(crate) run: Vec<Candidate>,
    /// The candidates left out because their provider says the model
    /// answers only in pictures, sound or files.
    pub(crate) silent: Vec<Candidate>,
}

/// `model` as Leviath names it: pinned when it starts with a registered
/// provider's name, and otherwise bare, a gateway's `vendor/model` id
/// included. `None` for a name Leviath would refuse.
fn model_ref(model: &str, registry: &ProviderRegistry) -> Option<ModelRef> {
    match model.split_once('/') {
        Some((provider, _)) if registry.has(provider) => ModelRef::parse(model).ok(),
        _ => ModelId::new(model).ok().map(|model| ModelRef {
            provider: None,
            model,
        }),
    }
}

/// `defaults` with every provider in `registry` in its provider order: the
/// user's order as written, then the rest by PolyWright's ranking. A bare
/// model name may land on any connected provider, the user's first.
pub(crate) fn ordered(mut defaults: ModelDefaults, registry: &ProviderRegistry) -> ModelDefaults {
    let mut order = defaults.provider_order.clone();
    let mut rest: Vec<String> = registry
        .provider_names()
        .into_iter()
        .filter(|name| !order.iter().any(|named| named == name))
        .map(str::to_string)
        .collect();
    rest.sort_by(|a, b| (providers::tier(a), a).cmp(&(providers::tier(b), b)));
    order.extend(rest);
    defaults.provider_order = order;
    defaults
}

/// The types of what the user attached to the input being answered: the
/// newest thing they said. Only these steer the turn to a model that can
/// take them; a picture from earlier in the conversation goes to whichever
/// model answers, as its bytes or as its stand-in text, and never moves a
/// later text turn off the head of the list.
fn needs(request: &TurnRequest) -> Vec<String> {
    let newest = request.history.iter().rev().find_map(|item| match item {
        TurnItem::User { parts, .. } => Some(parts.as_slice()),
        _ => None,
    });
    let mut needs: Vec<String> = Vec::new();
    for blob in newest.into_iter().flatten().filter_map(|part| part.blob()) {
        let mime = blob.mime_type.to_string();
        if !needs.contains(&mime) {
            needs.push(mime);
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

/// Why a turn whose every route was `silent` cannot run: the models asked
/// for make pictures, sound or files, and the Project Agent holds a
/// conversation. Not the general "does not serve" sentence, which would
/// send the user looking for a provider when the model is what is wrong.
fn no_text(silent: &[Candidate]) -> ReasonerError {
    let mut asked: Vec<&str> = Vec::new();
    for candidate in silent {
        if !asked.contains(&candidate.model.as_str()) {
            asked.push(&candidate.model);
        }
    }
    let (asked, makes) = match asked.as_slice() {
        [one] => (one.to_string(), "makes"),
        many => (many.join(" and "), "make"),
    };
    ReasonerError::NoModel(format!(
        "{asked} {makes} pictures, sound or files and cannot hold a conversation; the \
         Project Agent needs a model that answers in text"
    ))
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

/// `error` from the candidate `route` names, as the reasoner reports it. A
/// rejected key is said with the provider's own answer (its HTTP status and
/// message) and none of Leviath's own advice, which names `lev` commands
/// that mean nothing in PolyWright: the remedy is the caller's to add.
fn reasoner_error(error: &ProviderError, route: &str) -> ReasonerError {
    let text = format!("{route}: {}", shown(error));
    match error {
        ProviderError::Unavailable {
            reason: UnavailableReason::AuthFailed,
            detail,
        } => ReasonerError::Unauthorized(format!("{route}: {}", without_sent_tags(detail))),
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

/// `error`'s text as the user reads it: without Leviath's tag saying
/// whether its request went out, which the spend ledger has already read.
fn shown(error: &ProviderError) -> String {
    without_sent_tags(&error.to_string())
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
