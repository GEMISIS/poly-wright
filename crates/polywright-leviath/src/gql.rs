//! A small GraphQL client for the sidecar's `POST /graphql`.

use std::time::Duration;

use polywright_backend::BackendError;
use polywright_core::Secret;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

/// Where the sidecar listens, and the token it wants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    /// Its base URL, such as `http://127.0.0.1:53124`.
    pub url: String,
    /// The bearer token it was started with.
    pub token: Secret,
    /// Whether it serves `/ws/graphql` (the `graphql.subscriptions`
    /// capability); without it, runs are followed by polling.
    pub subscriptions: bool,
}

/// Why a GraphQL request failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GqlError {
    /// The server answered with a status other than 200.
    Http {
        /// The status code, such as 408.
        status: u16,
        /// The body, which Leviath writes as plain text.
        body: String,
    },
    /// The request never got an answer. It may still have taken effect.
    Transport(String),
    /// The server answered with an error, coded in `extensions.code`.
    Graphql {
        /// The code, such as `NOT_FOUND`.
        code: String,
        /// What it said.
        message: String,
    },
    /// The answer was not the shape PolyWright asked for.
    Decode(String),
}

/// The code Leviath answers a `spawnRun` with when it ran past the
/// server's own spawn deadline: whether its run started is not known, and
/// the spawn is to be sent again under the same idempotency key to find
/// out without starting a second one.
pub const SPAWN_OUTCOME_UNKNOWN: &str = "SPAWN_OUTCOME_UNKNOWN";

impl GqlError {
    /// Whether a mutation that failed this way may still have taken effect:
    /// a request deadline (408), a lost connection, or a spawn whose
    /// outcome Leviath says it does not know.
    pub fn is_uncertain(&self) -> bool {
        match self {
            GqlError::Http { status: 408, .. } | GqlError::Transport(_) => true,
            GqlError::Graphql { code, .. } => code == SPAWN_OUTCOME_UNKNOWN,
            _ => false,
        }
    }
}

impl std::fmt::Display for GqlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GqlError::Http { status, body } => write!(f, "HTTP {status}: {body}"),
            GqlError::Transport(message) => write!(f, "{message}"),
            GqlError::Graphql { code, message } => write!(f, "{message} ({code})"),
            GqlError::Decode(message) => write!(f, "unexpected answer: {message}"),
        }
    }
}

/// The [`BackendError`] a failed request becomes.
pub fn backend_error(error: GqlError) -> BackendError {
    let text = error.to_string();
    match error {
        GqlError::Http { status: 408, .. } | GqlError::Transport(_) => {
            BackendError::Transport(text)
        }
        GqlError::Graphql { code, .. } if code == SPAWN_OUTCOME_UNKNOWN => {
            BackendError::Transport(text)
        }
        GqlError::Http { .. } | GqlError::Decode(_) => BackendError::Unavailable(text),
        GqlError::Graphql { code, .. } => match code.as_str() {
            "NOT_FOUND" => BackendError::NotFound(text),
            "DAEMON_UNAVAILABLE" | "DAEMON_INCOMPATIBLE" | "UPSTREAM" | "INTERNAL" => {
                BackendError::Unavailable(text)
            }
            _ => BackendError::Rejected(text),
        },
    }
}

/// One entry of a response's `errors`.
#[derive(Debug, Deserialize)]
struct ErrorEntry {
    message: String,
    #[serde(default)]
    extensions: Option<Extensions>,
}

/// An error's `extensions`.
#[derive(Debug, Deserialize)]
struct Extensions {
    code: Option<String>,
}

/// A GraphQL response.
#[derive(Debug, Deserialize)]
struct Response {
    data: Option<Value>,
    #[serde(default)]
    errors: Vec<ErrorEntry>,
}

/// The first error in `errors`, as a [`GqlError`], or `None` when there is
/// none.
fn first_error(errors: Vec<ErrorEntry>) -> Option<GqlError> {
    let entry = errors.into_iter().next()?;
    let code = entry
        .extensions
        .and_then(|extensions| extensions.code)
        .unwrap_or_else(|| "UNKNOWN".to_string());
    Some(GqlError::Graphql {
        code,
        message: entry.message,
    })
}

/// Read a response body: its `data`, or its first error.
pub fn read_response(body: &[u8]) -> Result<Value, GqlError> {
    let response: Response = serde_json::from_slice(body).map_err(decode_error)?;
    if let Some(error) = first_error(response.errors) {
        return Err(error);
    }
    response
        .data
        .ok_or_else(|| GqlError::Decode("the answer carried no data".to_string()))
}

/// `data` as `T`.
pub fn decode<T: DeserializeOwned>(data: Value) -> Result<T, GqlError> {
    serde_json::from_value(data).map_err(decode_error)
}

/// An answer that did not have the expected shape.
fn decode_error(error: serde_json::Error) -> GqlError {
    GqlError::Decode(error.to_string())
}

/// A client for one sidecar.
#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    endpoint: Endpoint,
}

impl Client {
    /// A client for `endpoint`. Loopback only, so no proxy is ever used.
    pub fn new(endpoint: Endpoint) -> Self {
        Self {
            http: reqwest::Client::builder()
                .no_proxy()
                .build()
                .unwrap_or_default(),
            endpoint,
        }
    }

    /// The sidecar this client talks to.
    pub fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }

    /// Run `query` with `variables`, waiting at most `timeout`, and return
    /// its `data`.
    pub async fn request(
        &self,
        query: &str,
        variables: Value,
        timeout: Duration,
    ) -> Result<Value, GqlError> {
        let response = self
            .http
            .post(format!("{}/graphql", self.endpoint.url))
            .bearer_auth(self.endpoint.token.expose())
            .timeout(timeout)
            .json(&json!({ "query": query, "variables": variables }))
            .send()
            .await
            .map_err(transport)?;
        let status = response.status().as_u16();
        let body = response.bytes().await.map_err(transport)?;
        match status {
            200 => read_response(&body),
            _ => Err(GqlError::Http {
                status,
                body: String::from_utf8_lossy(&body).trim().to_string(),
            }),
        }
    }

    /// The bytes the sidecar serves at `path`, such as a run's artifact,
    /// waiting at most `timeout`. Anything but a 200 is an
    /// [`GqlError::Http`] with the body it said instead.
    pub async fn get_bytes(&self, path: &str, timeout: Duration) -> Result<Vec<u8>, GqlError> {
        let response = self
            .http
            .get(format!("{}{path}", self.endpoint.url))
            .bearer_auth(self.endpoint.token.expose())
            .timeout(timeout)
            .send()
            .await
            .map_err(transport)?;
        let status = response.status().as_u16();
        let body = response.bytes().await.map_err(transport)?;
        match status {
            200 => Ok(body.to_vec()),
            _ => Err(GqlError::Http {
                status,
                body: String::from_utf8_lossy(&body).trim().to_string(),
            }),
        }
    }
}

/// `text` as one segment of a URL's path: every byte but ASCII letters,
/// digits, `-`, `.`, `_` and `~` percent-encoded.
pub fn segment(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

/// A request that got no answer.
fn transport(error: reqwest::Error) -> GqlError {
    GqlError::Transport(format!("could not reach Leviath's API server: {error}"))
}

#[cfg(test)]
#[path = "gql_tests.rs"]
mod tests;
