//! A small graphql-transport-ws client for the sidecar's `/ws/graphql`.
//!
//! One socket carries one subscription. The token rides the `Authorization`
//! header, never the URL. Leviath sends no keepalives of its own on this
//! route (gap G9), so the caller pings on a timer with [`Socket::ping`].

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use crate::gql::Endpoint;

/// The subprotocol Leviath speaks on `/ws/graphql`.
pub const PROTOCOL: &str = "graphql-transport-ws";

/// The id of the one subscription a socket carries.
const SUBSCRIPTION_ID: &str = "1";

/// Something the server sent.
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    /// A `next` message's payload: `{ data }` or `{ errors }`.
    Next(Value),
    /// The server refused or ended the subscription with an error.
    Error(String),
    /// The server ended the subscription.
    Complete,
    /// The server pinged; answer with [`Socket::pong`].
    Ping,
    /// The socket closed or failed.
    Closed,
}

/// An open, acknowledged graphql-transport-ws connection.
pub struct Socket {
    stream: WebSocketStream<MaybeTlsStream<TcpStream>>,
}

/// `ws://host:port/ws/graphql` for a sidecar at `http://host:port`.
pub fn ws_url(base: &str) -> Result<String, String> {
    base.strip_prefix("http://")
        .map(|rest| format!("ws://{}/ws/graphql", rest.trim_end_matches('/')))
        .ok_or_else(|| format!("the sidecar's address is not http: {base}"))
}

impl Socket {
    /// Connect to `endpoint`, and wait at most `timeout` for the server to
    /// acknowledge the connection.
    pub async fn connect(endpoint: &Endpoint, timeout: Duration) -> Result<Socket, String> {
        let mut request = ws_url(&endpoint.url)?
            .into_client_request()
            .map_err(|e| format!("bad subscription address: {e}"))?;
        let bearer = HeaderValue::from_str(&format!("Bearer {}", endpoint.token.expose()))
            .map_err(|e| format!("the token cannot be sent: {e}"))?;
        let headers = request.headers_mut();
        headers.insert("Authorization", bearer);
        headers.insert("Sec-WebSocket-Protocol", HeaderValue::from_static(PROTOCOL));
        let (stream, _) = tokio::time::timeout(timeout, tokio_tungstenite::connect_async(request))
            .await
            .map_err(|_| "the subscription socket did not open in time".to_string())?
            .map_err(|e| format!("could not open the subscription socket: {e}"))?;
        let mut socket = Socket { stream };
        // A write that fails here shows as the read below failing.
        let _ = socket
            .send(json!({ "type": "connection_init", "payload": {} }))
            .await;
        tokio::time::timeout(timeout, socket.acknowledged())
            .await
            .map_err(|_| "the server did not acknowledge the connection in time".to_string())?
            .map(|()| socket)
    }

    /// Wait for `connection_ack`.
    async fn acknowledged(&mut self) -> Result<(), String> {
        loop {
            match self.stream.next().await {
                Some(Ok(Message::Text(text))) => {
                    if message_type(&text).as_deref() == Some("connection_ack") {
                        return Ok(());
                    }
                }
                Some(Ok(_)) => {}
                Some(Err(e)) => return Err(format!("the subscription socket failed: {e}")),
                None => return Err("the server closed the socket before accepting it".into()),
            }
        }
    }

    /// Send one protocol message.
    pub async fn send(&mut self, message: Value) -> Result<(), String> {
        self.stream
            .send(Message::text(message.to_string()))
            .await
            .map_err(|e| format!("could not write to the subscription socket: {e}"))
    }

    /// Start the subscription `query` with `variables`.
    pub async fn subscribe(&mut self, query: &str, variables: Value) -> Result<(), String> {
        self.send(json!({
            "id": SUBSCRIPTION_ID,
            "type": "subscribe",
            "payload": { "query": query, "variables": variables },
        }))
        .await
    }

    /// Ping the server, which keeps the connection from going idle.
    pub async fn ping(&mut self) -> Result<(), String> {
        self.send(json!({ "type": "ping" })).await
    }

    /// Answer the server's ping.
    pub async fn pong(&mut self) -> Result<(), String> {
        self.send(json!({ "type": "pong" })).await
    }

    /// The next thing the server sent. Cancel-safe: dropping the future
    /// loses nothing.
    pub async fn recv(&mut self) -> Incoming {
        loop {
            let text = match self.stream.next().await {
                Some(Ok(Message::Text(text))) => text,
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return Incoming::Closed,
                Some(Ok(_)) => continue,
            };
            if let Some(incoming) = incoming(&text) {
                return incoming;
            }
        }
    }
}

/// A message's `type`.
fn message_type(text: &str) -> Option<String> {
    let value: Value = serde_json::from_str(text).ok()?;
    value.get("type")?.as_str().map(str::to_string)
}

/// What a text message means, or `None` for one with nothing to act on, such
/// as a `pong`.
pub fn incoming(text: &str) -> Option<Incoming> {
    let value: Value = serde_json::from_str(text).ok()?;
    let payload = value.get("payload").cloned().unwrap_or(Value::Null);
    match value.get("type")?.as_str()? {
        "next" => Some(Incoming::Next(payload)),
        "error" => Some(Incoming::Error(payload.to_string())),
        "complete" => Some(Incoming::Complete),
        "ping" => Some(Incoming::Ping),
        _ => None,
    }
}

#[cfg(test)]
#[path = "ws_tests.rs"]
mod tests;
