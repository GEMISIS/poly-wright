//! The model catalog and provider setup over GraphQL: reading what models
//! and providers Leviath has, connecting a provider, installing the web
//! tools, and checking a graph without running it.
//!
//! Every write goes through Leviath's own API, never its files, and
//! PolyWright keeps nothing it sends. A key travels only in a request's
//! variables: it is never logged, and an error that repeats it has it
//! masked ([`mask`]).
//!
//! What Leviath's API answers, read from its source:
//!
//! - `models` lists only the providers this machine has set up. The catalog
//!   is built from the provider registry, which registers a provider from its
//!   key (or its switch, a gateway, or a provider script) and nothing else, so
//!   an unconfigured provider's models are not listed there. Every model it
//!   lists therefore reads as configured, unless the config says its provider
//!   is turned off, and carries its price when Leviath's price file knows it:
//!   per million tokens, and per unit (image, second of video) for a media
//!   model billed that way.
//! - `catalog` lists every model this build of Leviath knows, on every
//!   provider it carries, set up or not. [`models`] adds the ones on
//!   providers this machine has not set up (`isConfigured: false`) as
//!   unconfigured, so a need only such a model meets becomes a real offer to
//!   connect its provider rather than "nothing known". Its rows carry their
//!   price too, so such an offer can be ranked.
//! - `mimeRows` lists Leviath's mime registry as each row resolves, with
//!   what it inherits filled in: the built-in rows, a provider script's and
//!   the operator's (`~/.leviath/mime_types.toml`), never a blueprint's.
//!   `upsertMimeRow` writes the operator's file and needs `--allow-admin`.
//! - The web tools are installed from Leviath's own copy
//!   (`installBundledTool`), and a Brave Search key is stored as the tool
//!   secret `web_search` reads (`updateConfig.toolCredentials`).

use std::collections::BTreeSet;
use std::time::Duration;

use leviath_core::mime::TokenRule;
use leviath_core::mime::registry::MimeRow;
use polywright_backend::{BackendError, McpServer, MimeRows, Providers};
use polywright_core::Secret;
use polywright_core::capability::{
    ConnectHow, ModelInfo, ModelPricing, ProviderAuth, ProviderInfo, UnitPrice,
};
use serde_json::{Map, Value, json};

use crate::catalog_ops::{
    AuthKind, BUNDLED_TOOLS, BundledToolsData, CATALOG, CONFIG, CatalogData, CatalogRow,
    ConfigData, ConfigShape, DELETE_SCRIPT, INSTALL_TOOL, InstallToolData, KIND_PROVIDER,
    MCP_SERVERS, MIME_ROWS, MODELS, McpServerRow, McpServersData, MimeRowShape, MimeRowsData,
    MimeTokensRow, ModelRow, ModelsData, PROVIDER, PricingRow, ProviderData, ProviderRow, REFRESH,
    SIGN_IN, SignInData, UPDATE_CONFIG, UPSERT_MIME_ROW, UPSERT_SCRIPT, UpsertData,
    UpsertMimeRowData, VALIDATE, ValidateData, ValidateOutcome,
};
use crate::gql::{Client, backend_error, decode};
use crate::ops::Issue;

/// The most pages of models read: past it, a server whose cursor never ends
/// cannot keep PolyWright reading.
pub const MAX_MODEL_PAGES: usize = 50;

/// The most pages of MCP servers read, for the same reason as
/// [`MAX_MODEL_PAGES`].
pub const MAX_MCP_PAGES: usize = 20;

/// The most pages of mime rows read, for the same reason as
/// [`MAX_MODEL_PAGES`].
pub const MAX_MIME_PAGES: usize = 20;

/// The tools setting up puts in Leviath's global tools directory
/// (`plan_web_tools`), for every agent.
pub const WEB_TOOL_NAMES: [&str; 2] = ["web_search", "web_fetch"];

/// The secret `web_search` reads its Brave Search key from.
pub const BRAVE_KEY_NAME: &str = "BRAVE_API_KEY";

/// What installing the web tools gets from a Leviath that does not ship one.
pub const NO_WEB_TOOLS: &str = "This Leviath does not ship the web tools PolyWright installs; update \
     Leviath, or skip web research";

/// Run `query` with `variables` on `client` and read its answer as `T`.
pub(crate) async fn ask<T: serde::de::DeserializeOwned>(
    client: &Client,
    query: &str,
    variables: Value,
    timeout: Duration,
) -> Result<T, BackendError> {
    client
        .request(query, variables, timeout)
        .await
        .and_then(decode)
        .map_err(backend_error)
}

