//! Tests for the GraphQL client.

use super::*;
use crate::mock_tests::{Mock, Reply, data, gql_error};

const T: Duration = Duration::from_secs(5);

fn client(url: &str) -> Client {
    Client::new(Endpoint {
        url: url.to_string(),
        token: Secret::new("tok".into()),
        subscriptions: true,
    })
}

#[tokio::test]
async fn a_request_carries_the_token_and_returns_data() {
    let mock = Mock::start().await;
    mock.on("Q", data(json!({ "x": 1 })));
    let client = client(&mock.url);
    assert_eq!(client.endpoint().url, mock.url);
    let answer = client
        .request("query Q { x }", json!({ "a": 1 }), T)
        .await
        .expect("answer");
    assert_eq!(answer, json!({ "x": 1 }));
    let sent = mock.requests("Q");
    assert_eq!(sent[0].auth.as_deref(), Some("Bearer tok"));
    assert_eq!(sent[0].variables, json!({ "a": 1 }));
}

#[tokio::test]
async fn http_graphql_and_transport_failures_are_told_apart() {
    let mock = Mock::start().await;
    mock.on(
        "A",
        Reply::Status(408, "request took longer than 330 s\n".into()),
    )
    .on("B", gql_error("NOT_FOUND", "no such run"))
    .on("C", Reply::Json(json!({ "nope": true })))
    .on("D", Reply::Drop);
    let client = client(&mock.url);
    assert_eq!(
        client.request("query A { x }", json!({}), T).await,
        Err(GqlError::Http {
            status: 408,
            body: "request took longer than 330 s".into()
        })
    );
    assert_eq!(
        client.request("query B { x }", json!({}), T).await,
        Err(GqlError::Graphql {
            code: "NOT_FOUND".into(),
            message: "no such run".into()
        })
    );
    assert_eq!(
        client.request("query C { x }", json!({}), T).await,
        Err(GqlError::Decode("the answer carried no data".into()))
    );
    let dropped = client.request("query D { x }", json!({}), T).await;
    assert!(
        format!("{dropped:?}").starts_with("Err(Transport(\"could not reach"),
        "{dropped:?}"
    );
    let refused = self::client("http://127.0.0.1:1")
        .request("query E { x }", json!({}), T)
        .await;
    assert!(
        format!("{refused:?}").starts_with("Err(Transport("),
        "{refused:?}"
    );
}

#[tokio::test]
async fn a_body_cut_short_is_a_transport_failure() {
    // A server that promises more body than it sends.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let url = format!("http://{}", listener.local_addr().expect("addr"));
    tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (mut stream, _) = listener.accept().await.expect("accept");
        let mut buf = vec![0u8; 4096];
        let _ = stream.read(&mut buf).await;
        let _ = stream
            .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 100\r\n\r\n{\"da")
            .await;
    });
    let answer = client(&url).request("query F { x }", json!({}), T).await;
    assert!(
        format!("{answer:?}").starts_with("Err(Transport("),
        "{answer:?}"
    );
}

#[tokio::test]
async fn a_file_cut_short_is_a_transport_failure() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let url = format!("http://{}", listener.local_addr().expect("addr"));
    tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (mut stream, _) = listener.accept().await.expect("accept");
        let mut buf = vec![0u8; 4096];
        let _ = stream.read(&mut buf).await;
        let _ = stream
            .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 100\r\n\r\n\x89PNG")
            .await;
    });
    let answer = client(&url).get_bytes("/api/runs/r/artifacts/a", T).await;
    assert!(
        format!("{answer:?}").starts_with("Err(Transport("),
        "{answer:?}"
    );
}

#[test]
fn responses_are_read_for_data_or_their_first_error() {
    assert_eq!(read_response(br#"{"data":{"a":1}}"#), Ok(json!({ "a": 1 })));
    assert_eq!(
        read_response(br#"{"data":null,"errors":[{"message":"m"}]}"#),
        Err(GqlError::Graphql {
            code: "UNKNOWN".into(),
            message: "m".into()
        })
    );
    assert_eq!(
        read_response(br#"{"errors":[{"message":"m","extensions":{}}]}"#),
        Err(GqlError::Graphql {
            code: "UNKNOWN".into(),
            message: "m".into()
        })
    );
    assert!(format!("{:?}", read_response(b"not json")).starts_with("Err(Decode("));
    assert!(format!("{:?}", decode::<String>(json!(1))).starts_with("Err(Decode("));
    assert_eq!(decode::<u8>(json!(1)), Ok(1));
}

#[test]
fn errors_become_backend_errors() {
    let http = |status| GqlError::Http {
        status,
        body: "b".into(),
    };
    let gql = |code: &str| GqlError::Graphql {
        code: code.into(),
        message: "m".into(),
    };
    assert_eq!(
        backend_error(http(408)),
        BackendError::Transport("HTTP 408: b".into())
    );
    assert_eq!(
        backend_error(GqlError::Transport("t".into())),
        BackendError::Transport("t".into())
    );
    assert_eq!(
        backend_error(http(503)),
        BackendError::Unavailable("HTTP 503: b".into())
    );
    assert_eq!(
        backend_error(GqlError::Decode("d".into())),
        BackendError::Unavailable("unexpected answer: d".into())
    );
    assert_eq!(
        backend_error(gql("NOT_FOUND")),
        BackendError::NotFound("m (NOT_FOUND)".into())
    );
    for code in [
        "DAEMON_UNAVAILABLE",
        "DAEMON_INCOMPATIBLE",
        "UPSTREAM",
        "INTERNAL",
    ] {
        assert_eq!(
            backend_error(gql(code)),
            BackendError::Unavailable(format!("m ({code})"))
        );
    }
    assert_eq!(
        backend_error(gql("CONFLICT")),
        BackendError::Rejected("m (CONFLICT)".into())
    );
    // A spawn past Leviath's own deadline may have started its run.
    assert_eq!(
        backend_error(gql(SPAWN_OUTCOME_UNKNOWN)),
        BackendError::Transport(format!("m ({SPAWN_OUTCOME_UNKNOWN})"))
    );
}

#[test]
fn only_a_deadline_or_a_lost_connection_is_uncertain() {
    assert!(
        GqlError::Http {
            status: 408,
            body: String::new()
        }
        .is_uncertain()
    );
    assert!(GqlError::Transport(String::new()).is_uncertain());
    let coded = |code: &str| GqlError::Graphql {
        code: code.into(),
        message: String::new(),
    };
    assert!(coded(SPAWN_OUTCOME_UNKNOWN).is_uncertain());
    assert!(!coded("BAD_USER_INPUT").is_uncertain());
    assert!(
        !GqlError::Http {
            status: 500,
            body: String::new()
        }
        .is_uncertain()
    );
    assert!(!GqlError::Decode(String::new()).is_uncertain());
}
