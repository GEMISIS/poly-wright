//! Checking a launch the way Leviath checks a spawn, with no daemon.
//!
//! Leviath's resolver ([`leviath_runtime::resolve`]) is the one place a
//! request meets the machine: it checks the inputs against the graph's
//! declarations, each stage's tools against what the machine offers, the
//! seeds, the launch policy and the regions, and refuses a spawn with every
//! problem at once. It asks the machine everything through
//! [`ResolveEnv`], so it runs in process on an [`OfflineEnv`]: a machine
//! with Leviath's built-in tools, PolyWright's own MCP servers (their tools
//! as the servers describe them) and one stand-in model. A launch refused
//! here is one Leviath would refuse, for the same reasons, in its words.
//!
//! The request is built from `spawn_request`'s own rules
//! ([`offline_request`]), so the offline check and the daemon path never
//! disagree on what a task sends.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use leviath_core::JsonDoc;
use leviath_core::mime::MimeRegistry;
use leviath_runtime::BasicToolService;
use leviath_runtime::bind::host;
use leviath_runtime::resolve::check;
use leviath_runtime::spec::env::{
    CodeFiles, CodeUse, CompactionPlan, LoadedBlueprint, ModelPlan, ResolveEnv, SeedCx,
    SpawnLimits, StageTools,
};
use leviath_runtime::spec::graph::{CodeRef, DependencyDef, MimeRows, RunGraph, Seed, StageDef};
use leviath_runtime::spec::inputs::{PathKind, RawInput};
use leviath_runtime::spec::issues::{IssueCode, SpawnIssue, SpawnIssues, SpecPath};
use leviath_runtime::spec::launch::Unattended;
use leviath_runtime::spec::names::{
    BlueprintName, BlueprintRef, Digest, IdempotencyKey, McpServerName, MimePattern, ModelId,
    ModelRef, ProviderName, RegionName, RunId, ToolName, WorkdirPath, mint_run_id,
};
use leviath_runtime::spec::request::{Attachment, Bytes, SpawnRequest, SpawnSource};
use leviath_runtime::spec::run_spec::{ChosenModel, SeededContent, ToolDef, ToolSource};
use polywright_backend::{AttachmentContent, ShippedBlueprint, TaskRequest, VERSION};
use serde_json::Value;

use crate::inputs::spawn_request;

/// The stand-in provider and model every stage resolves to offline. What a
/// stage names is not checked here: the user's providers are the daemon's
/// to know, and the capability check holds a design to them before it is
/// saved.
const OFFLINE_MODEL: &str = "offline";

/// The stand-in model's context window, in tokens: wide enough that no
/// region budget of a shipped graph runs short of room.
const OFFLINE_WINDOW: u32 = 200_000;

/// The most the stand-in model writes in one reply, in tokens.
const OFFLINE_REPLY: u32 = 32_768;

/// The child-run depth a checked run gets when it does not say.
const DEFAULT_MAX_DEPTH: u8 = 3;

/// A machine Leviath's resolver can ask about: a workdir, the built-in
/// tools, the tools installed for every agent, and the MCP servers
/// PolyWright itself serves a run with.
pub struct OfflineEnv {
    workdir: PathBuf,
    installed: Vec<ToolDef>,
    mcp: BTreeMap<McpServerName, Vec<ToolDef>>,
    blueprints: BTreeMap<String, LoadedBlueprint>,
}

impl OfflineEnv {
    /// A machine whose runs work in `workdir`, with Leviath's built-in
    /// tools alone and no blueprint installed.
    pub fn new(workdir: impl Into<PathBuf>) -> Self {
        Self {
            workdir: workdir.into(),
            installed: Vec::new(),
            mcp: BTreeMap::new(),
            blueprints: BTreeMap::new(),
        }
    }

    /// This machine with the tools `names` installed for every agent, as
    /// setting up installs Leviath's web tools ([`crate::WEB_TOOL_NAMES`]):
    /// each a tool a stage may name, taking any arguments. A name Leviath
    /// refuses is refused.
    pub fn with_installed_tools(mut self, names: &[&str]) -> Result<Self, String> {
        for name in names {
            self.installed.push(ToolDef {
                name: ToolName::new(*name).map_err(|error| error.to_string())?,
                description: format!("The {name} tool, installed for every agent."),
                schema: JsonDoc::new(serde_json::json!({ "type": "object" })),
                source: ToolSource::Builtin,
            });
        }
        Ok(self)
    }

