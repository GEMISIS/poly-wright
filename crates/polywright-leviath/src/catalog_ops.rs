//! The GraphQL documents of the model catalog and provider setup, and the
//! shapes of their answers.
//!
//! Hand-written and kept to the fields PolyWright reads, like
//! [`crate::ops`], and validated against Leviath's committed SDL the same way.
//! [`UPDATE_CONFIG`], [`UPSERT_SCRIPT`], [`DELETE_SCRIPT`], [`SIGN_IN`] and
//! [`UPSERT_MIME_ROW`] need `--allow-admin`, so they go to an [`crate::admin::AdminSession`]
//! (and so does [`PROVIDER`] while a sign-in that session started is
//! waiting); the rest go to a window's own sidecar.

use serde::Deserialize;

use crate::ops::Issue;

/// One page of the models Leviath can route to now, with their prices.
pub const MODELS: &str = "query PolywrightModels($after: Cursor) {
  models(first: 200, after: $after) {
    cursor
    results {
      modelId providerName displayName supportsTools maxContextTokens inputTypes outputTypes
      pricing { inputPerMtok outputPerMtok unit { usd unit label } }
    }
  }
}";

/// One page of the models this build of Leviath knows on providers this
/// machine has not set up: what connecting a provider would bring.
pub const CATALOG: &str = "query PolywrightCatalog($after: Cursor) {
  catalog(first: 200, after: $after, filter: { isConfigured: { eq: false } }) {
    cursor
    results {
      modelId providerName displayName supportsTools maxContextTokens inputTypes outputTypes isConfigured auth
      pricing { inputPerMtok outputPerMtok unit { usd unit label } }
    }
  }
}";

/// The providers and gateways in the config, and how a bare model name is
/// routed.
pub const CONFIG: &str = "query PolywrightConfig {
  config {
    routing { defaultProvider providerOrder }
    providers { id name auth isEnabled }
    gateways { name }
  }
}";

/// Change the config: a provider's key or switch, or a gateway.
pub const UPDATE_CONFIG: &str = "mutation PolywrightUpdateConfig($request: UpdateConfigRequest!) {
  updateConfig(request: $request) { config { gateways { name } } }
}";

/// Write a Rhai script, and say whether it compiles.
pub const UPSERT_SCRIPT: &str = "mutation PolywrightUpsertScript($request: UpsertScriptRequest!) {
  upsertScript(request: $request) { script { name compiles compileError } }
}";

/// Remove a Rhai script.
pub const DELETE_SCRIPT: &str = "mutation PolywrightDeleteScript($request: DeleteScriptRequest!) {
  deleteScript(request: $request) { deletedId }
}";

/// Ask the providers for their models again.
pub const REFRESH: &str = "mutation PolywrightRefreshModels($request: RefreshModelsRequest!) {
  refreshModels(request: $request) { models { id } }
}";

/// Start a browser sign-in to a subscription provider.
pub const SIGN_IN: &str = "mutation PolywrightSignIn($request: SignInProviderRequest!) {
  signInProvider(request: $request) { authorizeUrl }
}";

/// Whether a browser sign-in provider is signed in, and turned on.
pub const PROVIDER: &str = "query PolywrightProvider($name: String!) {
  provider(name: $name) { enabled signedIn }
}";

/// Check a spawn request without starting it.
pub const VALIDATE: &str = "mutation PolywrightValidateSpawn($request: SpawnRunRequest!) {
  validateSpawn(request: $request) {
    __typename
    ... on SpawnSummaryOutput { title entryStage workdir warnings { path message } }
    ... on SpawnRejectedOutput { issues { path code message hint } }
  }
}";

/// The tools Leviath's bundled agents ship, and whether each is installed
/// for every agent as this build has it.
pub const BUNDLED_TOOLS: &str = "query PolywrightBundledTools {
  bundledTools { name isInstalled isCurrent }
}";

