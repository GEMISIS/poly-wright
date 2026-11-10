//! Tests for the catalog and provider setup, against the mock sidecar.

use serde_json::json;

use super::*;
use crate::gql::Endpoint;
use crate::mock_tests::{Mock, Reply, data, gql_error};

const T: Duration = Duration::from_secs(5);

async fn mock() -> (Mock, Client) {
    let mock = Mock::start().await;
    let client = Client::new(Endpoint {
        url: mock.url.clone(),
        token: Secret::new("token".into()),
        subscriptions: false,
    });
    (mock, client)
}

fn config_reply(order: &[&str], default: &str) -> Reply {
    data(json!({ "config": {
        "routing": { "defaultProvider": default, "providerOrder": order },
        "providers": [
            { "id": "openai", "name": "OpenAI", "auth": "API_KEY", "isEnabled": true },
            { "id": "anthropic", "name": "Anthropic", "auth": "API_KEY", "isEnabled": false },
            { "id": "codex", "name": "OpenAI Codex", "auth": "SIGN_IN", "isEnabled": false },
            { "id": "ollama", "name": "Ollama", "auth": "NONE", "isEnabled": true },
            { "id": "future", "name": "Future", "auth": "PASSKEY", "isEnabled": false },
        ],
        "gateways": [{ "name": "acme" }],
    } }))
}

fn row(provider: &str, model: &str, inputs: &[&str]) -> Value {
    json!({
        "modelId": model, "providerName": provider, "displayName": null,
        "supportsTools": true, "inputTypes": inputs, "outputTypes": ["text/*"],
    })
}

fn page(cursor: Option<&str>, rows: Vec<Value>) -> Reply {
    data(json!({ "models": { "cursor": cursor, "results": rows } }))
}

fn key() -> Secret {
    Secret::new("sk-secret-123".into())
}

fn rejected(text: &str) -> BackendError {
    BackendError::Rejected(text.into())
}

// ─── models and providers ────────────────────────────────────────────────────

#[tokio::test]
async fn models_are_read_page_by_page_and_marked_configured() {
    let (mock, client) = mock().await;
    mock.on("PolywrightConfig", config_reply(&[], "openai"))
        .on(
            "PolywrightModels",
            page(
                Some("c1"),
                vec![
                    row("openai", "gpt", &["image/*"]),
                    row("anthropic", "claude", &[]),
                ],
            ),
        )
        .on(
            "PolywrightModels",
            page(None, vec![row("acme", "mesh", &["model/*"])]),
        );
    let models = models(&client, T).await.expect("models");
    let summary: Vec<(String, String, bool)> = models
        .iter()
        .map(|m| (m.provider.clone(), m.model.clone(), m.configured))
        .collect();
    assert_eq!(
        summary,
        [
            ("openai".into(), "gpt".into(), true),
            ("anthropic".into(), "claude".into(), false),
            ("acme".into(), "mesh".into(), true),
        ]
    );
    assert_eq!(models[0].input_types, ["image/*"]);
    assert_eq!(models[0].output_types, ["text/*"]);
    assert!(models[0].supports_tools);
    let pages: Vec<Value> = mock
        .requests("PolywrightModels")
        .into_iter()
        .map(|r| r.variables)
        .collect();
    assert_eq!(pages, [json!({ "after": null }), json!({ "after": "c1" })]);
}

fn catalog_row(provider: &str, model: &str, configured: bool) -> Value {
    json!({
        "modelId": model, "providerName": provider, "displayName": "Shown",
        "supportsTools": false, "inputTypes": ["text/*"], "outputTypes": ["video/*"],
        "isConfigured": configured, "auth": "API_KEY",
        "pricing": { "inputPerMtok": "0", "outputPerMtok": "0",
            "unit": { "usd": "0.15", "unit": "VIDEO_SECOND", "label": "s" } },
    })
}

fn catalog_page(cursor: Option<&str>, rows: Vec<Value>) -> Reply {
    data(json!({ "catalog": { "cursor": cursor, "results": rows } }))
}

#[tokio::test]
async fn a_model_carries_its_context_window_when_leviath_knows_it() {
    let (mock, client) = mock().await;
    let mut roomy = row("openai", "gpt", &[]);
    roomy["maxContextTokens"] = json!(200_000);
    let mut zero = row("openai", "gpt-mini", &[]);
    zero["maxContextTokens"] = json!(0);
    let unsaid = row("openai", "gpt-old", &[]);
    let mut offered = catalog_row("google", "veo", false);
    offered["maxContextTokens"] = json!(1_000_000);
    let mut offered_zero = catalog_row("google", "veo-lite", false);
    offered_zero["maxContextTokens"] = json!(0);
    mock.on("PolywrightConfig", config_reply(&[], "openai"))
        .on("PolywrightModels", page(None, vec![roomy, zero, unsaid]))
        .on(
            "PolywrightCatalog",
            catalog_page(None, vec![offered, offered_zero]),
        );
    let models = models(&client, T).await.expect("models");
    let windows: Vec<(&str, Option<u32>)> = models
        .iter()
        .map(|model| (model.model.as_str(), model.context_window))
        .collect();
    assert_eq!(
        windows,
        [
            ("gpt", Some(200_000)),
            ("gpt-mini", None),
            ("gpt-old", None),
            ("veo", Some(1_000_000)),
            ("veo-lite", None),
        ]
    );
}

