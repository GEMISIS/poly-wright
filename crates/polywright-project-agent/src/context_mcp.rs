//! `context-mcp`: the model store, served to an agent's run over MCP.
//!
//! A run that works on the project's items reaches them through this
//! server, which its graph declares ([`with_context_tools`]): PolyWright's
//! own program, started by Leviath as
//! `polywright context-mcp --project <dir> --run <run>`, speaking MCP over
//! stdio ([`serve`]). What the run may
//! do is its desk ([`polywright_context::stage::RunDesk`]), which the app
//! writes in `.polywright/local/staged/<run>/` before the run starts.
//!
//! - **Read:** `describe_registry`, `describe_catalog`, `find_items`,
//!   `read_item`, `read_asset` (the composite picture, or its layer stack),
//!   `describe_part` (a part's contract and spec), `check_made` (a file the
//!   run's own media stage made, measured and held to a part's contract,
//!   through the made desk) and `check_model` (the
//!   kind design check, for the model designer).
//!   Reading an item pins the version the run saw: what it proposes about
//!   the item is held if the item changes after.
//! - **Propose:** `propose_create`, `propose_set_field`, `propose_set_asset`,
//!   `propose_link`, `propose_unlink`, `propose_annotate`, `propose_layer`,
//!   `register_type`, `media_join` (segments joined into a part's file in
//!   the run's copy: `join`), and in a slice run `propose_replacement`
//!   (PolyWright's slice dispatch). Nothing is written: each proposal is
//!   judged at once against the run's scope and the kinds' schemas,
//!   rehearsed on top of the run's earlier proposals
//!   ([`polywright_context::store::rehearse`]), so an `OutOfScope` or a
//!   `SchemaViolation` comes back as a structured error the agent can act
//!   on (a JSON part's file is held to its contract first); one that passes is staged with its base version pinned, and
//!   placed when the run is over.
//! - **Panels:** `check_panel_spec` checks a spec against the catalog and
//!   the model, each problem with the edit that fixes it and, while there
//!   are problems, how many rounds of fixes the writer has left
//!   (`spec_fixes`); `write_panel_spec` writes it into the run's copy of the
//!   project, only for the panels the run was given and as many new ones
//!   as its desk allows (the scope lock); `look_panel` has PolyWright draw
//!   a written panel and judge its screenshot, and waits for the verdict
//!   (the look desk). A panel designer's run ([`Access::Design`])
//!   gets these and the reading tools, and proposes nothing.

use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::Engine as _;
use panel_spec::catalog::{Catalog, describe_catalog};
use panel_spec::error::{ErrorCode, PanelError};
use panel_spec::slice::{Mutation, Region};
use polywright_context::item::ItemKey;
use polywright_context::registry::FindQuery;
use polywright_context::stage::{Placement, RunDesk, Staged, StagedRun};
use polywright_context::store::OnDuplicate;
use polywright_context::{Envelope, Refusal, Store};
use polywright_core::item::projected::WithCore;
use polywright_core::panel::{PanelFile, PanelStorage};
use serde_json::{Value, json};

use crate::look_desk::{self, LOOK_POLL, LOOK_WAIT, LookRequest, Looked, panel_hash};
use crate::spec_fixes::{Rounds, coach};

/// The MCP version answered when a client offers none.
pub const PROTOCOL: &str = "2024-11-05";

/// PolyWright's program, by name.
pub const PROGRAM: &str = "polywright";

/// The program Leviath starts the server from: this one, or the AppImage
/// it came in; [`PROGRAM`] on the `PATH` when neither can be told.
pub fn own_program() -> PathBuf {
    let image = std::env::var_os("APPIMAGE").map(PathBuf::from);
    let program = image.or_else(|| std::env::current_exe().ok());
    program.unwrap_or(PathBuf::from(PROGRAM))
}

/// PolyWright's subcommand that serves the store.
pub const COMMAND: &str = "context-mcp";

/// The server's name, which Leviath puts before its tools'.
pub const SERVER: &str = "items";

/// The tools that read.
pub const READ_TOOLS: [&str; 8] = [
    "describe_registry",
    "describe_catalog",
    "find_items",
    "read_item",
    "read_asset",
    "describe_part",
    "check_made",
    "check_model",
];

/// The tools that stage a proposal.
pub const PROPOSE_TOOLS: [&str; 8] = [
    "propose_create",
    "propose_set_field",
    "propose_set_asset",
    "propose_link",
    "propose_unlink",
    "propose_annotate",
    "propose_layer",
    "register_type",
];

/// The tools that check and write panel specs.
pub const PANEL_TOOLS: [&str; 2] = ["check_panel_spec", "write_panel_spec"];

/// The tool that has a written panel drawn and judged.
pub const LOOK_TOOL: &str = "look_panel";

/// The panel writer's validator: whether its answer names a panel written.
pub const WRITTEN_TOOL: &str = "check_written";

/// The panel designer's plan stage's way to plan nothing, saying why.
pub const NO_PLAN_TOOL: &str = "no_plan";

/// The slice run's one write.
pub const REPLACE_TOOL: &str = "propose_replacement";

/// Where the server is pointed: the project and the run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextSite {
    /// The project.
    pub project: PathBuf,
    /// The run, which names its staged folder.
    pub run: String,
}

impl ContextSite {
    /// The server's arguments for this site.
    pub fn args(&self) -> Vec<String> {
        vec![
            COMMAND.to_owned(),
            "--project".to_owned(),
            self.project.display().to_string(),
            "--run".to_owned(),
            self.run.clone(),
        ]
    }
}