    /// This machine with the MCP server `server`, offering `specs`: its
    /// tools as its `tools/list` describes them (`name`, `description`,
    /// `inputSchema`). A graph that lists the server gets them, each under
    /// `server__tool`. A spec no provider could offer (a name Leviath
    /// refuses) is left out, as Leviath's own catalog leaves it out.
    pub fn with_mcp_server(mut self, server: &str, specs: &[Value]) -> Result<Self, String> {
        let name = McpServerName::new(server).map_err(|error| error.to_string())?;
        let tools = specs
            .iter()
            .filter_map(|spec| mcp_tool(&name, spec))
            .collect();
        self.mcp.insert(name, tools);
        Ok(self)
    }

    /// This machine with `shipped` installed under its name, at its
    /// digest, so a graph that names it resolves: a fan-out stage whose
    /// worker is that blueprint, or a start by name. A name, a digest or a
    /// graph Leviath does not read is refused.
    pub fn with_blueprint(mut self, shipped: &ShippedBlueprint) -> Result<Self, String> {
        let name = BlueprintName::new(&shipped.name).map_err(|error| error.to_string())?;
        let digest = Digest::new(&shipped.digest).map_err(|error| error.to_string())?;
        let graph: RunGraph = serde_json::from_value(shipped.graph.clone())
            .map_err(|error| format!("Leviath does not read {name}'s graph: {error}"))?;
        let loaded = LoadedBlueprint {
            graph,
            reference: BlueprintRef {
                name,
                digest: Some(digest),
            },
            version: VERSION.to_string(),
            base_dir: self.workdir.clone(),
        };
        self.blueprints.insert(shipped.name.clone(), loaded);
        Ok(self)
    }
}

/// `spec`, an MCP server's description of one tool, as Leviath offers it
/// to a model under `server`'s prefix.
fn mcp_tool(server: &McpServerName, spec: &Value) -> Option<ToolDef> {
    let tool = spec.get("name")?.as_str()?;
    let name = ToolName::new(format!("{server}__{tool}")).ok()?;
    Some(ToolDef {
        name,
        description: spec["description"].as_str().unwrap_or_default().to_string(),
        schema: JsonDoc::new(spec["inputSchema"].clone()),
        source: ToolSource::Mcp {
            server: server.clone(),
            tool: tool.to_string(),
        },
    })
}

#[async_trait]
impl ResolveEnv for OfflineEnv {
    /// The blueprint this machine was given under the name
    /// ([`OfflineEnv::with_blueprint`]), at the revision asked for when
    /// one is: a name it was not given, or another revision, is refused
    /// as Leviath refuses a blueprint that is not installed.
    async fn blueprint(&self, reference: &BlueprintRef) -> Result<LoadedBlueprint, SpawnIssue> {
        let refused = |why: String| SpawnIssue::new(SpecPath::root(), IssueCode::Unresolvable, why);
        let Some(loaded) = self.blueprints.get(reference.name.as_str()) else {
            return Err(refused(format!(
                "no blueprint '{}' is installed here: an offline check has only the blueprints \
                 it was given",
                reference.name
            )));
        };
        match &reference.digest {
            Some(digest) if loaded.reference.digest.as_ref() != Some(digest) => {
                Err(refused(format!(
                    "blueprint '{}' is installed here at another revision than {digest}",
                    reference.name
                )))
            }
            _ => Ok(loaded.clone()),
        }
    }

    fn limits(&self) -> SpawnLimits {
        SpawnLimits {
            default_max_depth: DEFAULT_MAX_DEPTH,
            seed_commands_allowed: true,
            max_attachment_bytes: leviath_runtime::blob_store::MimeLimits::default().max_part_bytes,
            default_max_iterations: None,
            defaults: Default::default(),
        }
    }

    fn new_run_id(&self, _title: &str) -> RunId {
        RunId::new(mint_run_id("check")).expect("a minted id uses only letters, digits and `-`")
    }

    fn workdir(&self, requested: Option<&Path>) -> Result<PathBuf, String> {
        Ok(requested.map_or_else(|| self.workdir.clone(), Path::to_path_buf))
    }

    /// Every path a graph names is taken to exist: what the task's
    /// workspace holds is the task's, not the graph's, to get right.
    fn path_exists(&self, _workdir: &Path, _path: &WorkdirPath, _kind: PathKind) -> bool {
        true
    }