#[tokio::test]
async fn a_routable_model_carries_its_price() {
    let (mock, client) = mock().await;
    let mut priced = row("google", "veo", &[]);
    priced["pricing"] = json!({ "inputPerMtok": "0.4", "outputPerMtok": "0" });
    let mut unpriced = row("meta", "muse", &[]);
    unpriced["pricing"] = Value::Null;
    mock.on("PolywrightConfig", config_reply(&[], "openai"))
        .on("PolywrightModels", page(None, vec![priced, unpriced]))
        .on("PolywrightCatalog", catalog_page(None, vec![]));
    let models = models(&client, T).await.expect("models");
    assert_eq!(
        models[0].pricing,
        Some(ModelPricing {
            input_per_mtok: "0.4".into(),
            output_per_mtok: "0".into(),
            unit: None,
        })
    );
    assert_eq!(models[1].pricing, None);
}

#[tokio::test]
async fn the_catalog_adds_models_on_providers_not_set_up() {
    let (mock, client) = mock().await;
    mock.on("PolywrightConfig", config_reply(&[], "openai"))
        .on(
            "PolywrightModels",
            page(None, vec![row("openai", "gpt", &[])]),
        )
        .on(
            "PolywrightCatalog",
            catalog_page(
                Some("k1"),
                vec![
                    catalog_row("google", "veo", false),
                    // Already routable: skipped.
                    catalog_row("openai", "gpt", false),
                ],
            ),
        )
        .on(
            "PolywrightCatalog",
            catalog_page(
                None,
                vec![
                    catalog_row("meshy", "meshy-5", false),
                    // Set up after all: `models` is the truth for it.
                    catalog_row("anthropic", "claude", true),
                ],
            ),
        );
    let models = models(&client, T).await.expect("models");
    let summary: Vec<(String, String, bool)> = models
        .iter()
        .map(|m| (m.provider.clone(), m.model.clone(), m.configured))
        .collect();
    assert_eq!(
        summary,
        [
            ("openai".into(), "gpt".into(), true),
            ("google".into(), "veo".into(), false),
            ("meshy".into(), "meshy-5".into(), false),
        ]
    );
    assert_eq!(
        models[1],
        ModelInfo {
            provider: "google".into(),
            model: "veo".into(),
            display_name: Some("Shown".into()),
            input_types: vec!["text/*".into()],
            output_types: vec!["video/*".into()],
            supports_tools: false,
            context_window: None,
            configured: false,
            pricing: Some(ModelPricing {
                input_per_mtok: "0".into(),
                output_per_mtok: "0".into(),
                unit: Some(UnitPrice {
                    usd: "0.15".into(),
                    unit: "VIDEO_SECOND".into(),
                    label: "s".into(),
                }),
            }),
        }
    );
    let pages: Vec<Value> = mock
        .requests("PolywrightCatalog")
        .into_iter()
        .map(|r| r.variables)
        .collect();
    assert_eq!(pages, [json!({ "after": null }), json!({ "after": "k1" })]);
}

#[tokio::test]
async fn a_catalog_that_cannot_be_read_leaves_the_routable_models() {
    let _t = polywright_testkit::tracing_guard();
    let (mock, client) = mock().await;
    mock.on("PolywrightConfig", config_reply(&[], "openai"))
        .on(
            "PolywrightModels",
            page(None, vec![row("openai", "gpt", &[])]),
        )
        .on("PolywrightCatalog", gql_error("INTERNAL", "no catalog"));
    let models = models(&client, T).await.expect("models");
    assert_eq!(models.len(), 1);
}

#[tokio::test]
async fn a_catalog_cursor_that_never_ends_stops_after_the_page_cap() {
    let (mock, client) = mock().await;
    mock.on("PolywrightConfig", config_reply(&[], "openai"))
        .on("PolywrightModels", page(None, vec![]))
        .on(
            "PolywrightCatalog",
            catalog_page(Some("again"), vec![catalog_row("google", "veo", false)]),
        );
    let models = models(&client, T).await.expect("models");
    // The same row each page: only its first copy is added.
    assert_eq!(models.len(), 1);
    assert_eq!(mock.requests("PolywrightCatalog").len(), MAX_MODEL_PAGES);
}

fn servers(cursor: Option<&str>, rows: Value) -> Reply {
    data(json!({ "mcpServers": { "cursor": cursor, "results": rows } }))
}

