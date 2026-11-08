//! The [`Reasoner`] on Meta's Model API, over the Responses protocol.
//!
//! One turn is one `POST {base}/responses` with `Authorization: Bearer <key>`
//! and `stream: true`, whose server-sent events are read by
//! [`crate::stream`].
//!
//! The key is read on the blocking pool, because reading the OS credential
//! store can show a consent prompt and must never stall the async reactor.
//! It is kept for the turns that follow, and read again only when the
//! configured credential source changes, when the provider rejects it (401 or
//! 403), or after [`MetaReasoner::forget_key`].
//!
//! The whole exchange races the turn's cancel token: the key lookup, sending
//! the request, waiting for the reply's headers, and every chunk. A Stop at
//! any of those points ends the turn within [`CANCEL_POLL`], keeping what had
//! arrived.
//!
//! Errors map as the contract says: 401 and 403 are
//! [`ReasonerError::Unauthorized`], 429 is [`ReasonerError::RateLimited`],
//! any other refusal or unreadable event is [`ReasonerError::Protocol`], and a
//! connection that fails or closes early is [`ReasonerError::Transport`].
//! Every message carries the provider's own words and never the key: anything
//! that could echo it is scrubbed before it leaves this module.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::StreamExt;
use polywright_backend::{
    BoxFuture, CancelToken, CredentialError, CredentialProvider, Reasoner, ReasonerError,
    TurnOutcome, TurnRequest, TurnSink,
};
use polywright_core::Secret;
use polywright_core::settings::{CredentialSource, SettingsStore};
use serde_json::Value;

use crate::stream::{Progress, SseBuffer, Turn, excerpt};

/// How long connecting to the API may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

/// How long the connection may go silent before it is taken for dead (a
/// laptop that slept, say). Generous, because a high effort can think for
/// minutes between events; the user can always cancel sooner.
const READ_TIMEOUT: Duration = Duration::from_secs(600);

/// How often a turn checks whether it was cancelled. The token has no waker,
/// so this bounds how long a Stop takes to end the turn.
const CANCEL_POLL: Duration = Duration::from_millis(20);

/// What replaces the key wherever a message might echo it.
const REDACTED: &str = "[redacted]";

/// The key last read, with the credential source it was read for.
type KeptKey = Option<(CredentialSource, Secret)>;

/// The [`Reasoner`] on Meta's Model API.
pub struct MetaReasoner {
    credentials: Arc<dyn CredentialProvider>,
    settings: Arc<dyn SettingsStore>,
    base_url: String,
    client: reqwest::Client,
    key: Mutex<KeptKey>,
}

impl MetaReasoner {
    /// A reasoner that reads its key from `credentials` and its credential
    /// source from `settings`, calling `base_url`.
    pub fn new(
        credentials: Arc<dyn CredentialProvider>,
        settings: Arc<dyn SettingsStore>,
        base_url: String,
    ) -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .read_timeout(READ_TIMEOUT)
            .build()
            .unwrap_or_default();
        Self {
            credentials,
            settings,
            base_url: base_url.trim_end_matches('/').to_string(),
            client,
            key: Mutex::new(None),
        }
    }

    /// The URL turns are sent to.
    pub fn endpoint(&self) -> String {
        format!("{}/responses", self.base_url)
    }

    /// Forget the key kept between turns, so the next turn reads it from the
    /// credential store again. [`Reasoner::forget_credentials`] calls it when
    /// the user stores a new key. A change of credential source, and a key
    /// the provider rejects, are noticed without it.
    pub fn forget_key(&self) {
        *self.kept_key() = None;
    }

    /// The kept key, locked.
    fn kept_key(&self) -> MutexGuard<'_, KeptKey> {
        self.key.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Run one turn, racing it against its cancel token.
    async fn run(
        &self,
        request: TurnRequest,
        sink: TurnSink,
    ) -> Result<TurnOutcome, ReasonerError> {
        let mut turn = Turn::default();
        // Biased, so a turn cancelled before it starts never reads the key.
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

    /// Find the key, send the request and read the reply into `turn`.
    async fn exchange(
        &self,
        request: &TurnRequest,
        sink: &TurnSink,
        turn: &mut Turn,
    ) -> Result<TurnOutcome, ReasonerError> {
        let key = self.key().await?;
        let ended = self.call(request, sink, turn, &key).await;
        if matches!(ended, Err(ReasonerError::Unauthorized(_))) {
            // Wrong, revoked or replaced: read it again next turn.
            self.forget_key();
        }
        ended.map_err(|error| redacted(error, &key))
    }

    /// The key for the configured credential source: the one kept from an
    /// earlier turn while the source is unchanged, or else one read on the
    /// blocking pool, which is then kept.
    async fn key(&self) -> Result<Secret, ReasonerError> {
        let source = self.source();
        if let Some(key) = self.kept(source) {
            return Ok(key);
        }
        let credentials = Arc::clone(&self.credentials);
        let looked_up = tokio::task::spawn_blocking(move || credentials.key(source))
            .await
            .map_err(|error| {
                ReasonerError::NoCredentials(format!("the key lookup failed: {error}"))
            })?;
        let key = looked_up.map_err(no_credentials)?;
        if key.expose().trim().is_empty() {
            return Err(ReasonerError::NoCredentials(
                "the configured API key is empty".to_string(),
            ));
        }
        *self.kept_key() = Some((source, key.clone()));
        Ok(key)
    }

    /// The configured credential source, or the default one when the
    /// settings cannot be read.
    fn source(&self) -> CredentialSource {
        self.settings
            .load()
            .map(|settings| settings.credentials)
            .unwrap_or_else(|error| {
                tracing::warn!(%error, "the settings could not be read; using the default credential source");
                CredentialSource::default()
            })
    }

    /// The key kept for `source`, if there is one.
    fn kept(&self, source: CredentialSource) -> Option<Secret> {
        match &*self.kept_key() {
            Some((kept, key)) if *kept == source => Some(key.clone()),
            _ => None,
        }
    }

    /// Send the request and read the reply into `turn`.
    async fn call(
        &self,
        request: &TurnRequest,
        sink: &TurnSink,
        turn: &mut Turn,
        key: &Secret,
    ) -> Result<TurnOutcome, ReasonerError> {
        // Built on the blocking pool: the body reads the bytes of the
        // pictures and files it sends.
        let owned = request.clone();
        let body = joined(tokio::task::spawn_blocking(move || crate::request::body(&owned)).await)?;
        let response = self
            .client
            .post(self.endpoint())
            .bearer_auth(key.expose())
            .json(&body)
            .send()
            .await
            .map_err(|error| transport("could not send the request", &error))?;
        let status = response.status().as_u16();
        if !response.status().is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(http_error(status, &body));
        }
        read_stream(response, sink, turn).await
    }
}