    async fn model(
        &self,
        _stage: &StageDef,
        _requested: Option<&ModelRef>,
    ) -> Result<ModelPlan, SpawnIssue> {
        Ok(ModelPlan {
            model: ChosenModel {
                provider: ProviderName::new(OFFLINE_MODEL)
                    .expect("the stand-in provider's name is plain"),
                id: ModelId::new(OFFLINE_MODEL).expect("the stand-in model's name is plain"),
                context_window: OFFLINE_WINDOW,
                fallbacks: Vec::new(),
            },
            max_output_tokens: OFFLINE_REPLY,
            notes: Vec::new(),
        })
    }

    fn compaction_routes(&self, named: &[ModelRef]) -> Result<CompactionPlan, String> {
        Ok(CompactionPlan {
            routes: named.to_vec(),
            notes: Vec::new(),
        })
    }

    /// Leviath's built-in tools, the ones installed for every agent, then
    /// every tool of each MCP server the graph lists that this machine
    /// has, picked for the stage as Leviath picks them: a stage naming a
    /// tool of a server the graph lists that the server does not offer is
    /// refused.
    async fn tools(
        &self,
        graph: &RunGraph,
        stage: &StageDef,
        _code: &CodeFiles,
        _base: Option<&Path>,
        _workdir: Option<&Path>,
    ) -> Result<StageTools, SpawnIssues> {
        let mut catalog = host::builtin_defs(&BasicToolService::tool_defs(&self.workdir));
        catalog.extend(self.installed.iter().cloned());
        for server in &graph.mcp_servers {
            if let Some(tools) = self.mcp.get(&server.name) {
                catalog.extend(tools.iter().cloned());
            }
        }
        host::select_tools(&catalog, stage, &graph.mcp_servers).map(StageTools::from)
    }

    async fn code(&self, code: &CodeRef, base: Option<&Path>) -> Result<Vec<u8>, String> {
        host::read_code(code, base)
    }

    fn check_code(&self, code: &[u8], used_as: CodeUse) -> Result<(), String> {
        host::check_code(code, used_as)
    }

    /// Fixed text as it is, and the workdir files a seed names that are
    /// there, as Leviath reads them. A glob matches nothing here. A seed
    /// with side effects is never run by a dry run, so asking for one is
    /// refused.
    async fn seed(&self, seed: &Seed, cx: SeedCx<'_>) -> Result<SeededContent, String> {
        let text = match seed {
            Seed::Literal(text) => text.clone(),
            Seed::Files(paths) => paths
                .iter()
                .filter_map(|path| std::fs::read_to_string(cx.workdir.join(path.as_str())).ok())
                .collect::<Vec<_>>()
                .join("\n"),
            Seed::Glob(_) => String::new(),
            Seed::Code(_) | Seed::Command(_) | Seed::Tools { .. } => {
                return Err("a dry run never runs a seed with side effects".to_string());
            }
        };
        Ok(SeededContent {
            text,
            parts: Vec::new(),
        })
    }

    fn mime_registry(&self, rows: &MimeRows) -> Result<MimeRegistry, String> {
        host::run_registry(&MimeRegistry::builtin(), rows)
    }

    fn sniff(
        &self,
        registry: &MimeRegistry,
        name: &str,
        bytes: &[u8],
        declared: Option<&MimePattern>,
    ) -> Result<String, String> {
        host::sniff(registry, name, bytes, declared)
    }

    /// Every dependency is met: what the machine has installed is the
    /// daemon's to know.
    async fn dependency(
        &self,
        _dependency: &DependencyDef,
        _code: Option<&[u8]>,
    ) -> Result<(), String> {
        Ok(())
    }

    fn provider_fingerprint(&self, _provider: &ProviderName) -> Option<Digest> {
        None
    }

    fn mcp_fingerprint(&self, _server: &McpServerName) -> Option<Digest> {
        None
    }
}