fn mime_page(cursor: Option<&str>, rows: Value) -> Reply {
    data(json!({ "mimeRows": { "cursor": cursor, "results": rows } }))
}

fn mime_shape(mime_type: &str, text: bool, tokens: Value) -> Value {
    json!({
        "mimeType": mime_type, "family": if text { "text" } else { "image" },
        "isText": text, "extensions": [], "magic": null, "standIn": null,
        "tokens": tokens,
    })
}

#[tokio::test]
async fn mime_rows_are_read_page_by_page_with_every_token_rule() {
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightMimeRows",
        mime_page(
            Some("c1"),
            json!([
                mime_shape("text/x-a", true, json!({ "__typename": "PerByteOutput", "tokensPerByte": 0.25 })),
                mime_shape("image/x-b", false, json!({ "__typename": "PerPixelOutput", "pixelsPerToken": 750, "max": 1600 })),
                mime_shape("audio/x-c", false, json!({ "__typename": "PerSecondOutput", "tokensPerSecond": 32 })),
            ]),
        ),
    )
    .on(
        "PolywrightMimeRows",
        mime_page(
            None,
            json!([
                mime_shape("application/x-d", false, json!({ "__typename": "PerPageOutput", "tokensPerPage": 258 })),
                mime_shape("application/x-e", false, json!({ "__typename": "FixedOutput", "tokens": 85 })),
                { "mimeType": "image/png", "extensions": ["png"], "magic": "89504E47" },
            ]),
        ),
    );
    let rows = mime_rows(&client, T).await.expect("rows");
    let tokens: Vec<(&str, Option<TokenRule>)> = rows
        .iter()
        .map(|(key, row)| (key.as_str(), row.tokens))
        .collect();
    assert_eq!(
        tokens,
        [
            ("application/x-d", Some(TokenRule::PerPage(258))),
            ("application/x-e", Some(TokenRule::Fixed(85))),
            ("audio/x-c", Some(TokenRule::PerSecond(32))),
            ("image/png", None),
            (
                "image/x-b",
                Some(TokenRule::PerPixel {
                    divisor: 750,
                    max: 1600
                })
            ),
            ("text/x-a", Some(TokenRule::PerByte(0.25))),
        ]
    );
    let png = &rows["image/png"];
    assert_eq!(
        (png.text, png.magic.as_deref(), png.extensions.clone()),
        (None, Some("89504E47"), Some(vec!["png".to_string()]))
    );
    assert_eq!(rows["text/x-a"].text, Some(true));
    assert_eq!(rows["text/x-a"].check, None);
    let pages = mock.requests("PolywrightMimeRows");
    assert_eq!(pages[1].variables["after"], "c1");
}

#[tokio::test]
async fn mime_rows_stop_at_the_page_cap_and_report_a_failure() {
    let (mock, client) = mock().await;
    mock.on("PolywrightMimeRows", mime_page(Some("again"), json!([])));
    assert_eq!(mime_rows(&client, T).await, Ok(MimeRows::new()));
    assert_eq!(mock.requests("PolywrightMimeRows").len(), MAX_MIME_PAGES);
    let (refusing, client) = self::mock().await;
    refusing.on("PolywrightMimeRows", gql_error("FORBIDDEN", "not allowed"));
    assert!(mime_rows(&client, T).await.is_err());
}