/// Install one of those tools for every agent, from this build's own copy.
pub const INSTALL_TOOL: &str =
    "mutation PolywrightInstallTool($request: InstallBundledToolRequest!) {
  installBundledTool(request: $request) { script { name compiles compileError } outcome }
}";

/// One page of the MCP servers in the config.
pub const MCP_SERVERS: &str = "query PolywrightMcpServers($after: Cursor) {
  mcpServers(first: 50, after: $after) {
    cursor
    results { name command args url configError }
  }
}";

/// One page of Leviath's mime registry: its built-in rows and the
/// operator's, before any blueprint's own, each as it resolves.
pub const MIME_ROWS: &str = "query PolywrightMimeRows($after: Cursor) {
  mimeRows(first: 200, after: $after) {
    cursor
    results {
      mimeType family isText extensions magic standIn
      tokens {
        __typename
        ... on PerByteOutput { tokensPerByte }
        ... on PerPixelOutput { pixelsPerToken max }
        ... on PerSecondOutput { tokensPerSecond }
        ... on PerPageOutput { tokensPerPage }
        ... on FixedOutput { tokens }
      }
    }
  }
}";

/// Add or update one row of Leviath's mime registry, and read it back as it
/// now resolves.
pub const UPSERT_MIME_ROW: &str =
    "mutation PolywrightUpsertMimeRow($request: UpsertMimeRowRequest!) {
  upsertMimeRow(request: $request) {
    mimeRow {
      mimeType family isText extensions magic standIn
      tokens {
        __typename
        ... on PerByteOutput { tokensPerByte }
        ... on PerPixelOutput { pixelsPerToken max }
        ... on PerSecondOutput { tokensPerSecond }
        ... on PerPageOutput { tokensPerPage }
        ... on FixedOutput { tokens }
      }
    }
  }
}";

/// The script kind of a model provider.
pub const KIND_PROVIDER: &str = "PROVIDER";

/// How a mime row's tokens are counted, as [`MIME_ROWS`] reads it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "__typename")]
pub enum MimeTokensRow {
    /// Tokens per byte.
    #[serde(rename = "PerByteOutput", rename_all = "camelCase")]
    PerByte {
        /// The rate.
        tokens_per_byte: f64,
    },
    /// From the picture's area, capped.
    #[serde(rename = "PerPixelOutput", rename_all = "camelCase")]
    PerPixel {
        /// Pixels one token buys.
        pixels_per_token: u32,
        /// The most one part costs.
        max: usize,
    },
    /// Tokens per second.
    #[serde(rename = "PerSecondOutput", rename_all = "camelCase")]
    PerSecond {
        /// The rate.
        tokens_per_second: u32,
    },
    /// Tokens per page.
    #[serde(rename = "PerPageOutput", rename_all = "camelCase")]
    PerPage {
        /// The rate.
        tokens_per_page: usize,
    },
    /// A flat charge.
    #[serde(rename = "FixedOutput")]
    Fixed {
        /// What one part costs.
        tokens: usize,
    },
}

/// One row of Leviath's mime registry, as [`MIME_ROWS`] reads it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MimeRowShape {
    /// The type or pattern it covers.
    pub mime_type: String,
    /// The family it resolves to.
    #[serde(default)]
    pub family: Option<String>,
    /// Whether its bytes are text.
    #[serde(default)]
    pub is_text: Option<bool>,
    /// The extensions it is known by.
    #[serde(default)]
    pub extensions: Vec<String>,
    /// The hex prefix of its bytes, its own row's.
    #[serde(default)]
    pub magic: Option<String>,
    /// What stands in for it where it can't go.
    #[serde(default)]
    pub stand_in: Option<String>,
    /// How its tokens are counted.
    #[serde(default)]
    pub tokens: Option<MimeTokensRow>,
}

/// One page of the mime registry.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct MimeRowPage {
    /// Where the next page starts; `None` on the last.
    pub cursor: Option<String>,
    /// The rows.
    pub results: Vec<MimeRowShape>,
}