/// The config's providers, gateways and routing.
pub(crate) async fn config(
    client: &Client,
    timeout: Duration,
) -> Result<ConfigShape, BackendError> {
    let data: ConfigData = ask(client, CONFIG, json!({}), timeout).await?;
    Ok(data.config)
}

/// Every model Leviath can route to, read page by page, then every model on
/// a provider this machine has not set up, from the catalog.
///
/// A routable model is configured unless the config names its provider and
/// has it turned off: `models` lists set-up providers only (see the module
/// docs), and a provider script or gateway is not in the config's provider
/// list. A catalog model is unconfigured, and one already listed is skipped.
/// A catalog that can't be read is only warned about: the routable models
/// still answer.
pub async fn models(client: &Client, timeout: Duration) -> Result<Vec<ModelInfo>, BackendError> {
    let mut models = routable(client, timeout).await?;
    match unconfigured(client, timeout).await {
        Ok(rows) => {
            for row in rows {
                let known = models.iter().any(|model| {
                    model.provider == row.provider_name && model.model == row.model_id
                });
                if !known {
                    models.push(catalog_info(row));
                }
            }
        }
        Err(error) => {
            tracing::warn!(%error, "could not read Leviath's model catalog");
        }
    }
    Ok(models)
}

/// The catalog's models on providers this machine has not set up, read page
/// by page.
async fn unconfigured(client: &Client, timeout: Duration) -> Result<Vec<CatalogRow>, BackendError> {
    let mut rows = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..MAX_MODEL_PAGES {
        let page: CatalogData = ask(client, CATALOG, json!({ "after": after }), timeout).await?;
        rows.extend(
            page.catalog
                .results
                .into_iter()
                .filter(|row| !row.is_configured),
        );
        after = page.catalog.cursor;
        if after.is_none() {
            break;
        }
    }
    Ok(rows)
}

/// A catalog row on a provider not set up, as a [`ModelInfo`].
fn catalog_info(row: CatalogRow) -> ModelInfo {
    ModelInfo {
        provider: row.provider_name,
        model: row.model_id,
        display_name: row.display_name,
        input_types: row.input_types,
        output_types: row.output_types,
        supports_tools: row.supports_tools,
        context_window: (row.max_context_tokens > 0).then_some(row.max_context_tokens),
        configured: false,
        pricing: row.pricing.map(pricing),
    }
}

/// A price as Leviath reads it, as a [`ModelPricing`].
fn pricing(row: PricingRow) -> ModelPricing {
    ModelPricing {
        input_per_mtok: row.input_per_mtok,
        output_per_mtok: row.output_per_mtok,
        unit: row.unit.map(|unit| UnitPrice {
            usd: unit.usd,
            unit: unit.unit,
            label: unit.label,
        }),
    }
}

/// Every model Leviath can route to, read page by page.
async fn routable(client: &Client, timeout: Duration) -> Result<Vec<ModelInfo>, BackendError> {
    let config = config(client, timeout).await?;
    let off: BTreeSet<String> = config
        .providers
        .into_iter()
        .filter(|provider| !provider.is_enabled)
        .map(|provider| provider.id)
        .collect();
    let mut models = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..MAX_MODEL_PAGES {
        let page: ModelsData = ask(client, MODELS, json!({ "after": after }), timeout).await?;
        models.extend(
            page.models
                .results
                .into_iter()
                .map(|row| model_info(row, &off)),
        );
        after = page.models.cursor;
        if after.is_none() {
            break;
        }
    }
    Ok(models)
}

/// Every MCP server in the config whose settings resolve, read page by
/// page. `mcpServers` reads the config alone and never connects to one.
pub async fn mcp_servers(
    client: &Client,
    timeout: Duration,
) -> Result<Vec<McpServer>, BackendError> {
    let mut servers = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..MAX_MCP_PAGES {
        let page: McpServersData =
            ask(client, MCP_SERVERS, json!({ "after": after }), timeout).await?;
        servers.extend(
            page.mcp_servers
                .results
                .into_iter()
                .filter(|row| row.config_error.is_none())
                .map(mcp_server),
        );
        after = page.mcp_servers.cursor;
        if after.is_none() {
            break;
        }
    }
    Ok(servers)
}