#[tokio::test]
async fn a_mime_row_write_sends_only_what_it_sets_and_reads_the_row_back() {
    let (mock, client) = mock().await;
    let back = mime_shape(
        "application/x-thing",
        true,
        json!({ "__typename": "PerByteOutput", "tokensPerByte": 0.25 }),
    );
    mock.on(
        "PolywrightUpsertMimeRow",
        data(json!({ "upsertMimeRow": { "mimeRow": back } })),
    );
    let bare = MimeRow {
        text: Some(true),
        ..MimeRow::default()
    };
    let written = upsert_mime_row(&client, "application/x-thing", &bare, T)
        .await
        .expect("written");
    assert_eq!(written.family.as_deref(), Some("text"));
    let full = MimeRow {
        family: Some("model".into()),
        text: Some(false),
        tokens: Some(TokenRule::PerByte(0.5)),
        extensions: Some(vec!["thing".into()]),
        magic: Some("CAFE".into()),
        stand_in: Some("[a thing]".into()),
        check: Some("never_sent".into()),
    };
    upsert_mime_row(&client, "model/x-thing", &full, T)
        .await
        .expect("written");
    let rules = [
        TokenRule::PerPixel {
            divisor: 750,
            max: 1600,
        },
        TokenRule::PerSecond(32),
        TokenRule::PerPage(258),
        TokenRule::Fixed(85),
    ];
    for rule in rules {
        let row = MimeRow {
            tokens: Some(rule),
            ..MimeRow::default()
        };
        upsert_mime_row(&client, "model/x-thing", &row, T)
            .await
            .expect("written");
    }
    let sent: Vec<Value> = mock
        .requests("PolywrightUpsertMimeRow")
        .into_iter()
        .map(|request| request.variables["request"]["row"].clone())
        .collect();
    assert_eq!(
        sent,
        vec![
            json!({ "mimeType": "application/x-thing", "isText": true }),
            json!({
                "mimeType": "model/x-thing", "family": "model", "isText": false,
                "extensions": ["thing"], "magic": "CAFE", "standIn": "[a thing]",
                "tokens": { "perByte": 0.5 },
            }),
            json!({ "mimeType": "model/x-thing", "tokens": { "perPixel": { "pixelsPerToken": 750, "max": 1600 } } }),
            json!({ "mimeType": "model/x-thing", "tokens": { "perSecond": 32 } }),
            json!({ "mimeType": "model/x-thing", "tokens": { "perPage": 258 } }),
            json!({ "mimeType": "model/x-thing", "tokens": { "fixed": 85 } }),
        ]
    );
    let (refusing, client) = self::mock().await;
    refusing.on(
        "PolywrightUpsertMimeRow",
        gql_error("FORBIDDEN", "admin only"),
    );
    assert!(
        upsert_mime_row(&client, "model/x-thing", &bare, T)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn mcp_servers_are_read_page_by_page_without_the_broken_ones() {
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightMcpServers",
        servers(
            Some("c1"),
            json!([
                { "name": "files", "command": "npx", "args": ["-y", "@modelcontextprotocol/server-filesystem"], "url": null, "configError": null },
                { "name": "broken", "command": null, "args": [], "url": null, "configError": "names neither a command nor a URL" },
            ]),
        ),
    )
    .on(
        "PolywrightMcpServers",
        servers(
            None,
            json!([{ "name": "github", "command": null, "args": [], "url": "https://api.githubcopilot.com/mcp/", "configError": null }]),
        ),
    );
    let found = mcp_servers(&client, T).await.expect("servers");
    assert_eq!(
        found,
        vec![
            McpServer {
                name: "files".into(),
                command: Some("npx".into()),
                args: vec![
                    "-y".into(),
                    "@modelcontextprotocol/server-filesystem".into()
                ],
                url: None,
            },
            McpServer {
                name: "github".into(),
                command: None,
                args: Vec::new(),
                url: Some("https://api.githubcopilot.com/mcp/".into()),
            },
        ]
    );
    assert!(polywright_backend::github_server(&found).is_some_and(|s| s.name == "github"));
    let pages: Vec<Value> = mock
        .requests("PolywrightMcpServers")
        .into_iter()
        .map(|r| r.variables)
        .collect();
    assert_eq!(pages, [json!({ "after": null }), json!({ "after": "c1" })]);
}

#[tokio::test]
async fn mcp_servers_stop_at_the_page_cap_and_report_a_failure() {
    let (mock, client) = mock().await;
    assert!(matches!(
        mcp_servers(&client, T).await,
        Err(BackendError::Unavailable(_))
    ));
    mock.on("PolywrightMcpServers", servers(Some("again"), json!([])));
    assert_eq!(mcp_servers(&client, T).await, Ok(Vec::new()));
    // One more: the first request, which nothing answered.
    assert_eq!(
        mock.requests("PolywrightMcpServers").len(),
        MAX_MCP_PAGES + 1
    );
    let (mock, client) = self::mock().await;
    mock.on(
        "PolywrightMcpServers",
        gql_error("BAD_USER_INPUT", "bad cursor"),
    );
    assert_eq!(
        mcp_servers(&client, T).await,
        Err(rejected("bad cursor (BAD_USER_INPUT)"))
    );
}

#[tokio::test]
async fn a_cursor_that_never_ends_stops_after_the_page_cap() {
    let (mock, client) = mock().await;
    mock.on("PolywrightConfig", config_reply(&[], "")).on(
        "PolywrightModels",
        page(Some("again"), vec![row("openai", "gpt", &[])]),
    );
    let models = models(&client, T).await.expect("models");
    assert_eq!(models.len(), MAX_MODEL_PAGES);
    assert_eq!(mock.requests("PolywrightModels").len(), MAX_MODEL_PAGES);
}

#[tokio::test]
async fn models_fail_when_the_config_or_a_page_cannot_be_read() {
    let (mock, client) = mock().await;
    assert!(matches!(
        models(&client, T).await,
        Err(BackendError::Unavailable(_))
    ));
    mock.on("PolywrightConfig", config_reply(&[], "openai")).on(
        "PolywrightModels",
        gql_error("BAD_USER_INPUT", "bad cursor"),
    );
    assert_eq!(
        models(&client, T).await,
        Err(rejected("bad cursor (BAD_USER_INPUT)"))
    );
}

#[tokio::test]
async fn providers_list_the_config_s_providers_then_its_gateways() {
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightConfig",
        config_reply(&["anthropic", "openai"], "openai"),
    );
    let (providers, order) = providers(&client, T).await.expect("providers");
    let summary: Vec<(&str, ProviderAuth, bool)> = providers
        .iter()
        .map(|p| (p.id.as_str(), p.auth, p.configured))
        .collect();
    assert_eq!(
        summary,
        [
            ("openai", ProviderAuth::ApiKey, true),
            ("anthropic", ProviderAuth::ApiKey, false),
            ("codex", ProviderAuth::SignIn, false),
            ("ollama", ProviderAuth::None, true),
            ("future", ProviderAuth::Other, false),
            ("acme", ProviderAuth::Other, true),
        ]
    );
    assert_eq!(providers[2].name, "OpenAI Codex");
    assert_eq!(order, ["anthropic", "openai"]);
}

