//! Tests for the graphql-transport-ws client, against the mock server.

use futures_util::SinkExt;
use polywright_core::Secret;
use tokio::io::AsyncWriteExt;

use super::*;
use crate::mock_tests::{Mock, WsPlan};

const T: Duration = Duration::from_secs(5);

fn endpoint(url: &str, token: &str) -> Endpoint {
    Endpoint {
        url: url.to_string(),
        token: Secret::new(token.to_string()),
        subscriptions: true,
    }
}

#[test]
fn the_socket_address_follows_the_http_one() {
    assert_eq!(
        ws_url("http://127.0.0.1:9/"),
        Ok("ws://127.0.0.1:9/ws/graphql".into())
    );
    assert!(ws_url("https://x").is_err());
}

#[test]
fn messages_are_read_by_type() {
    assert_eq!(
        incoming(r#"{"type":"next","id":"1","payload":{"data":1}}"#),
        Some(Incoming::Next(json!({ "data": 1 })))
    );
    assert_eq!(
        incoming(r#"{"type":"error","id":"1","payload":[{"message":"m"}]}"#),
        Some(Incoming::Error(r#"[{"message":"m"}]"#.into()))
    );
    assert_eq!(
        incoming(r#"{"type":"complete","id":"1"}"#),
        Some(Incoming::Complete)
    );
    assert_eq!(incoming(r#"{"type":"ping"}"#), Some(Incoming::Ping));
    assert_eq!(incoming(r#"{"type":"pong"}"#), None);
    assert_eq!(incoming(r#"{"type":1}"#), None);
    assert_eq!(incoming(r#"{"id":"1"}"#), None);
    assert_eq!(incoming("nope"), None);
    assert_eq!(message_type(r#"{"type":"x"}"#), Some("x".into()));
    assert_eq!(message_type(r#"{"type":2}"#), None);
    assert_eq!(message_type(r#"{}"#), None);
    assert_eq!(message_type("nope"), None);
}

#[tokio::test]
async fn a_connection_is_authenticated_acknowledged_and_subscribed() {
    let mock = Mock::start().await;
    let (seen_tx, seen_rx) = tokio::sync::oneshot::channel();
    mock.ws_script(move |mut conn| async move {
        // Something before the ack is skipped: a ping, a binary frame, a
        // message that is not JSON.
        conn.expect("connection_init").await;
        conn.send(json!({ "type": "ping" })).await;
        let _ = conn.ws.send(Message::binary(vec![1u8])).await;
        conn.send_text("nope").await;
        conn.send(json!({ "type": "connection_ack" })).await;
        let subscribe = conn.expect("subscribe").await;
        let ping = conn.expect("ping").await;
        let pong = conn.expect("pong").await;
        let _ = seen_tx.send((subscribe, ping, pong));
        let _ = conn.ws.send(Message::binary(vec![2u8])).await;
        conn.send(json!({ "type": "pong" })).await;
        conn.send(json!({ "type": "next", "id": "1", "payload": { "data": { "x": 1 } } }))
            .await;
        conn.send(json!({ "type": "ping" })).await;
        conn.send(json!({ "type": "error", "id": "1", "payload": [] }))
            .await;
        conn.send(json!({ "type": "complete", "id": "1" })).await;
        conn.close().await;
    });
    let mut socket = Socket::connect(&endpoint(&mock.url, "tok"), T)
        .await
        .expect("connected");
    socket
        .subscribe("subscription S { x }", json!({ "a": 1 }))
        .await
        .expect("subscribed");
    socket.ping().await.expect("ping");
    socket.pong().await.expect("pong");
    let (subscribe, ping, pong) = seen_rx.await.expect("seen");
    assert_eq!(
        subscribe,
        json!({ "id": "1", "type": "subscribe", "payload": { "query": "subscription S { x }", "variables": { "a": 1 } } })
    );
    assert_eq!(ping, json!({ "type": "ping" }));
    assert_eq!(pong, json!({ "type": "pong" }));
    assert_eq!(
        socket.recv().await,
        Incoming::Next(json!({ "data": { "x": 1 } }))
    );
    assert_eq!(socket.recv().await, Incoming::Ping);
    assert_eq!(socket.recv().await, Incoming::Error("[]".into()));
    assert_eq!(socket.recv().await, Incoming::Complete);
    assert_eq!(socket.recv().await, Incoming::Closed);
    assert_eq!(socket.recv().await, Incoming::Closed);
    assert_eq!(
        mock.ws_headers(),
        vec![(Some("Bearer tok".into()), Some(PROTOCOL.into()))]
    );
}

#[tokio::test]
async fn a_socket_reset_reads_as_closed() {
    let mock = Mock::start().await;
    mock.ws_script(|mut conn| async move {
        conn.ack().await;
        // Gone without a closing handshake.
        let _ = conn.ws.get_mut().shutdown().await;
    });
    let mut socket = Socket::connect(&endpoint(&mock.url, "tok"), T)
        .await
        .expect("connected");
    assert_eq!(socket.recv().await, Incoming::Closed);
}

#[tokio::test]
async fn connecting_fails_cleanly() {
    // Not an http address.
    let error = Socket::connect(&endpoint("https://x", "t"), T).await.err();
    assert_eq!(
        error,
        Some("the sidecar's address is not http: https://x".into())
    );
    // An address that does not parse.
    let error = Socket::connect(&endpoint("http://bad host", "t"), T)
        .await
        .err();
    assert!(
        error
            .expect("error")
            .starts_with("bad subscription address")
    );
    // A token that cannot ride a header.
    let mock = Mock::start().await;
    let error = Socket::connect(&endpoint(&mock.url, "a\nb"), T).await.err();
    assert!(
        error
            .expect("error")
            .starts_with("the token cannot be sent")
    );
    // Nothing listening.
    let error = Socket::connect(&endpoint("http://127.0.0.1:1", "t"), T)
        .await
        .err();
    assert!(error.expect("error").starts_with("could not open"));
    // Refused.
    mock.ws(WsPlan::Refuse(401));
    let error = Socket::connect(&endpoint(&mock.url, "t"), T).await.err();
    assert!(error.expect("error").starts_with("could not open"));
    // No answer to the upgrade.
    mock.ws(WsPlan::Hang);
    let error = Socket::connect(&endpoint(&mock.url, "t"), Duration::from_millis(200))
        .await
        .err();
    assert_eq!(
        error,
        Some("the subscription socket did not open in time".into())
    );
}

#[tokio::test]
async fn an_unacknowledged_connection_fails_cleanly() {
    let mock = Mock::start().await;
    // Never acknowledged.
    mock.ws_script(|conn| conn.hold());
    let error = Socket::connect(&endpoint(&mock.url, "t"), Duration::from_millis(200))
        .await
        .err();
    assert_eq!(
        error,
        Some("the server did not acknowledge the connection in time".into())
    );
    // Closed properly before the ack.
    mock.ws_script(|mut conn| async move {
        conn.expect("connection_init").await;
        conn.close().await;
    });
    let error = Socket::connect(&endpoint(&mock.url, "t"), T).await.err();
    assert_eq!(
        error,
        Some("the server closed the socket before accepting it".into())
    );
    // Reset before the ack.
    mock.ws_script(|mut conn| async move {
        conn.expect("connection_init").await;
        let _ = conn.ws.get_mut().shutdown().await;
    });
    let error = Socket::connect(&endpoint(&mock.url, "t"), T).await.err();
    assert!(
        error
            .clone()
            .expect("error")
            .starts_with("the subscription socket failed"),
        "{error:?}"
    );
}

#[tokio::test]
async fn writing_to_a_dead_socket_fails() {
    let mock = Mock::start().await;
    mock.ws_script(|mut conn| async move {
        conn.ack().await;
        conn.close().await;
    });
    let mut socket = Socket::connect(&endpoint(&mock.url, "t"), T)
        .await
        .expect("connected");
    assert_eq!(socket.recv().await, Incoming::Closed);
    let error = socket.ping().await.err();
    assert!(
        error.clone().expect("error").starts_with("could not write"),
        "{error:?}"
    );
}