/// `{ mimeRows }` from [`MIME_ROWS`].
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MimeRowsData {
    /// The page.
    pub mime_rows: MimeRowPage,
}

/// The row [`UPSERT_MIME_ROW`] wrote, read back.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpsertedMimeRow {
    /// The row.
    pub mime_row: MimeRowShape,
}

/// `{ upsertMimeRow }` from [`UPSERT_MIME_ROW`].
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpsertMimeRowData {
    /// What was written.
    pub upsert_mime_row: UpsertedMimeRow,
}

/// One model, as [`MODELS`] reads it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelRow {
    /// The model id, as its provider names it.
    pub model_id: String,
    /// The provider's registry name.
    pub provider_name: String,
    /// The name to show.
    pub display_name: Option<String>,
    /// Whether it takes tools.
    pub supports_tools: bool,
    /// Its context window in tokens; zero when Leviath does not know.
    #[serde(default)]
    pub max_context_tokens: u32,
    /// The mime patterns it takes.
    pub input_types: Vec<String>,
    /// The mime patterns it produces.
    pub output_types: Vec<String>,
    /// What it costs, when Leviath's price file knows.
    #[serde(default)]
    pub pricing: Option<PricingRow>,
}

/// A model's price, as Leviath's exact decimals: per million tokens, and
/// per unit for a media model.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PricingRow {
    /// Input tokens, per million.
    pub input_per_mtok: String,
    /// Output tokens, per million.
    pub output_per_mtok: String,
    /// Its price per unit of media, for a model billed that way.
    #[serde(default)]
    pub unit: Option<UnitPriceRow>,
}

/// A media model's price for one unit.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct UnitPriceRow {
    /// USD for one unit.
    pub usd: String,
    /// What is counted, such as `IMAGE`.
    pub unit: String,
    /// The short label a price shows after the amount, such as `img`.
    pub label: String,
}

/// One model of the catalog, as [`CATALOG`] reads it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogRow {
    /// The model id, as its provider names it.
    pub model_id: String,
    /// The provider's registry name.
    pub provider_name: String,
    /// The name to show.
    pub display_name: Option<String>,
    /// Whether it takes tools.
    pub supports_tools: bool,
    /// Its context window in tokens; zero when Leviath does not know.
    #[serde(default)]
    pub max_context_tokens: u32,
    /// The mime patterns it takes.
    pub input_types: Vec<String>,
    /// The mime patterns it produces.
    pub output_types: Vec<String>,
    /// Whether this machine has its provider set up.
    pub is_configured: bool,
    /// What connecting its provider takes.
    pub auth: AuthKind,
    /// What it costs, where Leviath prices it.
    #[serde(default)]
    pub pricing: Option<PricingRow>,
}

/// One page of the catalog.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CatalogPage {
    /// Where the next page starts; `None` on the last.
    pub cursor: Option<String>,
    /// The models.
    pub results: Vec<CatalogRow>,
}

/// `{ catalog }` from [`CATALOG`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CatalogData {
    /// The page.
    pub catalog: CatalogPage,
}

/// One page of models.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ModelPage {
    /// Where the next page starts; `None` on the last.
    pub cursor: Option<String>,
    /// The models.
    pub results: Vec<ModelRow>,
}

/// `{ models }` from [`MODELS`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ModelsData {
    /// The page.
    pub models: ModelPage,
}

/// One MCP server, as [`MCP_SERVERS`] reads it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerRow {
    /// Its name.
    pub name: String,
    /// The program a stdio server runs.
    pub command: Option<String>,
    /// The program's arguments.
    #[serde(default)]
    pub args: Vec<String>,
    /// Where an HTTP server is.
    pub url: Option<String>,
    /// Why its settings do not resolve, when they do not.
    pub config_error: Option<String>,
}