/// `tool` as a stage lists it: `<server>__<tool>`.
pub fn tool_name(tool: &str) -> String {
    format!("{SERVER}__{tool}")
}

/// What a run may do with the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// Read it only.
    Read,
    /// Read it and propose changes.
    Propose,
    /// Read it and replace its selection.
    Slice,
    /// Read it, and check, write and look at the panels the run was given:
    /// the panel designer's.
    Design,
}

/// Every tool the server serves a run with `access`.
pub fn tool_names(access: Access) -> Vec<&'static str> {
    let mut names: Vec<&str> = READ_TOOLS.to_vec();
    match access {
        Access::Read => {}
        Access::Slice => names.extend([REPLACE_TOOL, "propose_annotate"]),
        Access::Propose => {
            names.extend(PROPOSE_TOOLS.iter().chain(&PANEL_TOOLS).chain(&[JOIN_TOOL]))
        }
        Access::Design => {
            let own = [&NO_PLAN_TOOL, &WRITTEN_TOOL, &LOOK_TOOL];
            names.extend(PANEL_TOOLS.iter().chain(own));
        }
    }
    names
}

/// The key a stage of a graph PolyWright builds itself sets (`true`) to
/// keep exactly the tools it lists: [`with_context_tools`] gives it none of
/// the store's. For a step its prompt defines in full, such as an
/// animation's frame loop, where the store's tools are
/// only something to wander off into: live run 6's keep step spent its
/// turns reading the catalog and items "looking for the loop-back edge".
/// Leviath knows no such key, so it is taken off before the graph is sent
/// ([`unmark`]).
pub const OWN_TOOLS: &str = "polywright_own_tools";

/// `graph` without the [`OWN_TOOLS`] marks: what Leviath is sent.
pub fn unmark(graph: &mut Value) {
    let stages = graph.get_mut("stages").and_then(Value::as_array_mut);
    for stage in stages
        .into_iter()
        .flatten()
        .filter_map(Value::as_object_mut)
    {
        stage.remove(OWN_TOOLS);
    }
}

/// `graph` with the store's tools for a run with `access`: the server,
/// started as `program` for `site`, beside any it declares; each tool
/// given to every stage that already calls tools (which may go without
/// asking is the launch's to say: [`launch_allows`]), but an output stage and one marked to
/// keep its own ([`OWN_TOOLS`], a mark taken off here). A stage given no
/// tools (a media model's, which takes none) stays as it is. A stage that
/// names some of the store's tools gets only those of them.
pub fn with_context_tools(graph: &mut Value, program: &Path, site: &ContextSite, access: Access) {
    let server = json!({
        "name": SERVER,
        "command": program.display().to_string(),
        "args": site.args(),
    });
    match graph.get_mut("mcp_servers").and_then(Value::as_array_mut) {
        Some(servers) => servers.push(server),
        None => graph["mcp_servers"] = json!([server]),
    }
    let names: Vec<String> = tool_names(access).into_iter().map(tool_name).collect();
    let stages = graph["stages"].as_array_mut().into_iter().flatten();
    let open = |stage: &&mut Value| stage["mode"] != "output" && stage[OWN_TOOLS] != true;
    for stage in stages.filter(open) {
        let tools = stage.get_mut("tools").and_then(Value::as_array_mut);
        if let Some(tools) = tools.filter(|tools| !tools.is_empty()) {
            give(tools, &names);
        }
    }
    unmark(graph);
}

/// A stage's `tools` with the store's tools `names` (those the run was
/// granted) in them. A stage that names some of the store's tools itself
/// keeps only those of them the run was granted and gets no others: a
/// planning stage that only reads never gets the panel writer's tools,
/// which Leviath then refuses it ([`tool_name`]). Any other stage gets them
/// all.
fn give(tools: &mut Vec<Value>, names: &[String]) {
    let prefix = tool_name("");
    let own = |tool: &Value| tool.as_str().is_some_and(|name| name.starts_with(&prefix));
    match tools.iter().any(own) {
        true => tools.retain(|tool| !own(tool) || names.iter().any(|name| tool == name)),
        false => tools.extend(names.iter().map(|name| json!(name))),
    }
}

/// Every tool as `tools/list` describes it, whatever the access: what a
/// check of a launch holds a graph's `items__*` names to.
pub fn every_tool_spec() -> Vec<Value> {
    specs::all_specs()
}

/// The tools as `tools/list` describes them, for a run with `access`.
pub fn tool_specs(access: Access) -> Vec<Value> {
    let names = tool_names(access);
    specs::all_specs()
        .into_iter()
        .filter(|spec| names.iter().any(|name| spec["name"] == *name))
        .collect()
}

/// Serve the store over MCP for `site`: one JSON-RPC message per line from
/// `input`, each answer one line to `output`, until `input` ends.
///
/// # Errors
///
/// Reading `input` or writing `output` failed.
pub fn serve(site: &ContextSite, input: impl BufRead, output: &mut dyn Write) -> io::Result<()> {
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(answer) = answer(site, &line) {
            writeln!(output, "{answer}")?;
            output.flush()?;
        }
    }
    Ok(())
}