/// Leviath's mime registry, read page by page, each row as it resolves
/// there.
pub async fn mime_rows(client: &Client, timeout: Duration) -> Result<MimeRows, BackendError> {
    let mut rows = MimeRows::new();
    let mut after: Option<String> = None;
    for _ in 0..MAX_MIME_PAGES {
        let page: MimeRowsData = ask(client, MIME_ROWS, json!({ "after": after }), timeout).await?;
        rows.extend(page.mime_rows.results.into_iter().map(mime_row));
        after = page.mime_rows.cursor;
        if after.is_none() {
            break;
        }
    }
    Ok(rows)
}

/// Add Leviath's row for `mime_type`, or update it with what `row` sets,
/// and answer the row as it resolves afterwards. A check script is
/// Leviath's to name, so `row`'s is not sent.
pub async fn upsert_mime_row(
    admin: &Client,
    mime_type: &str,
    row: &MimeRow,
    timeout: Duration,
) -> Result<MimeRow, BackendError> {
    let request = json!({ "request": { "row": row_write(mime_type, row) } });
    let written: UpsertMimeRowData = ask(admin, UPSERT_MIME_ROW, request, timeout).await?;
    Ok(mime_row(written.upsert_mime_row.mime_row).1)
}

/// A registry row as Leviath resolves it, keyed by its type or pattern.
fn mime_row(shape: MimeRowShape) -> (String, MimeRow) {
    let row = MimeRow {
        family: shape.family,
        text: shape.is_text,
        tokens: shape.tokens.map(token_rule),
        extensions: Some(shape.extensions),
        magic: shape.magic,
        stand_in: shape.stand_in,
        check: None,
    };
    (shape.mime_type, row)
}

/// A row's token rate as Leviath reads it, as a [`TokenRule`].
fn token_rule(tokens: MimeTokensRow) -> TokenRule {
    match tokens {
        MimeTokensRow::PerByte { tokens_per_byte } => TokenRule::PerByte(tokens_per_byte),
        MimeTokensRow::PerPixel {
            pixels_per_token,
            max,
        } => TokenRule::PerPixel {
            divisor: pixels_per_token,
            max,
        },
        MimeTokensRow::PerSecond { tokens_per_second } => TokenRule::PerSecond(tokens_per_second),
        MimeTokensRow::PerPage { tokens_per_page } => TokenRule::PerPage(tokens_per_page),
        MimeTokensRow::Fixed { tokens } => TokenRule::Fixed(tokens),
    }
}

/// `row` for `mime_type` as `upsertMimeRow` takes it: only what it sets.
fn row_write(mime_type: &str, row: &MimeRow) -> Value {
    let mut write = Map::new();
    write.insert("mimeType".into(), json!(mime_type));
    let fields = [
        ("family", row.family.as_ref().map(|family| json!(family))),
        ("isText", row.text.map(|text| json!(text))),
        ("extensions", row.extensions.as_ref().map(|ext| json!(ext))),
        ("magic", row.magic.as_ref().map(|magic| json!(magic))),
        (
            "standIn",
            row.stand_in.as_ref().map(|stand_in| json!(stand_in)),
        ),
        ("tokens", row.tokens.map(tokens_write)),
    ];
    for (name, value) in fields {
        if let Some(value) = value {
            write.insert(name.into(), value);
        }
    }
    Value::Object(write)
}

/// A token rule as `upsertMimeRow`'s one-of input takes it.
fn tokens_write(rule: TokenRule) -> Value {
    match rule {
        TokenRule::PerByte(rate) => json!({ "perByte": rate }),
        TokenRule::PerPixel { divisor, max } => {
            json!({ "perPixel": { "pixelsPerToken": divisor, "max": max } })
        }
        TokenRule::PerSecond(rate) => json!({ "perSecond": rate }),
        TokenRule::PerPage(rate) => json!({ "perPage": rate }),
        TokenRule::Fixed(tokens) => json!({ "fixed": tokens }),
    }
}

/// A config row as an [`McpServer`].
fn mcp_server(row: McpServerRow) -> McpServer {
    McpServer {
        name: row.name,
        command: row.command,
        args: row.args,
        url: row.url,
    }
}

/// A routable model's row as a [`ModelInfo`].
fn model_info(row: ModelRow, off: &BTreeSet<String>) -> ModelInfo {
    ModelInfo {
        configured: !off.contains(&row.provider_name),
        pricing: row.pricing.map(pricing),
        provider: row.provider_name,
        model: row.model_id,
        display_name: row.display_name,
        input_types: row.input_types,
        output_types: row.output_types,
        supports_tools: row.supports_tools,
        context_window: (row.max_context_tokens > 0).then_some(row.max_context_tokens),
    }
}