/// `written`, one `InputValueWrite` of the daemon's request, as Leviath's
/// GraphQL door reads it into a raw value: the one member it carries, a
/// list item by item and a record field by field.
fn raw_input(written: &Value) -> RawInput {
    let entries = |value: &Value| value.as_array().cloned().unwrap_or_default();
    if let Some(flag) = written["bool"].as_bool() {
        RawInput::Bool(flag)
    } else if let Some(number) = written["int"].as_i64() {
        RawInput::Int(number)
    } else if let Some(number) = written["float"].as_f64() {
        RawInput::Float(number)
    } else if written["list"].is_array() {
        RawInput::List(entries(&written["list"]).iter().map(raw_input).collect())
    } else if written["record"].is_array() {
        let fields = entries(&written["record"]).into_iter().map(|field| {
            let name = field["name"].as_str().unwrap_or_default().to_string();
            (name, raw_input(&field["value"]))
        });
        RawInput::Record(fields.collect())
    } else {
        RawInput::Text(written["text"].as_str().unwrap_or_default().to_string())
    }
}

/// `request`, launching `graph`, as Leviath's resolver takes it: the
/// variables `spawn_request` would send under `window` and `key`, read
/// into Leviath's own request type. Refused, before anything is resolved,
/// for what `spawn_request` refuses (an input the graph does not
/// declare), for a graph Leviath's reader does not take, for a tool
/// `allow` names that no tool can be called, and for an attachment by path
/// that is not in the workdir, as Leviath refuses it.
pub fn offline_request(
    request: &TaskRequest,
    graph: &Value,
    window: &str,
    key: &str,
) -> Result<SpawnRequest, String> {
    // Checked as the graph itself, even for a request that names an
    // installed blueprint: that blueprint's graph is exactly this one.
    let request = TaskRequest {
        graph: graph.clone(),
        blueprint: None,
        ..request.clone()
    };
    let spawn = spawn_request(&request, window, key)?;
    let graph: RunGraph = serde_json::from_value(spawn["source"]["graph"].clone())
        .map_err(|error| format!("Leviath does not read this graph: {error}"))?;
    let mut out = SpawnRequest::new(SpawnSource::Raw(Box::new(graph)));
    for input in spawn["inputs"].as_array().into_iter().flatten() {
        let name = input["name"].as_str().unwrap_or_default();
        out.inputs
            .insert(name.to_string(), raw_input(&input["value"]));
    }
    out.workdir = Some(request.workdir.clone());
    out.launch.unattended = match spawn["launch"]["unattended"]["all"] == true {
        true => Unattended::All,
        false => Unattended::Off,
    };
    for tool in spawn["launch"]["allow"].as_array().into_iter().flatten() {
        let name = tool.as_str().unwrap_or_default();
        let allowed = ToolName::new(name)
            .map_err(|error| format!("\"{name}\" cannot be allowed: {error}"))?;
        out.launch.allow.push(allowed);
    }
    for attachment in &request.attachments {
        let data = match &attachment.content {
            AttachmentContent::Bytes(bytes) => bytes.clone(),
            AttachmentContent::Path(path) => std::fs::read(request.workdir.join(path))
                .map_err(|error| format!("attachment \"{path}\" cannot be read: {error}"))?,
        };
        out.attachments.push(Attachment {
            name: attachment.name.clone(),
            mime_type: MimePattern::new(&attachment.mime).ok(),
            region: attachment
                .region
                .as_deref()
                .and_then(|region| RegionName::new(region).ok()),
            deliver: None,
            caption: attachment.caption.clone(),
            data: Bytes(data),
        });
    }
    for entry in spawn["delivery"]["metadata"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let key = entry["key"].as_str().unwrap_or_default().to_string();
        let value = entry["value"].as_str().unwrap_or_default().to_string();
        out.delivery.metadata.insert(key, value);
    }
    out.delivery.idempotency_key = IdempotencyKey::new(key).ok();
    Ok(out)
}

/// What Leviath would refuse a launch of `graph` for `request` for, on
/// `env`, in its own words; `Ok` when it would start. A dry run: no seed
/// with side effects runs, and no run is made.
pub async fn check_launch(
    request: &TaskRequest,
    graph: &Value,
    env: &OfflineEnv,
) -> Result<(), String> {
    let spawn = offline_request(request, graph, "offline", "check")?;
    check(&spawn, env)
        .await
        .map_err(|issues| issues.to_string())
}

/// [`check_launch`], on a runtime of its own, for a caller that is not
/// async.
pub fn check_launch_now(
    request: &TaskRequest,
    graph: &Value,
    env: &OfflineEnv,
) -> Result<(), String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the OS refused PolyWright a runtime to check a launch on")
        .block_on(check_launch(request, graph, env))
}

#[cfg(test)]
#[path = "offline_tests.rs"]
mod tests;