/// The answer to the JSON-RPC message `line`; `None` for a notification.
fn answer(site: &ContextSite, line: &str) -> Option<Value> {
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        return Some(failure(Value::Null, -32700, "not JSON"));
    };
    let id = message.get("id")?.clone();
    let params = &message["params"];
    let result = match message["method"].as_str().unwrap_or_default() {
        "initialize" => Ok(json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or(PROTOCOL),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": SERVER, "version": env!("CARGO_PKG_VERSION")}
        })),
        "ping" => Ok(json!({})),
        "tools/list" => {
            let access = Run::open(site).map_or(Access::Read, |run| access(&run.desk));
            Ok(json!({"tools": tool_specs(access)}))
        }
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or_default();
            match specs::all_specs().iter().any(|spec| spec["name"] == name) {
                true => Ok(call(site, name, &params["arguments"])),
                false => Err((-32602, format!("there is no tool {}", params["name"]))),
            }
        }
        method => Err((-32601, format!("there is no method {method:?}"))),
    };
    Some(match result {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err((code, message)) => failure(id, code, &message),
    })
}

/// A JSON-RPC error answer to `id`.
fn failure(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// A tool's text result.
fn text(text: String, error: bool) -> Value {
    json!({"content": [{"type": "text", "text": text}], "isError": error})
}

/// `error` as the agent reads it: the structured problem, as JSON.
fn refused(error: &PanelError) -> Value {
    text(json!({"error": error}).to_string(), true)
}

/// `value` as a tool's result.
fn answered(value: impl serde::Serialize) -> Value {
    text(
        serde_json::to_string(&value).expect("an answer serializes"),
        false,
    )
}

/// What a call works with: the store, the run's staged folder and desk.
pub(crate) struct Run {
    /// The project's store.
    pub(crate) store: Store,
    /// The run's staged folder.
    pub(crate) staged: StagedRun,
    /// Its desk.
    pub(crate) desk: RunDesk,
}

impl Run {
    /// The run `site` names, or why it can't be worked on.
    pub(crate) fn open(site: &ContextSite) -> Result<Self, PanelError> {
        let problem = |message: String| PanelError::new(ErrorCode::MutationNotPermitted, message);
        let staged = StagedRun::new(&site.project, &site.run);
        let desk = staged
            .desk()
            .map_err(|error| problem(format!("this run's desk can't be read: {error}")))?
            .ok_or_else(|| problem("PolyWright gave this run no desk".to_owned()))?;
        Ok(Self {
            store: core_view(&site.project),
            staged,
            desk,
        })
    }

    /// The version of `key` a proposal about it is guarded by: the one the
    /// run was fed or last read, else the one it has now; `None` for an
    /// item the run made.
    fn base(&self, key: &str) -> Option<u64> {
        if let Some(version) = self.desk.fed.get(key) {
            return Some(*version);
        }
        let parsed = ItemKey::parse(key).ok()?;
        let record = self.store.backend().load_item(&parsed).ok()??;
        Some(record.version)
    }
}

/// The project at `project`'s store as the app's model sees it
/// ([`WithCore`]): what PolyWright keeps itself (its agents, tasks, panels,
/// decisions and conversations) read in as items of the core kinds, read
/// only, and listed with the rest, so a writer finds `agent/<id>` and a
/// spec bound to it checks. A proposal about one is refused: its kind is
/// locked.
fn core_view(project: &Path) -> Store {
    let state: Arc<dyn polywright_core::store::StateStore> =
        Arc::new(polywright_core::store::FsStateStore::new(project));
    let view = WithCore::new(state, leviath_core::mime::MimeRegistry::builtin()).listing_core();
    Store::new(Arc::new(view))
}

/// The answer to the tool `name` with `args`, for `site`: arguments that
/// don't fit the tool's input schema are refused before it reads them
/// ([`args::check`]), once the run may use it; none at all are an empty
/// object.
pub(crate) fn call(site: &ContextSite, name: &str, args: &Value) -> Value {
    let none = json!({});
    let args = if args.is_null() { &none } else { args };
    let schema = specs::input_schema(name).unwrap_or_default();
    let fits = || args::check(name, &schema, args);
    if name == "describe_catalog" || name == "check_model" {
        // The model designer's desk says the most the models connected
        // make of a sound or clip; a check with no desk holds to none.
        let (ceilings, kept) = Run::open(site)
            .map(|run| (run.desk.ceilings, run.desk.kinds))
            .unwrap_or_default();
        let answer = fits().and_then(|()| match name == "check_model" {
            true => args::parse(args).map(|asked| model::check_model(&asked, &ceilings, &kept)),
            false => Ok(describe_catalog()),
        });
        return answer.map_or_else(|error| refused(&error), answered);
    }
    let mut run = match Run::open(site) {
        Ok(run) => run,
        Err(error) => return refused(&error),
    };
    let granted = access(&run.desk);
    if !tool_names(granted).contains(&name) {
        let why = format!("this run may not use {name}: it was not given that tool");
        return refused(&PanelError::new(ErrorCode::OutOfScope, why));
    }
    if let Err(error) = fits() {
        return refused(&error);
    }
    let outcome = match name {
        "describe_registry" => run.store.describe_registry().map(answered).map_err(failed),
        "find_items" => find_items(&run, args),
        "read_item" => read_item(&mut run, args),
        "read_asset" => read_asset(&run, args),
        "describe_part" => parts::describe_part(&run, args),
        "check_made" => parts::check_made(&run, args, crate::made_desk::MADE_WAIT),
        JOIN_TOOL => join::media_join(&run, args, crate::made_desk::MADE_WAIT),
        "check_panel_spec" => check_panel(&run, args).map(|checked| {
            let clean = checked.errors.is_empty();
            let mut answer = json!({"errors": checked.errors});
            with_notes(&mut answer, checked.notes);
            let answer = Rounds::new(run.staged.dir()).answer(&checked.file.id, answer, clean);
            answered(notes_next(answer))
        }),
        "write_panel_spec" => write_panel(&run, args),
        WRITTEN_TOOL => Ok(answered(written::check_written(run.staged.dir(), args))),
        NO_PLAN_TOOL => written::no_plan(run.staged.dir(), args).map(answered),
        LOOK_TOOL => look_panel(&run, args, LOOK_WAIT),
        REPLACE_TOOL => crate::slice_dispatch::replacement(&run, args)
            .and_then(|(mutations, region, note)| stage_all(&run, mutations, Some(region), note)),
        _ => mutation(&run, name, args).and_then(|(mutation, on_duplicate, placement, note)| {
            stage(&run, mutation, on_duplicate, placement, note, None)
        }),
    };
    outcome.unwrap_or_else(|error| refused(&error))
}

/// `error` reading or writing the project, as an agent reads it.
fn failed(error: impl std::fmt::Display) -> PanelError {
    PanelError::new(ErrorCode::MutationNotPermitted, error.to_string())
}

/// `args[field]` as a string.
fn string(args: &Value, field: &str) -> Result<String, PanelError> {
    args[field].as_str().map(str::to_owned).ok_or_else(|| {
        PanelError::new(
            ErrorCode::SchemaViolation,
            format!("{field} must be a string"),
        )
    })
}

/// read_item: the item as a view sees it, with its version pinned.
fn read_item(run: &mut Run, args: &Value) -> Result<Value, PanelError> {
    let key = item_arg(args)?;
    let parsed = ItemKey::parse(&key)
        .map_err(|message| PanelError::new(ErrorCode::BindingUnresolvable, message))?;
    // Both read the project's kinds, so a project that can't be read fails
    // the item and the catalog together.
    let (record, catalog) = run
        .store
        .backend()
        .load_item(&parsed)
        .and_then(|record| run.store.catalog().map(|catalog| (record, catalog)))
        .map_err(failed)?;
    let record = record.ok_or_else(|| {
        PanelError::new(
            ErrorCode::BindingUnresolvable,
            format!("there is no item {key}"),
        )
    })?;
    let root = run.store.root();
    let item = polywright_context::query::slice_item(&record, &catalog, root.as_deref());
    // What it proposes from now on is guarded by what it saw.
    run.desk.fed.insert(key, record.version);
    run.staged.write_desk(&run.desk).map_err(failed)?;
    Ok(answered(
        json!({"item": item, "annotations": record.annotations}),
    ))
}

/// The forms an item is named in, said when one isn't.
pub(crate) const ITEM_FORMS: &str = "an item as \"kind/id\" (\"level/pond-hop\") or \
    {\"kind\": \"level\", \"id\": \"pond-hop\"}";

/// What a `kind` or `item` argument names.
#[derive(Debug, PartialEq, Eq)]
enum Named {
    /// A kind, by id.
    Kind(String),
    /// One item, as `kind/id`.
    Item(String),
}

/// What `value` names: a kind (`"level"`, `{"id": "level"}`), or one item
/// (`"level/pond-hop"`, `{"kind": "level", "id": "pond-hop"}`), also when
/// it is that object written as a string, as writers send it. Anything
/// else is refused with the forms it takes, never read as nothing.
fn named(value: &Value, field: &str) -> Result<Named, PanelError> {
    let refused = || {
        PanelError::new(
            ErrorCode::SchemaViolation,
            format!("{field} must name a kind (\"level\") or {ITEM_FORMS}"),
        )
        .actual(value.to_string())
    };
    let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::trim);
    match value {
        Value::String(raw) => {
            let raw = raw.trim();
            if raw.starts_with('{') {
                let inner: Value = serde_json::from_str(raw).map_err(|_| refused())?;
                return named(&inner, field);
            }
            match raw.split_once('/') {
                _ if raw.is_empty() => Err(refused()),
                Some((kind, id)) if !kind.is_empty() && !id.is_empty() => {
                    Ok(Named::Item(raw.to_owned()))
                }
                Some(_) => Err(refused()),
                None => Ok(Named::Kind(raw.to_owned())),
            }
        }
        Value::Object(_) => match (text("kind"), text("id")) {
            (Some(kind), Some(id)) if !kind.contains('/') => {
                named(&Value::String(format!("{kind}/{id}")), field)
            }
            (Some(kind), None) | (None, Some(kind)) if !kind.contains('/') => {
                named(&Value::String(kind.to_owned()), field)
            }
            _ => Err(refused()),
        },
        _ => Err(refused()),
    }
}