/// Every provider in the config, then every gateway, and the provider
/// order: `routing.providerOrder`, or the default provider alone when the
/// order is empty.
pub async fn providers(client: &Client, timeout: Duration) -> Result<Providers, BackendError> {
    config(client, timeout).await.map(split)
}

/// The providers and the provider order of `config`, as
/// [`providers`] answers them.
pub(crate) fn split(config: ConfigShape) -> Providers {
    let mut providers: Vec<ProviderInfo> =
        config.providers.into_iter().map(provider_info).collect();
    providers.extend(config.gateways.into_iter().map(|gateway| ProviderInfo {
        id: gateway.name.clone(),
        name: gateway.name,
        auth: ProviderAuth::Other,
        configured: true,
    }));
    let routing = config.routing;
    let order = match routing.provider_order.is_empty() {
        false => routing.provider_order,
        true => Some(routing.default_provider)
            .filter(|provider| !provider.is_empty())
            .into_iter()
            .collect(),
    };
    (providers, order)
}

/// A config provider as a [`ProviderInfo`].
fn provider_info(row: ProviderRow) -> ProviderInfo {
    ProviderInfo {
        id: row.id,
        name: row.name,
        auth: match row.auth {
            AuthKind::ApiKey => ProviderAuth::ApiKey,
            AuthKind::SignIn => ProviderAuth::SignIn,
            AuthKind::None => ProviderAuth::None,
            AuthKind::Unknown => ProviderAuth::Other,
        },
        configured: row.is_enabled,
    }
}

/// Refuse `how` before anything is started when it takes a key and none was
/// given.
pub fn check_key(how: &ConnectHow, key: Option<&Secret>) -> Result<(), BackendError> {
    let (name, needs_key) = match how {
        ConnectHow::ApiKey { provider, .. } => (provider, true),
        ConnectHow::SignIn { .. } => return Ok(()),
        ConnectHow::Endpoint {
            name, needs_key, ..
        }
        | ConnectHow::Script {
            name, needs_key, ..
        } => (name, *needs_key),
    };
    match (needs_key, key) {
        (true, None) => Err(BackendError::Rejected(format!(
            "{name} needs an API key to connect"
        ))),
        _ => Ok(()),
    }
}

/// What writing a provider's setup came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Written {
    /// It is set up: refresh the catalog for this provider.
    Connected {
        /// The provider to refresh.
        provider: String,
    },
    /// A sign-in has started: the person finishes it at `url`.
    SignIn {
        /// The provider.
        provider: String,
        /// Where they go.
        url: String,
    },
}

/// Write `how` into Leviath's config through `admin`, a `--allow-admin`
/// server: a provider's key, an OpenAI-compatible gateway, a provider script
/// and its gateway, or the start of a browser sign-in. [`check_key`] has
/// already passed.
pub async fn write_provider(
    admin: &Client,
    how: &ConnectHow,
    key: Option<&Secret>,
    timeout: Duration,
) -> Result<Written, BackendError> {
    let key = key.map(Secret::expose);
    let provider = match how {
        ConnectHow::ApiKey { provider, .. } => {
            let write = json!({ "provider": provider, "key": key });
            update_config(admin, json!({ "providers": [write] }), timeout).await?;
            provider
        }
        ConnectHow::SignIn { provider } => {
            let request = json!({ "request": { "provider": provider } });
            let started: SignInData = ask(admin, SIGN_IN, request, timeout).await?;
            return Ok(Written::SignIn {
                provider: provider.clone(),
                url: started.sign_in_provider.authorize_url,
            });
        }
        ConnectHow::Endpoint {
            name,
            base_url,
            models,
            ..
        } => {
            let gateway = gateway(name, "OPENAI_COMPATIBLE", Some(base_url), None, key, models);
            update_config(admin, json!({ "upsertGateways": [gateway] }), timeout).await?;
            name
        }
        ConnectHow::Script {
            name,
            source,
            base_url,
            models,
            ..
        } => {
            write_script(admin, KIND_PROVIDER, name, source, timeout).await?;
            let gateway = gateway(name, "SCRIPT", base_url.as_deref(), Some(name), key, models);
            update_config(admin, json!({ "upsertGateways": [gateway] }), timeout).await?;
            name
        }
    };
    Ok(Written::Connected {
        provider: provider.clone(),
    })
}