/// One page of MCP servers.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct McpServerPage {
    /// Where the next page starts; `None` on the last.
    pub cursor: Option<String>,
    /// The servers.
    pub results: Vec<McpServerRow>,
}

/// `{ mcpServers }` from [`MCP_SERVERS`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServersData {
    /// The page.
    pub mcp_servers: McpServerPage,
}

/// How a bare model name is routed.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Routing {
    /// The provider that decides when the order says nothing.
    pub default_provider: String,
    /// The providers allowed to serve a bare name, best first.
    pub provider_order: Vec<String>,
}

/// How a provider proves who the user is, in Leviath's words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AuthKind {
    /// A key in the config.
    ApiKey,
    /// A browser sign-in.
    SignIn,
    /// Neither.
    None,
    /// A way this build has no name for.
    #[serde(other)]
    Unknown,
}

/// One provider in the config.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderRow {
    /// Its id, which a config write names.
    pub id: String,
    /// The name to show.
    pub name: String,
    /// How it proves who the user is.
    pub auth: AuthKind,
    /// Whether a run may route to it.
    pub is_enabled: bool,
}

/// A custom gateway, by name.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct GatewayRow {
    /// Its name, which stages route to.
    pub name: String,
}

/// `config` in [`CONFIG`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ConfigShape {
    /// The routing.
    pub routing: Routing,
    /// Every provider this build knows.
    pub providers: Vec<ProviderRow>,
    /// The custom gateways.
    pub gateways: Vec<GatewayRow>,
}

/// `{ config }` from [`CONFIG`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ConfigData {
    /// The config.
    pub config: ConfigShape,
}

/// A script as a write left it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WrittenScript {
    /// Its name.
    pub name: String,
    /// Whether it compiles.
    pub compiles: Option<bool>,
    /// Why not, when it does not.
    pub compile_error: Option<String>,
}

/// `upsertScript` in [`UPSERT_SCRIPT`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Upserted {
    /// The script.
    pub script: WrittenScript,
}

/// `{ upsertScript }`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpsertData {
    /// The answer.
    pub upsert_script: Upserted,
}

/// `signInProvider` in [`SIGN_IN`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignInStarted {
    /// Where the person goes to sign in.
    pub authorize_url: String,
}

/// `{ signInProvider }`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignInData {
    /// The answer.
    pub sign_in_provider: SignInStarted,
}

/// A sign-in provider's state, from [`PROVIDER`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignInState {
    /// Whether the config has it turned on.
    pub enabled: bool,
    /// Whether a sign-in is stored.
    pub signed_in: bool,
}

/// `{ provider }` from [`PROVIDER`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ProviderData {
    /// The provider; `None` for one that is not signed in to by browser.
    pub provider: Option<SignInState>,
}

/// What `validateSpawn` answered.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "__typename")]
pub enum ValidateOutcome {
    /// The request would start a run.
    SpawnSummaryOutput {},
    /// It would be refused.
    SpawnRejectedOutput {
        /// Why.
        issues: Vec<Issue>,
    },
}

/// `{ validateSpawn }`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidateData {
    /// The answer.
    pub validate_spawn: ValidateOutcome,
}

/// A tool the bundled agents ship, as [`BUNDLED_TOOLS`] reads it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BundledTool {
    /// Its name.
    pub name: String,
    /// Whether a global tool by that name is on the machine.
    pub is_installed: bool,
    /// Whether that copy is this build's, byte for byte.
    pub is_current: bool,
}

/// `{ bundledTools }` from [`BUNDLED_TOOLS`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BundledToolsData {
    /// The tools.
    pub bundled_tools: Vec<BundledTool>,
}

/// What [`INSTALL_TOOL`] answered.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallToolData {
    /// The answer.
    pub install_bundled_tool: InstalledTool,
}

/// The global tool as an install left it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct InstalledTool {
    /// The script written.
    pub script: WrittenScript,
}