/// The item `args` names: its `item` (in any of [`ITEM_FORMS`]), else its
/// own `kind` and `id`.
fn item_arg(args: &Value) -> Result<String, PanelError> {
    let given = match args.get("item") {
        Some(item) => item,
        None if args.get("kind").is_some() && args.get("id").is_some() => args,
        None => {
            return Err(PanelError::new(
                ErrorCode::SchemaViolation,
                format!("item is required: {ITEM_FORMS}"),
            ));
        }
    };
    match named(given, "item")? {
        Named::Item(key) => Ok(key),
        Named::Kind(kind) => Err(PanelError::new(
            ErrorCode::SchemaViolation,
            format!("item names the kind {kind}, not one item: {ITEM_FORMS}"),
        )),
    }
}

/// find_items: the items `args` asks for. Its kind may come as an object
/// or that object written as a string (`"{\"id\": \"level\"}"`, as live
/// run 5's writers sent it), and one item may be named (`item`, or `kind`
/// and `id`, or a `kind/id` kind). A field it doesn't take, a kind the
/// project hasn't and an item that isn't there are refused with the form
/// it takes, so a malformed search never answers with an empty list.
fn find_items(run: &Run, args: &Value) -> Result<Value, PanelError> {
    let args::Find {
        item,
        kind,
        id,
        identity,
        name_like,
        sha256,
        limit,
    } = args::parse(args)?;
    let asked = match (item, kind, id) {
        (Some(item), _, _) => Some(named(&item, "item")?),
        (None, Some(kind), Some(id)) => Some(named(&json!({"kind": kind, "id": id}), "kind")?),
        (None, Some(kind), None) => Some(named(&kind, "kind")?),
        (None, None, Some(id)) => Some(named(&Value::String(id), "id")?),
        (None, None, None) => None,
    };
    let mut query = FindQuery {
        kind: None,
        identity,
        name_like,
        sha256,
        limit,
    };
    let catalog = run.store.catalog().map_err(failed)?;
    let known = |kind: &str| match catalog.get(kind) {
        Some(_) => Ok(kind.to_owned()),
        None => Err(PanelError::new(
            ErrorCode::BindingUnresolvable,
            format!("there is no kind {kind:?}: describe_registry lists the kinds"),
        )),
    };
    let key = match asked {
        Some(Named::Kind(kind)) => {
            query.kind = Some(known(&kind)?);
            None
        }
        Some(Named::Item(key)) => {
            let parsed = ItemKey::parse(&key)
                .map_err(|message| PanelError::new(ErrorCode::BindingUnresolvable, message))?;
            query.kind = Some(known(parsed.kind.as_str())?);
            Some(key)
        }
        None => None,
    };
    let mut found = run.store.find_items(&query).map_err(failed)?;
    if let Some(key) = key {
        found.retain(|found| found.key == key);
        if found.is_empty() {
            return Err(PanelError::new(
                ErrorCode::BindingUnresolvable,
                format!("there is no item {key}"),
            ));
        }
    }
    Ok(answered(found))
}