#[tokio::test]
async fn an_empty_provider_order_falls_back_to_the_default_provider() {
    let (mock, client) = mock().await;
    mock.on("PolywrightConfig", config_reply(&[], "openai"))
        .on("PolywrightConfig", config_reply(&[], ""));
    assert_eq!(providers(&client, T).await.expect("first").1, ["openai"]);
    assert_eq!(
        providers(&client, T).await.expect("second").1,
        Vec::<String>::new()
    );
}

#[tokio::test]
async fn providers_fail_when_the_config_cannot_be_read() {
    let (_mock, client) = mock().await;
    assert!(providers(&client, T).await.is_err());
}

// ─── connecting ──────────────────────────────────────────────────────────────

fn api_key(provider: &str) -> ConnectHow {
    ConnectHow::ApiKey {
        provider: provider.into(),
        get_key_url: None,
        steps: Vec::new(),
    }
}

fn endpoint(needs_key: bool, models: &[&str]) -> ConnectHow {
    ConnectHow::Endpoint {
        name: "openrouter".into(),
        base_url: "https://openrouter.ai/api/v1".into(),
        models: models.iter().map(|m| m.to_string()).collect(),
        needs_key,
    }
}

fn script(base_url: Option<&str>) -> ConnectHow {
    ConnectHow::Script {
        name: "acme".into(),
        source: "fn inference(state, request) { () }".into(),
        base_url: base_url.map(str::to_string),
        models: vec!["mesh-1".into()],
        needs_key: false,
        steps: Vec::new(),
    }
}

#[test]
fn a_provider_that_needs_a_key_is_refused_without_one() {
    let key = key();
    assert_eq!(
        check_key(&api_key("openai"), None),
        Err(rejected("openai needs an API key to connect"))
    );
    assert_eq!(check_key(&api_key("openai"), Some(&key)), Ok(()));
    assert_eq!(
        check_key(&endpoint(true, &[]), None),
        Err(rejected("openrouter needs an API key to connect"))
    );
    assert_eq!(check_key(&endpoint(false, &[]), None), Ok(()));
    assert_eq!(check_key(&script(None), None), Ok(()));
    let sign_in = ConnectHow::SignIn {
        provider: "codex".into(),
    };
    assert_eq!(check_key(&sign_in, None), Ok(()));
}

fn updated() -> Reply {
    data(json!({ "updateConfig": { "config": { "gateways": [] } } }))
}

fn upserted(compiles: Option<bool>, error: Option<&str>) -> Reply {
    data(json!({ "upsertScript": { "script": {
        "name": "acme", "compiles": compiles, "compileError": error,
    } } }))
}

fn update_requests(mock: &Mock) -> Vec<Value> {
    mock.requests("PolywrightUpdateConfig")
        .into_iter()
        .map(|r| r.variables["request"].clone())
        .collect()
}

#[tokio::test]
async fn an_api_key_is_written_to_its_provider() {
    let (mock, client) = mock().await;
    mock.on("PolywrightUpdateConfig", updated());
    let key = key();
    let written = write_provider(&client, &api_key("openai"), Some(&key), T).await;
    assert_eq!(
        written,
        Ok(Written::Connected {
            provider: "openai".into()
        })
    );
    assert_eq!(
        update_requests(&mock),
        [json!({ "providers": [{ "provider": "openai", "key": "sk-secret-123" }] })]
    );
}

#[tokio::test]
async fn an_endpoint_becomes_an_openai_compatible_gateway() {
    let (mock, client) = mock().await;
    mock.on("PolywrightUpdateConfig", updated());
    let key = key();
    write_provider(&client, &endpoint(true, &["mesh"]), Some(&key), T)
        .await
        .expect("with a key");
    write_provider(&client, &endpoint(false, &[]), None, T)
        .await
        .expect("without one");
    assert_eq!(
        update_requests(&mock),
        [
            json!({ "upsertGateways": [{
                "name": "openrouter", "kind": "OPENAI_COMPATIBLE",
                "baseUrl": "https://openrouter.ai/api/v1", "apiKey": "sk-secret-123",
                "models": ["mesh"],
            }] }),
            json!({ "upsertGateways": [{
                "name": "openrouter", "kind": "OPENAI_COMPATIBLE",
                "baseUrl": "https://openrouter.ai/api/v1",
            }] }),
        ]
    );
}