/// A `GatewayWrite`, leaving out what is not set: Leviath keeps an existing
/// entry's fields that a write does not name.
fn gateway(
    name: &str,
    kind: &str,
    base_url: Option<&str>,
    script: Option<&str>,
    key: Option<&str>,
    models: &[String],
) -> Value {
    let mut gateway = Map::new();
    gateway.insert("name".into(), json!(name));
    gateway.insert("kind".into(), json!(kind));
    for (field, value) in [("baseUrl", base_url), ("script", script), ("apiKey", key)] {
        if let Some(value) = value {
            gateway.insert(field.into(), json!(value));
        }
    }
    if !models.is_empty() {
        gateway.insert("models".into(), json!(models));
    }
    Value::Object(gateway)
}

/// `updateConfig` with `request`.
pub(crate) async fn update_config(
    admin: &Client,
    request: Value,
    timeout: Duration,
) -> Result<(), BackendError> {
    let answer: Value = ask(admin, UPDATE_CONFIG, json!({ "request": request }), timeout).await?;
    drop(answer);
    Ok(())
}

/// Write a global script of `kind` called `name`. One that does not compile
/// is taken back out (Leviath keeps it, as an editor's work in progress) and
/// refused with the compiler's words.
async fn write_script(
    admin: &Client,
    kind: &str,
    name: &str,
    content: &str,
    timeout: Duration,
) -> Result<(), BackendError> {
    let script = json!({ "kind": kind, "name": name });
    let request = json!({ "request": { "script": script, "content": content } });
    let written: UpsertData = ask(admin, UPSERT_SCRIPT, request, timeout).await?;
    let written = written.upsert_script.script;
    if written.compiles == Some(true) {
        return Ok(());
    }
    let removal = json!({ "request": { "script": script } });
    if let Err(error) = admin.request(DELETE_SCRIPT, removal, timeout).await {
        tracing::warn!(%error, "could not remove a script that does not compile");
    }
    let why = written
        .compile_error
        .unwrap_or_else(|| "Leviath did not say why".to_string());
    Err(BackendError::Rejected(format!(
        "The {name} script does not compile, so it was not installed: {why}"
    )))
}

/// Ask the providers behind `client` for `provider`'s models again.
pub async fn refresh(
    client: &Client,
    provider: &str,
    timeout: Duration,
) -> Result<(), BackendError> {
    let request = json!({ "request": { "provider": provider } });
    let refreshed: Result<Value, BackendError> = ask(client, REFRESH, request, timeout).await;
    refreshed.map(drop).map_err(|error| {
        BackendError::Unavailable(format!(
            "{provider} is connected, but Leviath could not list its models yet ({error})"
        ))
    })
}

/// Wait, polling every `poll` for at most `within`, until `provider` is
/// signed in, then turn it on if it is off. Whether it got there.
pub async fn wait_for_sign_in(
    admin: &Client,
    provider: &str,
    poll: Duration,
    within: Duration,
    timeout: Duration,
) -> bool {
    let waiting = async {
        loop {
            let state: Result<ProviderData, BackendError> =
                ask(admin, PROVIDER, json!({ "name": provider }), timeout).await;
            match state.map(|data| data.provider) {
                Ok(Some(state)) if state.signed_in => return Ok(state.enabled),
                Ok(_) => tokio::time::sleep(poll).await,
                Err(error) => return Err(error),
            }
        }
    };
    let enabled = match tokio::time::timeout(within, waiting).await {
        Ok(Ok(enabled)) => enabled,
        Ok(Err(error)) => {
            tracing::warn!(%error, "stopped waiting for a sign-in");
            return false;
        }
        Err(_) => return false,
    };
    if enabled {
        return true;
    }
    let write = json!({ "provider": provider, "isEnabled": true });
    match update_config(admin, json!({ "providers": [write] }), timeout).await {
        Ok(()) => true,
        Err(error) => {
            tracing::warn!(%error, "signed in, but could not turn the provider on");
            false
        }
    }
}