/// read_asset: the composite as a PNG picture, or the layer stack.
fn read_asset(run: &Run, args: &Value) -> Result<Value, PanelError> {
    let args::ReadAsset { item, slot, layers } = args::parse(args)?;
    if layers {
        return run
            .store
            .layers(&item, &slot)
            .map(|layers| answered(json!({"layers": layers})))
            .map_err(|refusal| refusal.panel_error());
    }
    let picture = run
        .store
        .composite(&item, &slot)
        .map_err(|refusal| refusal.panel_error())?;
    let png = polywright_context::working::encode(&picture, &[]);
    let data = base64::engine::general_purpose::STANDARD.encode(png);
    Ok(json!({"content": [
        {"type": "text", "text": format!("{item}'s {slot}, {}x{}", picture.width, picture.height)},
        {"type": "image", "data": data, "mimeType": "image/png"}
    ], "isError": false}))
}

/// What a propose tool asks: the mutation, what to do about duplicates,
/// where it goes and its note.
type Asked = (Mutation, OnDuplicate, Placement, String);

/// The mutation the propose tool `name` asks for with `args`, each read
/// whole into its typed arguments ([`args`]): where it goes is the run's
/// default only when it says none.
/// A slice run is never answered one but `propose_annotate`: its access
/// gives it no other ([`tool_names`]).
fn mutation(run: &Run, name: &str, args: &Value) -> Result<Asked, PanelError> {
    let placed = |placement: Option<Placement>| placement.unwrap_or(run.desk.placement);
    let asked =
        |mutation, placement, note| Ok((mutation, OnDuplicate::Ask, placed(placement), note));
    match name {
        "propose_create" => {
            let args::Create {
                kind,
                id,
                fields,
                on_duplicate,
                placement,
                note,
            } = args::parse(args)?;
            let mutation = Mutation::CreateItem { kind, id, fields };
            Ok((mutation, on_duplicate.into(), placed(placement), note))
        }
        "propose_set_field" => {
            let args::SetField {
                item,
                path,
                value,
                placement,
                note,
            } = args::parse(args)?;
            asked(Mutation::SetField { item, path, value }, placement, note)
        }
        "propose_set_asset" => {
            let args::SetAsset {
                item,
                slot,
                path,
                placement,
                note,
            } = args::parse(args)?;
            let bytes = wrote(run, &path)?;
            parts::holds_contract(run, (&item, &slot), (&path, &bytes))?;
            asked(Mutation::SetAsset { item, slot, path }, placement, note)
        }
        "propose_link" | "propose_unlink" => {
            let args::Link {
                from,
                link,
                to,
                placement,
                note,
            } = args::parse(args)?;
            let mutation = match name == "propose_link" {
                true => Mutation::AddLink { from, link, to },
                false => Mutation::RemoveLink { from, link, to },
            };
            asked(mutation, placement, note)
        }
        "propose_annotate" => {
            let args::Annotate {
                item,
                note,
                region,
                placement,
            } = args::parse(args)?;
            let mutation = Mutation::Annotate {
                item,
                note: note.clone(),
                region,
            };
            asked(mutation, placement, note)
        }
        "propose_layer" => {
            let args::Layer {
                item,
                slot,
                layer,
                placement,
                note,
            } = args::parse(args)?;
            asked(
                Mutation::AddEditLayer { item, slot, layer },
                placement,
                note,
            )
        }
        _ => {
            let args::RegisterType {
                kind,
                definition,
                placement,
                note,
            } = args::parse(args)?;
            asked(Mutation::RegisterType { kind, definition }, placement, note)
        }
    }
}