#[tokio::test]
async fn a_script_is_written_then_served_by_a_script_gateway() {
    let (mock, client) = mock().await;
    mock.on("PolywrightUpsertScript", upserted(Some(true), None))
        .on("PolywrightUpdateConfig", updated());
    let written = write_provider(&client, &script(Some("https://api.acme.dev")), None, T).await;
    assert_eq!(
        written,
        Ok(Written::Connected {
            provider: "acme".into()
        })
    );
    assert_eq!(
        mock.requests("PolywrightUpsertScript")[0].variables,
        json!({ "request": {
            "script": { "kind": "PROVIDER", "name": "acme" },
            "content": "fn inference(state, request) { () }",
        } })
    );
    assert_eq!(
        update_requests(&mock),
        [json!({ "upsertGateways": [{
            "name": "acme", "kind": "SCRIPT", "baseUrl": "https://api.acme.dev",
            "script": "acme", "models": ["mesh-1"],
        }] })]
    );
}

#[tokio::test]
async fn a_script_that_does_not_compile_is_taken_out_and_refused() {
    let _t = polywright_testkit::tracing_guard();
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightUpsertScript",
        upserted(Some(false), Some("line 1: oops")),
    )
    .on("PolywrightUpsertScript", upserted(None, None))
    .on("PolywrightDeleteScript", gql_error("NOT_FOUND", "gone"))
    .on(
        "PolywrightDeleteScript",
        data(json!({ "deleteScript": { "deletedId": "script:provider:acme" } })),
    );
    assert_eq!(
        write_provider(&client, &script(None), None, T).await,
        Err(rejected(
            "The acme script does not compile, so it was not installed: line 1: oops"
        ))
    );
    assert_eq!(
        write_provider(&client, &script(None), None, T).await,
        Err(rejected(
            "The acme script does not compile, so it was not installed: Leviath did not say why"
        ))
    );
    let removed = mock.requests("PolywrightDeleteScript");
    assert_eq!(removed.len(), 2);
    assert_eq!(
        removed[0].variables,
        json!({ "request": { "script": { "kind": "PROVIDER", "name": "acme" } } })
    );
    assert!(mock.requests("PolywrightUpdateConfig").is_empty());
}

#[tokio::test]
async fn a_sign_in_answers_where_to_go() {
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightSignIn",
        data(json!({ "signInProvider": { "authorizeUrl": "http://localhost:1455/auth" } })),
    );
    let how = ConnectHow::SignIn {
        provider: "codex".into(),
    };
    assert_eq!(
        write_provider(&client, &how, None, T).await,
        Ok(Written::SignIn {
            provider: "codex".into(),
            url: "http://localhost:1455/auth".into(),
        })
    );
    assert_eq!(
        mock.requests("PolywrightSignIn")[0].variables,
        json!({ "request": { "provider": "codex" } })
    );
}

#[tokio::test]
async fn every_write_reports_leviath_s_refusal() {
    let (mock, client) = mock().await;
    let key = key();
    let sign_in = ConnectHow::SignIn {
        provider: "codex".into(),
    };
    for how in [
        api_key("openai"),
        endpoint(false, &[]),
        script(None),
        sign_in,
    ] {
        let written = write_provider(&client, &how, Some(&key), T).await;
        assert!(
            matches!(written, Err(BackendError::Unavailable(_))),
            "{how:?}"
        );
    }
    // A script that compiles, whose gateway is refused.
    mock.on("PolywrightUpsertScript", upserted(Some(true), None))
        .on("PolywrightUpdateConfig", gql_error("BAD_USER_INPUT", "no"));
    assert_eq!(
        write_provider(&client, &script(None), None, T).await,
        Err(rejected("no (BAD_USER_INPUT)"))
    );
}

#[tokio::test]
async fn a_refresh_asks_for_one_provider_and_says_when_it_fails() {
    let (mock, client) = mock().await;
    assert_eq!(
        refresh(&client, "openai", T).await,
        Err(BackendError::Unavailable(
            "openai is connected, but Leviath could not list its models yet (the backend is \
             unavailable: no reply for PolywrightRefreshModels (INTERNAL))"
                .into()
        ))
    );
    mock.on(
        "PolywrightRefreshModels",
        data(json!({ "refreshModels": { "models": [] } })),
    );
    assert_eq!(refresh(&client, "openai", T).await, Ok(()));
    assert_eq!(
        mock.requests("PolywrightRefreshModels")[1].variables,
        json!({ "request": { "provider": "openai" } })
    );
}

// ─── sign-in ─────────────────────────────────────────────────────────────────