/// The web tools to install: each of [`WEB_TOOL_NAMES`] not yet installed for
/// every agent as this build of Leviath ships it. Refused, before anything is
/// written, when this build ships one of them under no such name.
pub async fn plan_web_tools(
    client: &Client,
    timeout: Duration,
) -> Result<Vec<String>, BackendError> {
    let found: BundledToolsData = ask(client, BUNDLED_TOOLS, json!({}), timeout).await?;
    let mut plan = Vec::new();
    for name in WEB_TOOL_NAMES {
        let tool = found
            .bundled_tools
            .iter()
            .find(|tool| tool.name == name)
            .ok_or_else(|| BackendError::Rejected(format!("{NO_WEB_TOOLS} (it has no {name})")))?;
        if !(tool.is_installed && tool.is_current) {
            plan.push(name.to_string());
        }
    }
    Ok(plan)
}

/// Whether every one of [`WEB_TOOL_NAMES`] is installed for every agent,
/// in whatever version: what a graph naming them needs to start.
pub async fn web_tools_installed(client: &Client, timeout: Duration) -> Result<bool, BackendError> {
    let found: BundledToolsData = ask(client, BUNDLED_TOOLS, json!({}), timeout).await?;
    let installed = |name: &str| {
        found
            .bundled_tools
            .iter()
            .any(|tool| tool.name == name && tool.is_installed)
    };
    Ok(WEB_TOOL_NAMES.iter().all(|name| installed(name)))
}

/// Install `plan`'s tools for every agent through `admin`, each from
/// Leviath's own copy. One that does not compile is refused with the
/// compiler's words.
pub async fn install_tools(
    admin: &Client,
    plan: &[String],
    timeout: Duration,
) -> Result<(), BackendError> {
    for name in plan {
        let request = json!({ "request": { "name": name } });
        let installed: InstallToolData = ask(admin, INSTALL_TOOL, request, timeout).await?;
        let script = installed.install_bundled_tool.script;
        if script.compiles != Some(true) {
            let why = script
                .compile_error
                .unwrap_or_else(|| "Leviath did not say why".to_string());
            return Err(BackendError::Rejected(format!(
                "Leviath's {name} tool does not compile: {why}"
            )));
        }
    }
    Ok(())
}

/// Store `key` as the Brave Search key `web_search` reads, through `admin`.
pub async fn store_brave_key(
    admin: &Client,
    key: &Secret,
    timeout: Duration,
) -> Result<(), BackendError> {
    let credential = json!({ "name": BRAVE_KEY_NAME, "value": key.expose() });
    update_config(admin, json!({ "toolCredentials": [credential] }), timeout).await
}

/// What a spawn of `graph`, working in `workdir`, would be refused for, in
/// plain words. The spawn carries a text for every input the graph
/// declares, as a launch fills them (every input PolyWright sends is
/// text), so what Leviath finds wrong with the inputs (one bound to no
/// region, one of a type no launch fills) is found here, as the offline
/// check finds it.
pub async fn validate(
    client: &Client,
    graph: Value,
    workdir: &str,
    timeout: Duration,
) -> Result<Vec<String>, BackendError> {
    let inputs: Vec<Value> = polywright_core::graph_inputs::names(&graph)
        .iter()
        .map(|name| json!({ "name": name, "value": { "text": format!("the {name} input") } }))
        .collect();
    let request = json!({
        "request": { "source": { "graph": graph }, "inputs": inputs, "workdir": workdir }
    });
    let answer: ValidateData = ask(client, VALIDATE, request, timeout).await?;
    Ok(match answer.validate_spawn {
        ValidateOutcome::SpawnSummaryOutput {} => Vec::new(),
        ValidateOutcome::SpawnRejectedOutput { issues } => {
            issues.iter().map(Issue::describe).collect()
        }
    })
}

/// `error` with every copy of `key` in its words replaced by `***`.
pub fn mask(error: BackendError, key: Option<&Secret>) -> BackendError {
    let Some(key) = key.map(Secret::expose).filter(|key| !key.is_empty()) else {
        return error;
    };
    let hide = |text: String| text.replace(key, "***");
    match error {
        BackendError::Unavailable(text) => BackendError::Unavailable(hide(text)),
        BackendError::Rejected(text) => BackendError::Rejected(hide(text)),
        BackendError::NotFound(text) => BackendError::NotFound(hide(text)),
        BackendError::Transport(text) => BackendError::Transport(hide(text)),
        BackendError::Blueprint(text) => BackendError::Blueprint(hide(text)),
        outdated @ BackendError::Outdated { .. } => outdated,
    }
}

#[cfg(test)]
#[path = "catalog_tests.rs"]
pub(crate) mod tests;