/// The file the run wrote at the project path `path`, when it wrote one:
/// it is in its copy of the project, and not as the project has it. A slot
/// is pointed only at a file the run made, never at another of the
/// project's.
fn wrote(run: &Run, path: &str) -> Result<Vec<u8>, PanelError> {
    let at = panel_spec::path::ProjectPath::new(path)
        .map_err(|error| PanelError::new(ErrorCode::SchemaViolation, error.to_string()))?;
    let copy = run
        .desk
        .workspace
        .as_deref()
        .map(|copy| copy.join(at.as_str()))
        .filter(|file| file.symlink_metadata().is_ok_and(|meta| meta.is_file()))
        .and_then(|file| std::fs::read(file).ok());
    let project = run
        .store
        .root()
        .and_then(|root| std::fs::read(root.join(at.as_str())).ok());
    match copy {
        Some(bytes) if project.as_ref() != Some(&bytes) => Ok(bytes),
        _ => Err(PanelError::new(
            ErrorCode::OutOfScope,
            format!("{path} isn't a file this run wrote: point a slot only at a file you made"),
        )),
    }
}

/// `mutation` as the run proposes it: by its agent, from it, guarded by
/// the version it saw of what it changes, within its scope.
pub(crate) fn envelope(run: &Run, mutation: Mutation, on_duplicate: OnDuplicate) -> Envelope {
    let base = match &mutation {
        Mutation::CreateItem { .. } | Mutation::RegisterType { .. } => None,
        other => run.base(other.subject()),
    };
    let mut envelope = Envelope::new(mutation, run.desk.actor(), run.desk.origin())
        .scope(run.desk.scope.clone())
        .on_duplicate(on_duplicate);
    envelope.base_version = base;
    envelope
}

/// Judge `mutation` on top of the run's earlier proposals and stage it, or
/// say why not.
fn stage(
    run: &Run,
    mutation: Mutation,
    on_duplicate: OnDuplicate,
    placement: Placement,
    note: String,
    selection: Option<Region>,
) -> Result<Value, PanelError> {
    let envelope = envelope(run, mutation, on_duplicate);
    let warning = judge(run, std::slice::from_ref(&envelope))?;
    let staged = Staged::Proposal {
        envelope: Box::new(envelope),
        placement,
        note,
        selection,
    };
    run.staged.stage(&staged).map_err(failed)?;
    Ok(answered(
        json!({"staged": true, "placement": placement, "warning": warning}),
    ))
}

/// Stage each of `mutations` (one slice replacement), directly.
fn stage_all(
    run: &Run,
    mutations: Vec<Mutation>,
    selection: Option<Region>,
    note: String,
) -> Result<Value, PanelError> {
    let envelopes: Vec<Envelope> = mutations
        .into_iter()
        .map(|mutation| envelope(run, mutation, OnDuplicate::Ask))
        .collect();
    judge(run, &envelopes)?;
    for envelope in envelopes {
        let staged = Staged::Proposal {
            envelope: Box::new(envelope),
            placement: Placement::Direct,
            note: note.clone(),
            selection: selection.clone(),
        };
        run.staged.stage(&staged).map_err(failed)?;
    }
    Ok(answered(
        json!({"staged": true, "placement": Placement::Direct}),
    ))
}

/// Rehearse `new` after the run's staged proposals: an error when one of
/// them would be refused for a reason the agent can fix; for a possible
/// duplicate or a held change, which placement settles, what to know.
fn judge(run: &Run, new: &[Envelope]) -> Result<Option<String>, PanelError> {
    let mut envelopes: Vec<Envelope> = run
        .staged
        .entries()
        .map_err(failed)?
        .into_iter()
        .filter_map(|staged| match staged {
            Staged::Proposal { envelope, .. } => Some(*envelope),
            Staged::Record { .. } => None,
        })
        .collect();
    let earlier = envelopes.len();
    envelopes.extend(new.iter().cloned());
    let results = run
        .store
        .rehearse(run.desk.workspace.as_deref(), &envelopes);
    let mut warning = None;
    for result in results.into_iter().skip(earlier) {
        match result {
            Ok(_) => {}
            Err(Refusal::PossibleDuplicate { candidates }) => {
                let keys: Vec<String> = candidates.into_iter().map(|c| c.existing).collect();
                warning = Some(format!(
                    "this may already exist ({}): it is staged, and placing it asks what to do \
                     unless on_duplicate says",
                    keys.join(", ")
                ));
            }
            Err(Refusal::Held { item, .. }) => {
                warning = Some(format!(
                    "{item} changed since you read it: it is staged, and held for review when \
                     placed; read_item it again to propose against what it is now"
                ));
            }
            Err(refusal) => return Err(refusal.panel_error()),
        }
    }
    Ok(warning)
}

/// What a panel spec checks to.
struct Checked {
    /// The panel it is.
    file: PanelFile,
    /// What is wrong with it: it is not written while there are any.
    errors: Vec<PanelError>,
    /// How it would work better: never a reason not to write it.
    notes: Vec<PanelError>,
}