fn signed(enabled: bool, signed_in: bool) -> Reply {
    data(json!({ "provider": { "enabled": enabled, "signedIn": signed_in } }))
}

const POLL: Duration = Duration::from_millis(5);

#[tokio::test]
async fn a_sign_in_is_waited_for() {
    let (mock, client) = mock().await;
    mock.on("PolywrightProvider", signed(true, false))
        .on("PolywrightProvider", signed(true, true));
    assert!(wait_for_sign_in(&client, "codex", POLL, T, T).await);
    assert_eq!(mock.requests("PolywrightProvider").len(), 2);
    assert!(mock.requests("PolywrightUpdateConfig").is_empty());
}

#[tokio::test]
async fn a_provider_signed_in_but_off_is_turned_on() {
    let (mock, client) = mock().await;
    mock.on("PolywrightProvider", data(json!({ "provider": null })))
        .on("PolywrightProvider", signed(false, true))
        .on("PolywrightUpdateConfig", updated());
    assert!(wait_for_sign_in(&client, "codex", POLL, T, T).await);
    assert_eq!(
        update_requests(&mock),
        [json!({ "providers": [{ "provider": "codex", "isEnabled": true }] })]
    );
}

#[tokio::test]
async fn a_sign_in_that_fails_lapses_or_cannot_be_turned_on_comes_to_nothing() {
    let _t = polywright_testkit::tracing_guard();
    let (mock, client) = mock().await;
    // The question itself fails.
    assert!(!wait_for_sign_in(&client, "codex", POLL, T, T).await);
    // Signed in, but it will not turn on.
    mock.on("PolywrightProvider", signed(false, true));
    assert!(!wait_for_sign_in(&client, "codex", POLL, T, T).await);
    // Never signed in.
    let (mock, client) = self::mock().await;
    mock.on("PolywrightProvider", signed(true, false));
    let within = Duration::from_millis(40);
    assert!(!wait_for_sign_in(&client, "codex", POLL, within, T).await);
}

// ─── web tools ───────────────────────────────────────────────────────────────

/// `bundledTools` answering `tools`: (name, installed, current).
pub(crate) fn bundled(tools: &[(&str, bool, bool)]) -> Reply {
    let tools: Vec<Value> = tools
        .iter()
        .map(|(name, installed, current)| {
            json!({ "name": name, "isInstalled": installed, "isCurrent": current })
        })
        .collect();
    data(json!({ "bundledTools": tools }))
}

/// `installBundledTool` answering that the tool compiles, or not.
pub(crate) fn installed(compiles: Option<bool>, error: Option<&str>) -> Reply {
    data(json!({ "installBundledTool": {
        "script": { "name": "web_search", "compiles": compiles, "compileError": error },
        "outcome": "INSTALLED",
    } }))
}

#[tokio::test]
async fn web_tools_missing_or_out_of_date_are_planned() {
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightBundledTools",
        bundled(&[
            ("web_search", true, true),
            ("web_fetch", true, false),
            ("other", false, false),
        ]),
    )
    .on(
        "PolywrightBundledTools",
        bundled(&[("web_search", false, false), ("web_fetch", true, true)]),
    );
    assert_eq!(
        plan_web_tools(&client, T).await,
        Ok(vec!["web_fetch".to_string()])
    );
    assert_eq!(
        plan_web_tools(&client, T).await,
        Ok(vec!["web_search".to_string()])
    );
}

#[tokio::test]
async fn the_web_tools_are_ready_once_both_are_installed_in_any_version() {
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightBundledTools",
        bundled(&[("web_search", true, false), ("web_fetch", true, true)]),
    )
    .on(
        "PolywrightBundledTools",
        bundled(&[("web_search", true, true), ("web_fetch", false, false)]),
    );
    assert_eq!(web_tools_installed(&client, T).await, Ok(true));
    assert_eq!(web_tools_installed(&client, T).await, Ok(false));
    let (_mock, client) = self::mock().await;
    assert!(web_tools_installed(&client, T).await.is_err());
}

#[tokio::test]
async fn web_tools_this_leviath_does_not_ship_are_refused() {
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightBundledTools",
        bundled(&[("web_search", true, true)]),
    );
    assert_eq!(
        plan_web_tools(&client, T).await,
        Err(rejected(&format!("{NO_WEB_TOOLS} (it has no web_fetch)")))
    );
    let (_mock, client) = self::mock().await;
    assert!(plan_web_tools(&client, T).await.is_err());
}