impl Reasoner for MetaReasoner {
    fn turn(
        &self,
        request: TurnRequest,
        sink: TurnSink,
    ) -> BoxFuture<'_, Result<TurnOutcome, ReasonerError>> {
        Box::pin(self.run(request, sink))
    }

    fn forget_credentials(&self) {
        self.forget_key();
    }
}

/// Resolves once `cancel` is set, checking every [`CANCEL_POLL`].
async fn cancelled(cancel: &CancelToken) {
    while !cancel.is_cancelled() {
        tokio::time::sleep(CANCEL_POLL).await;
    }
}

/// Read the event stream into `turn` until its terminal event.
async fn read_stream(
    response: reqwest::Response,
    sink: &TurnSink,
    turn: &mut Turn,
) -> Result<TurnOutcome, ReasonerError> {
    let mut body = Box::pin(response.bytes_stream());
    let mut sse = SseBuffer::default();
    while let Some(chunk) = body.next().await {
        let chunk = chunk.map_err(|error| transport("the connection failed mid-reply", &error))?;
        sse.push(&chunk);
        while let Some(data) = sse.next_event() {
            if let Progress::Finished(outcome) = turn.apply(&data, sink)? {
                return Ok(outcome);
            }
        }
    }
    Err(ReasonerError::Transport(
        "the connection closed before the reply finished".to_string(),
    ))
}

/// A refused request, from its status and body.
fn http_error(status: u16, body: &str) -> ReasonerError {
    let message = format!("HTTP {status}: {}", provider_message(body));
    match status {
        401 | 403 => ReasonerError::Unauthorized(message),
        429 => ReasonerError::RateLimited(message),
        _ => ReasonerError::Protocol(message),
    }
}

/// The provider's own explanation: `error.message` from Meta's JSON error
/// body, or the start of whatever else it sent.
fn provider_message(body: &str) -> String {
    let parsed: Option<Value> = serde_json::from_str(body).ok();
    match parsed
        .as_ref()
        .and_then(|json| json.pointer("/error/message"))
        .and_then(Value::as_str)
    {
        Some(message) => message.to_string(),
        None => excerpt(body),
    }
}

/// A connection failure, with every cause in the chain.
fn transport(context: &str, error: &reqwest::Error) -> ReasonerError {
    let mut message = format!("{context}: {error}");
    let mut cause = std::error::Error::source(error);
    while let Some(inner) = cause {
        message.push_str(&format!(": {inner}"));
        cause = inner.source();
    }
    ReasonerError::Transport(message)
}

/// A key that could not be found, as the reasoner reports it.
fn no_credentials(error: CredentialError) -> ReasonerError {
    match error {
        CredentialError::Missing(detail) => ReasonerError::NoCredentials(detail),
        CredentialError::StoreUnavailable(detail) => ReasonerError::NoCredentials(format!(
            "the OS credential store is unavailable: {detail}"
        )),
    }
}

/// What a blocking job came back with; one that panicked is a bug, said
/// as one, never passed on as a panic of this task's own.
fn joined<T>(joined: Result<T, tokio::task::JoinError>) -> Result<T, ReasonerError> {
    joined.map_err(|error| ReasonerError::Bug(format!("building the request failed: {error}")))
}

/// `error` with every copy of the key scrubbed out.
fn redacted(error: ReasonerError, key: &Secret) -> ReasonerError {
    let scrub = |text: String| text.replace(key.expose(), REDACTED);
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
mod tests;