/// `answer` with `notes`, when there are any, as suggestions the writer
/// may take: they never hold a spec back.
fn with_notes(answer: &mut Value, notes: Vec<PanelError>) {
    if !notes.is_empty() {
        answer["notes"] = json!(notes);
    }
}

/// What an answer with notes and nothing else to do next says to do.
pub(crate) const APPLY_NOTES: &str = "It works. Apply each of `notes` that fits the brief, with \
    the edit its `suggestions` hold, in one more write; one that doesn't fit, leave and say why \
    in your reply.";

/// What an answer with notes adds to what it says to do next.
pub(crate) const ALSO_NOTES: &str = " In the same write, apply each of `notes` that fits the \
    brief, with the edit its `suggestions` hold.";

/// `answer`, saying in `next` to apply its notes, when it has any: its
/// own next step first, when it has one. A writer told only "make the
/// suggested edits" left the notes beside them untouched.
fn notes_next(mut answer: Value) -> Value {
    if answer.get("notes").is_none() {
        return answer;
    }
    let next = match answer["next"].as_str() {
        Some(next) => format!("{next}{ALSO_NOTES}"),
        None => APPLY_NOTES.to_owned(),
    };
    answer["next"] = json!(next);
    answer
}

/// What a panel spec in `args` checks to: the panel it is, its problems
/// and its notes.
fn check_panel(run: &Run, args: &Value) -> Result<Checked, PanelError> {
    let args::PanelSpecText { spec: text } = args::parse(args)?;
    // A spec that isn't even a panel file is refused with the fix too.
    let file = polywright_core::panel::from_text(&text).map_err(|error| {
        let error = PanelError::new(ErrorCode::ParseError, error.to_string());
        coach(None, vec![error]).remove(0)
    })?;
    let errors = match panel_spec::yaml::parse_panel(&text) {
        Ok(spec) => {
            let agents = crate::known_agents::agents_at(&run.store.root().unwrap_or_default());
            let model = crate::known_agents::KnownAgents::new(&run.store, agents);
            let options = panel_spec::ValidateOptions::default();
            let mut found = panel_spec::validate_all(&spec, &Catalog::builtin(), &model, &options);
            found.extend(crate::apply_buttons::notes(&spec, &run.store));
            coach(Some(&spec), found)
        }
        Err(error) => coach(None, vec![error]),
    };
    let (errors, notes) = errors.into_iter().partition(PanelError::is_error);
    Ok(Checked {
        file,
        errors,
        notes,
    })
}

/// What the run at `desk` may do, which both what the server lists and
/// what it answers follow: a slice run replaces its selection, a panel
/// designer's writes its panels, a run that may change nothing only reads
/// (a read-only specialist's), and any other proposes.
fn access(desk: &RunDesk) -> Access {
    if desk.slice.is_some() {
        return Access::Slice;
    }
    if designs(desk) {
        return Access::Design;
    }
    match desk.scope == polywright_context::RunScope::default() {
        true => Access::Read,
        false => Access::Propose,
    }
}

/// Whether `desk` is a panel designer's: it may write panels.
fn designs(desk: &RunDesk) -> bool {
    !desk.panels.is_empty() || desk.new_panels > 0
}

/// Where the run's panels are kept.
fn storage(desk: &RunDesk) -> PanelStorage {
    match desk.local_panels {
        true => PanelStorage::Local,
        false => PanelStorage::Committed,
    }
}

/// The run's copy of the project, which its panels are written in.
fn copy(run: &Run) -> Result<&Path, PanelError> {
    run.desk.workspace.as_deref().ok_or_else(|| {
        PanelError::new(
            ErrorCode::MutationNotPermitted,
            "this run has no copy of the project to write panels in",
        )
    })
}

/// The ids of the panels in `root`'s panel folders.
fn panel_ids(root: &Path) -> std::collections::BTreeSet<String> {
    polywright_core::panel::read_panels(root)
        .into_iter()
        .filter_map(|(_, panel)| panel.ok().map(|panel| panel.id))
        .collect()
}

/// Why the run may not write the panel `id` into `copy`, or `None` when it
/// may: one its desk names, or a new one (no panel of the project's) while
/// it has written fewer new ones than its desk allows.
fn may_write(run: &Run, copy: &Path, id: &str) -> Option<PanelError> {
    if run.desk.panels.iter().any(|panel| panel == id) {
        return None;
    }
    let existing = panel_ids(&run.store.root().unwrap_or_default());
    let new: std::collections::BTreeSet<String> = panel_ids(copy)
        .into_iter()
        .filter(|panel| !existing.contains(panel) && !run.desk.panels.contains(panel))
        .collect();
    let room = new.contains(id) || new.len() < run.desk.new_panels;
    if !existing.contains(id) && room {
        return None;
    }
    let why = match existing.contains(id) {
        true => format!("this run may not change the panel {id}"),
        false => format!(
            "this run may write at most {} new panels, and has written {}",
            run.desk.new_panels,
            new.len()
        ),
    };
    Some(
        PanelError::new(ErrorCode::OutOfScope, why)
            .expected(format!("one of {:?}, or a new panel", run.desk.panels))
            .actual(id.to_owned()),
    )
}