#[tokio::test]
async fn planned_tools_are_installed_from_leviath_s_own_copy() {
    let (mock, client) = mock().await;
    mock.on("PolywrightInstallTool", installed(Some(true), None));
    let plan = vec!["web_search".to_string(), "web_fetch".to_string()];
    assert_eq!(install_tools(&client, &plan, T).await, Ok(()));
    let asked: Vec<Value> = mock
        .requests("PolywrightInstallTool")
        .into_iter()
        .map(|r| r.variables)
        .collect();
    assert_eq!(
        asked,
        [
            json!({ "request": { "name": "web_search" } }),
            json!({ "request": { "name": "web_fetch" } }),
        ]
    );
    let (mock, client) = self::mock().await;
    mock.on(
        "PolywrightInstallTool",
        installed(Some(false), Some("line 3")),
    )
    .on("PolywrightInstallTool", installed(None, None));
    assert_eq!(
        install_tools(&client, &plan, T).await,
        Err(rejected(
            "Leviath's web_search tool does not compile: line 3"
        ))
    );
    assert_eq!(
        install_tools(&client, &plan, T).await,
        Err(rejected(
            "Leviath's web_search tool does not compile: Leviath did not say why"
        ))
    );
    let (_mock, client) = self::mock().await;
    assert!(install_tools(&client, &plan, T).await.is_err());
}

#[tokio::test]
async fn a_brave_key_is_stored_as_the_secret_web_search_reads() {
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightUpdateConfig",
        data(json!({ "updateConfig": { "config": { "gateways": [] } } })),
    );
    let key = Secret::new("brave-1".into());
    assert_eq!(store_brave_key(&client, &key, T).await, Ok(()));
    assert_eq!(
        mock.requests("PolywrightUpdateConfig")[0].variables,
        json!({ "request": { "toolCredentials": [{ "name": "BRAVE_API_KEY", "value": "brave-1" }] } })
    );
}

// ─── validation ──────────────────────────────────────────────────────────────

#[tokio::test]
async fn a_valid_graph_has_no_issues_and_an_invalid_one_says_why() {
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightValidateSpawn",
        data(json!({ "validateSpawn": {
            "__typename": "SpawnSummaryOutput", "title": "t", "entryStage": "a",
            "workdir": "/p", "warnings": [],
        } })),
    )
    .on(
        "PolywrightValidateSpawn",
        data(
            json!({ "validateSpawn": { "__typename": "SpawnRejectedOutput", "issues": [
            { "path": "inputs.task", "code": "REQUIRED", "message": "missing", "hint": null },
            { "path": "inputs", "code": "REQUIRED", "message": "missing", "hint": null },
            { "path": "graph.stages[0].model", "code": "UNKNOWN", "message": "no such model",
              "hint": "configure a provider" },
            { "path": "", "code": "INVALID", "message": "no entry stage", "hint": null },
        ] } }),
        ),
    );
    let graph = json!({ "entry": "a", "inputs": [{ "name": "task" }, { "name": "project" }] });
    assert_eq!(validate(&client, graph.clone(), "/p", T).await, Ok(vec![]));
    // What Leviath finds wrong with the inputs is kept: the spawn carries
    // a text for each declared one, as a launch does.
    assert_eq!(
        validate(&client, graph.clone(), "/p", T).await,
        Ok(vec![
            "inputs.task: missing".to_string(),
            "inputs: missing".to_string(),
            "graph.stages[0].model: no such model (configure a provider)".to_string(),
            "no entry stage".to_string(),
        ])
    );
    assert_eq!(
        mock.requests("PolywrightValidateSpawn")[0].variables,
        json!({ "request": {
            "source": { "graph": graph },
            "inputs": [
                { "name": "project", "value": { "text": "the project input" } },
                { "name": "task", "value": { "text": "the task input" } },
            ],
            "workdir": "/p",
        } })
    );
    let (_mock, client) = self::mock().await;
    assert!(validate(&client, json!({}), "/p", T).await.is_err());
}

// ─── keys ────────────────────────────────────────────────────────────────────

#[test]
fn a_key_is_masked_out_of_every_kind_of_error() {
    let key = key();
    let said = "Leviath said sk-secret-123 is wrong";
    let masked = "Leviath said *** is wrong".to_string();
    let cases = [
        (
            BackendError::Unavailable(said.into()),
            BackendError::Unavailable(masked.clone()),
        ),
        (
            BackendError::Rejected(said.into()),
            BackendError::Rejected(masked.clone()),
        ),
        (
            BackendError::NotFound(said.into()),
            BackendError::NotFound(masked.clone()),
        ),
        (
            BackendError::Transport(said.into()),
            BackendError::Transport(masked.clone()),
        ),
        (
            BackendError::Blueprint(said.into()),
            BackendError::Blueprint(masked),
        ),
        (
            BackendError::Outdated {
                needs: "sign out of a provider".into(),
            },
            BackendError::Outdated {
                needs: "sign out of a provider".into(),
            },
        ),
    ];
    for (error, expected) in cases {
        assert_eq!(mask(error.clone(), None), error);
        assert_eq!(
            mask(error.clone(), Some(&Secret::new(String::new()))),
            error
        );
        assert_eq!(mask(error, Some(&key)), expected);
    }
}
