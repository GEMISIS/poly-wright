//! The [`Reasoner`] on Meta's Model API, over the Responses protocol.
//!
//! One turn is one `POST {base}/responses` with `Authorization: Bearer <key>`
//! and `stream: true`, whose server-sent events are read by
//! [`crate::stream`]. The key is looked up afresh for every turn, on the
//! blocking pool, because reading the OS credential store can show a consent
//! prompt and must never stall the async reactor.
//!
//! Errors map as the contract says: 401 and 403 are
//! [`ReasonerError::Unauthorized`], 429 is [`ReasonerError::RateLimited`],
//! any other refusal or unreadable event is [`ReasonerError::Protocol`], and a
//! connection that fails or closes early is [`ReasonerError::Transport`].
//! Every message carries the provider's own words and never the key: anything
//! that could echo it is scrubbed before it leaves this module.

use std::sync::Arc;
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

/// How often a turn waiting on the network checks whether it was cancelled.
const CANCEL_POLL: Duration = Duration::from_millis(50);

/// What replaces the key wherever a message might echo it.
const REDACTED: &str = "[redacted]";

/// The [`Reasoner`] on Meta's Model API.
pub struct MetaReasoner {
    credentials: Arc<dyn CredentialProvider>,
    settings: Arc<dyn SettingsStore>,
    base_url: String,
    client: reqwest::Client,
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
        }
    }

    /// The URL turns are sent to.
    pub fn endpoint(&self) -> String {
        format!("{}/responses", self.base_url)
    }

    /// Run one turn.
    async fn run(
        &self,
        request: TurnRequest,
        sink: TurnSink,
    ) -> Result<TurnOutcome, ReasonerError> {
        if request.cancel.is_cancelled() {
            return Ok(Turn::default().cancelled());
        }
        let key = self.key().await?;
        self.exchange(&request, &sink, &key)
            .await
            .map_err(|error| redacted(error, &key))
    }

    /// The key for the configured credential source, read on the blocking
    /// pool.
    async fn key(&self) -> Result<Secret, ReasonerError> {
        let source = self
            .settings
            .load()
            .map(|settings| settings.credentials)
            .unwrap_or_else(|error| {
                tracing::warn!(%error, "the settings could not be read; using the default credential source");
                CredentialSource::default()
            });
        let credentials = Arc::clone(&self.credentials);
        let looked_up = tokio::task::spawn_blocking(move || credentials.key(source))
            .await
            .map_err(|error| {
                ReasonerError::NoCredentials(format!("the key lookup failed: {error}"))
            })?;
        let key = looked_up.map_err(no_credentials)?;
        match key.expose().trim().is_empty() {
            true => Err(ReasonerError::NoCredentials(
                "the configured API key is empty".to_string(),
            )),
            false => Ok(key),
        }
    }

    /// Send the request and read the reply.
    async fn exchange(
        &self,
        request: &TurnRequest,
        sink: &TurnSink,
        key: &Secret,
    ) -> Result<TurnOutcome, ReasonerError> {
        let response = self
            .client
            .post(self.endpoint())
            .bearer_auth(key.expose())
            .json(&crate::request::body(request))
            .send()
            .await
            .map_err(|error| transport("could not send the request", &error))?;
        let status = response.status().as_u16();
        if !response.status().is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(http_error(status, &body));
        }
        read_stream(response, &request.cancel, sink).await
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
}

/// Read the event stream to its terminal event, checking `cancel` between
/// chunks and while waiting for one.
async fn read_stream(
    response: reqwest::Response,
    cancel: &CancelToken,
    sink: &TurnSink,
) -> Result<TurnOutcome, ReasonerError> {
    let mut body = Box::pin(response.bytes_stream());
    let mut sse = SseBuffer::default();
    let mut turn = Turn::default();
    loop {
        if cancel.is_cancelled() {
            return Ok(turn.cancelled());
        }
        let chunk = match tokio::time::timeout(CANCEL_POLL, body.next()).await {
            Err(_waiting) => continue,
            Ok(Some(Ok(chunk))) => chunk,
            Ok(Some(Err(error))) => {
                return Err(transport("the connection failed mid-reply", &error));
            }
            Ok(None) => {
                return Err(ReasonerError::Transport(
                    "the connection closed before the reply finished".to_string(),
                ));
            }
        };
        sse.push(&chunk);
        while let Some(data) = sse.next_event() {
            if let Progress::Finished(outcome) = turn.apply(&data, sink)? {
                return Ok(outcome);
            }
        }
    }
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

/// `error` with every copy of the key scrubbed out.
fn redacted(error: ReasonerError, key: &Secret) -> ReasonerError {
    let scrub = |text: String| text.replace(key.expose(), REDACTED);
    match error {
        ReasonerError::NoCredentials(text) => ReasonerError::NoCredentials(scrub(text)),
        ReasonerError::Unauthorized(text) => ReasonerError::Unauthorized(scrub(text)),
        ReasonerError::RateLimited(text) => ReasonerError::RateLimited(scrub(text)),
        ReasonerError::Transport(text) => ReasonerError::Transport(scrub(text)),
        ReasonerError::Protocol(text) => ReasonerError::Protocol(scrub(text)),
    }
}

#[cfg(test)]
mod tests;