/// write_panel_spec: a clean spec for one of the run's panels, written in
/// its copy of the project.
fn write_panel(run: &Run, args: &Value) -> Result<Value, PanelError> {
    let Checked {
        file,
        errors,
        notes,
    } = check_panel(run, args)?;
    let root = copy(run)?;
    if let Some(refused) = may_write(run, root, &file.id) {
        return Err(refused);
    }
    if !errors.is_empty() {
        // Nothing was written: an error, so no writer takes it for a panel.
        let mut answer = json!({"written": false, "errors": errors});
        with_notes(&mut answer, notes);
        let answer = Rounds::new(run.staged.dir()).answer(&file.id, answer, false);
        return Ok(text(notes_next(answer).to_string(), true));
    }
    let path =
        polywright_core::panel::write_panel(root, storage(&run.desk), &file).map_err(failed)?;
    written::mark(run.staged.dir(), &file.id);
    let shown = path
        .strip_prefix(root)
        .unwrap_or(&path)
        .display()
        .to_string();
    let mut answer = json!({"written": true, "path": shown});
    with_notes(&mut answer, notes);
    // Written just now: gone since, it reads as nothing a look judged.
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    with_look(&mut answer, root, &file.id, &text);
    Ok(answered(notes_next(answer)))
}

/// look_panel: have the panel the run wrote drawn and judged, and wait up
/// to `wait` for the verdict ([`look_desk::ask`]). A panel judged once
/// already is not looked at again.
fn look_panel(run: &Run, args: &Value, wait: std::time::Duration) -> Result<Value, PanelError> {
    let args::Look { panel: id, brief } = args::parse(args)?;
    if !polywright_core::panel::valid_panel_id(&id) {
        return Err(PanelError::new(
            ErrorCode::SchemaViolation,
            format!("{id:?} is not a panel id"),
        ));
    }
    let root = copy(run)?;
    let path = polywright_core::panel::panel_path(root, storage(&run.desk), &id);
    let text = std::fs::read_to_string(&path).map_err(|_| {
        PanelError::new(
            ErrorCode::BindingUnresolvable,
            format!("there is no panel {id} written yet: write it with write_panel_spec first"),
        )
    })?;
    let file = polywright_core::panel::from_text(&text)
        .map_err(|error| PanelError::new(ErrorCode::ParseError, error.to_string()))?;
    let request = LookRequest {
        hash: panel_hash(&text),
        title: file.title,
        description: file.description,
        brief,
        round: 0,
        repairing: Vec::new(),
    };
    Ok(match look_desk::ask(root, &id, &request, wait, LOOK_POLL) {
        Looked::Skipped => {
            let mut answer = json!({"looked": false, "why": LOOKED_ENOUGH});
            if let Some(left) = look_desk::unrepaired(root, &id) {
                answer["flagged"] = json!(left);
                answer["next"] = json!(FLAGGED);
            }
            answered(answer)
        }
        Looked::Verdict(verdict) => {
            let required = verdict.problems.clone();
            let mut answer = json!(verdict);
            if !required.is_empty() {
                answer["required"] = json!(required);
                answer["next"] = json!(REPAIR_FIRST);
            }
            answered(answer)
        }
    })
}

/// What a look that found problems says to do next.
pub(crate) const REPAIR_FIRST: &str = "Required before you submit: make each change in \
    `required`, write the panel again with items__write_panel_spec, then call \
    items__look_panel once more. That look checks each of them again: the panel counts as \
    repaired only when it finds them gone. A panel submitted with them is added flagged as \
    unrepaired.";

/// What a write says when the panel it wrote is still the one a look found
/// problems in.
pub(crate) const STILL_BLOCKED: &str = "This is still the panel the look found problems in: \
    make each change in `required` and write it again before you submit.";

/// What a write says once a panel a look found problems in is written
/// again, and may be looked at once more.
pub(crate) const LOOK_AGAIN: &str = "Written again after its look: call items__look_panel once \
    more. It checks each problem in `repaired` again, and the panel counts as repaired only \
    when none is left.";

/// What a write says once a panel's looks are spent and its last one found
/// problems.
pub(crate) const FLAGGED: &str = "Its looks are spent: the problems in `flagged` stay with the \
    panel, which is added flagged as unrepaired. Submit it.";

/// What a look at a panel whose looks are spent says.
pub(crate) const LOOKED_ENOUGH: &str = "it was looked at as often as a panel is";

/// `answer`, a clean write of the panel `id` in `root` as `text`, with what
/// its looks asked: the problems still required when this is the file a
/// look judged; the ones to check with one more look when its look found
/// some and may look again; else what stays flagged.
fn with_look(answer: &mut Value, root: &Path, id: &str, text: &str) {
    let Some(verdict) = look_desk::read_verdict(root, id) else {
        return;
    };
    let Some(left) = verdict.left() else {
        return;
    };
    if verdict.hash == panel_hash(text) {
        answer["required"] = json!(left);
        answer["next"] = json!(STILL_BLOCKED);
        return;
    }
    let again =
        verdict.judged == look_desk::Judged::Repair && verdict.round.max(1) < look_desk::MOST_LOOKS;
    match again {
        true => {
            answer["repaired"] = json!(left);
            answer["next"] = json!(LOOK_AGAIN);
        }
        false => {
            answer["flagged"] = json!(left);
            answer["next"] = json!(FLAGGED);
        }
    }
}

mod args;
mod join;
mod model;
mod parts;
mod specs;
mod written;
pub(crate) use join::{JOIN_TOOL, JOINED};
pub use specs::{is_read_tool, is_two_way_tool, launch_allows};
pub use written::{NoPlan, left_out_of, no_plan_of, reported_of, was_written};

#[cfg(test)]
pub(crate) mod tests;
