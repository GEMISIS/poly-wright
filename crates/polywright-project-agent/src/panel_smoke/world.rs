//! The fake host a smoke run uses: the project's items of each kind (or
//! samples made from the kind, for a kind with none yet), the parts an
//! `item_part` sink reads, its agents, and its files.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pipeui_core::host::{HostCall, Named, PortError};
use polywright_core::item::ItemRecord;
use polywright_core::kind::{KindCatalog, KindDef, KindId};
use polywright_core::pipe_items;
use polywright_core::pipe_status::{AgentState, AgentStatus, LastRun};
use polywright_core::store::ItemStore;
use serde_json::{Map, Value, json};

use super::{ReadFile, items_named, status_named};
use super::support::{nothing_picked, part_content, part_status};

/// The most docs [`project_docs`] lists.
const MOST_DOCS: usize = 40;

/// How deep under `docs/` [`project_docs`] looks.
const DOCS_DEPTH: usize = 3;

/// The Markdown docs in `dirs`, by path, sorted, each once: those at their
/// top (a README) and under `docs/`, at most [`MOST_DOCS`].
pub(crate) fn project_docs(dirs: &[&Path]) -> Vec<String> {
    let mut found = std::collections::BTreeSet::new();
    for dir in dirs {
        markdown_in(dir, "", 0, &mut found);
        markdown_in(&dir.join("docs"), "docs/", DOCS_DEPTH, &mut found);
    }
    found.into_iter().take(MOST_DOCS).collect()
}

/// The Markdown files in `dir`, by path after `prefix`, into `found`, and
/// those in its folders `depth` deep.
fn markdown_in(
    dir: &Path,
    prefix: &str,
    depth: usize,
    found: &mut std::collections::BTreeSet<String>,
) {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        if path.is_dir() && depth > 0 && !name.starts_with('.') {
            markdown_in(&path, &format!("{prefix}{name}/"), depth - 1, found);
        } else if path.is_file() && name.to_lowercase().ends_with(".md") {
            found.insert(format!("{prefix}{name}"));
        }
    }
}

/// How many sample items a kind with none gets.
pub(crate) const SAMPLES: usize = 2;

/// What a smoke run's host holds.
#[derive(Clone)]
pub(crate) struct World {
    /// Each kind's items, as an `items` source sends them, by kind.
    items: BTreeMap<String, Value>,
    /// The project's agents and how each stands; `None` when they aren't
    /// known, and then no agent is called missing.
    agents: Option<BTreeMap<String, AgentState>>,
    /// Reads a project file.
    read: ReadFile,
    /// The project's parts, as an `item_part` sink reads them; `None` in a
    /// world of items values alone, where no sink reads a part.
    parts: Option<Arc<Parts>>,
    /// The project's Markdown docs, by path ([`project_docs`]), when its
    /// files are known; `None` in a world that reads no project, where no
    /// file is called missing.
    docs: Option<Arc<[String]>>,
}

/// What an `item_part` sink's part is read from: the project's records, by
/// key, its kinds, and where it is.
struct Parts {
    records: BTreeMap<String, ItemRecord>,
    kinds: KindCatalog,
    root: PathBuf,
}

impl World {
    /// A world of `items` (each kind's items value, by kind), `agents`, and
    /// files read through `read`.
    pub(crate) fn new(
        items: BTreeMap<String, Value>,
        agents: Option<BTreeMap<String, AgentState>>,
        read: ReadFile,
    ) -> Self {
        Self {
            items,
            agents,
            read,
            parts: None,
            docs: None,
        }
    }

    /// This world, knowing the project's files: those in `dirs`, the first
    /// first (a task's workspace, then the project), whose Markdown docs a
    /// view of a missing file is told of.
    pub(crate) fn with_docs(self, dirs: &[&Path]) -> Self {
        Self {
            docs: Some(project_docs(dirs).into()),
            ..self
        }
    }

    /// The project's Markdown docs, by path, when its files are known.
    pub(crate) fn docs(&self) -> Option<&[String]> {
        self.docs.as_deref()
    }

    /// The project at `root` as its store holds it: every kind of `kinds`,
    /// each with its items, or [`SAMPLES`] samples when it has none.
    pub(crate) fn of_project(
        store: &dyn ItemStore,
        root: &Path,
        kinds: &KindCatalog,
        agents: Option<BTreeMap<String, AgentState>>,
        read: ReadFile,
    ) -> Self {
        let status = |part: &_| part_status(root, part);
        let records = kinds
            .kinds()
            .into_iter()
            .filter_map(|kind| KindId::new(kind.id.as_str()).ok())
            .flat_map(|kind| store.load_items(&kind).unwrap_or_default())
            .map(|record| (pipe_items::key_text(&record.key()), record))
            .collect();
        let parts = Parts {
            records,
            kinds: kinds.clone(),
            root: root.to_path_buf(),
        };
        let items = kinds
            .kinds()
            .into_iter()
            .map(|kind| {
                let id = kind.id.as_str();
                let read = pipe_items::read(store, id, None, &status).ok();
                let value = read
                    .filter(|items| !items.items.is_empty())
                    .and_then(|items| serde_json::to_value(items).ok())
                    .unwrap_or_else(|| samples(kind));
                (id.to_owned(), value)
            })
            .collect();
        Self {
            parts: Some(Arc::new(parts)),
            ..Self::new(items, agents, read)
        }
    }

    /// This world with no items of any kind.
    pub(crate) fn emptied(&self) -> Self {
        let items = self
            .items
            .keys()
            .map(|kind| (kind.clone(), json!({"kind": kind, "items": []})))
            .collect();
        Self {
            items,
            ..self.clone()
        }
    }

    /// Whether `agent` is one the project has or is setting up; any agent
    /// is when they aren't known.
    pub(crate) fn has_agent(&self, agent: &str) -> bool {
        self.agents.as_ref().is_none_or(|agents| {
            agents
                .get(agent)
                .is_some_and(|state| matches!(state, AgentState::Ready | AgentState::BeingSetUp))
        })
    }

    /// The agents the project has or is setting up, by id.
    pub(crate) fn agent_names(&self) -> Vec<String> {
        let agents = self.agents.iter().flatten();
        agents
            .filter(|(agent, _)| self.has_agent(agent))
            .map(|(agent, _)| agent.clone())
            .collect()
    }

    /// What the `item_part` sink `call` sends when pointed at `value`: its
    /// part's content, as the window's host reads it; nothing when nothing
    /// is picked, or the project has no such item or part.
    pub(crate) fn part(&self, call: &HostCall, value: Option<&Value>) -> Vec<Named> {
        let read = || {
            let parts = self.parts.as_ref()?;
            let value = value.filter(|value| !nothing_picked(value))?;
            let mut target = pipe_items::part_target(value).ok()?;
            if target.slot.is_none() {
                let slot = call.config.get("slot").and_then(Value::as_str);
                target.slot = slot.map(str::to_owned);
            }
            let record = parts.records.get(&pipe_items::key_text(&target.key))?;
            let bytes = pipe_items::record_part(record, &parts.kinds, &parts.root, &target).ok()?;
            bytes.map(|bytes| (bytes, pipe_items::part_is_text(&parts.kinds, &target)))
        };
        read()
            .map(|(bytes, text)| part_content(&bytes, text))
            .into_iter()
            .collect()
    }

    /// The items of `kind` it holds, as their `items` value lists them;
    /// none for a kind it doesn't hold.
    pub(crate) fn items_of(&self, kind: &str) -> Vec<Value> {
        let items = self.items.get(kind).and_then(|value| value.get("items"));
        items.and_then(Value::as_array).cloned().unwrap_or_default()
    }

    /// The project file at `path`, when there is one.
    pub(crate) fn file(&self, path: &str) -> Option<Arc<[u8]>> {
        (self.read)(path)
    }

    /// What the host source `call` sends first: an `items` source its
    /// kind's items, an `agent_status` source its agent's status.
    pub(crate) fn subscribe(&self, call: &HostCall) -> Result<Vec<Named>, PortError> {
        let named = |field: &str| call.config.get(field).and_then(Value::as_str);
        // PolyWright's catalog has these two host sources and no other.
        if call.kind == "items" {
            let kind = named("of").unwrap_or_default();
            let none = json!({"kind": kind, "items": []});
            return Ok(items_named(self.items.get(kind).unwrap_or(&none)));
        }
        let agent = named("agent").unwrap_or_default();
        let mut status = AgentStatus::missing(agent);
        status.state = match &self.agents {
            Some(agents) => agents.get(agent).copied().unwrap_or(AgentState::Missing),
            None => AgentState::Ready,
        };
        // A task board is shown a run that ended, as items are shown
        // samples, so the panel's use of one is tried.
        status.recent = vec![LastRun {
            task: "sample-1".to_owned(),
            title: "Sample task".to_owned(),
            outcome: "succeeded".to_owned(),
            summary: "Did the sample work.".to_owned(),
            diff: "1 edited".to_owned(),
            areas: vec!["src".to_owned()],
            notes: vec!["A sample note".to_owned()],
            ..LastRun::default()
        }];
        Ok(status_named(&status))
    }
}

impl World {
    /// What the `items` source `call` sends when its items change with
    /// nothing pressed (a task lands, an agent edits one): each item as
    /// [`World::subscribe`] sends it, marked changed.
    pub(crate) fn refreshed(&self, call: &HostCall) -> Vec<Named> {
        let kind = call.config.get("of").and_then(Value::as_str);
        let kind = kind.unwrap_or_default();
        let none = json!({"kind": kind, "items": []});
        let mut value = self.items.get(kind).unwrap_or(&none).clone();
        for item in value["items"].as_array_mut().into_iter().flatten() {
            item["refreshed"] = json!(true);
        }
        items_named(&value)
    }
}

/// [`SAMPLES`] sample items of `kind`, as an `items` source sends them:
/// each field a sample of its type, each part a file of the type its slot
/// takes.
pub(crate) fn samples(kind: &KindDef) -> Value {
    let id = kind.id.as_str();
    let folder = kind
        .layout
        .as_ref()
        .map_or_else(|| id.to_owned(), |layout| layout.folder.clone());
    let properties = kind
        .fields
        .as_ref()
        .and_then(|fields| fields.get("properties"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let items: Vec<Value> = (1..=SAMPLES)
        .map(|n| {
            let item = format!("sample-{n}");
            let fields: Map<String, Value> = properties
                .iter()
                .map(|(name, schema)| (name.clone(), sample_value(name, schema, n)))
                .collect();
            let parts: Vec<Value> = kind
                .parts
                .iter()
                .map(|slot| {
                    let mime = sample_mime(slot.accepts.first().map_or("", String::as_str));
                    json!({
                        "path": format!("{folder}/{item}-{}.{}", slot.name, extension(mime)),
                        "mime": mime,
                        "size": 0,
                        "slot": slot.name,
                        "sha256": "0".repeat(64),
                        "status": "present"
                    })
                })
                .collect();
            json!({
                "key": format!("{id}/{item}"),
                "kind": id,
                "id": item,
                "fields": fields,
                "parts": parts,
                "refs": []
            })
        })
        .collect();
    json!({"kind": id, "items": items})
}

/// A sample of the field `name` of `schema`'s type, the `n`th.
fn sample_value(name: &str, schema: &Value, n: usize) -> Value {
    match schema.get("type").and_then(Value::as_str) {
        Some("number" | "integer") => json!(n),
        Some("boolean") => json!(true),
        Some("array") => json!([]),
        Some("object") => json!({}),
        _ => json!(format!("Sample {name} {n}")),
    }
}

/// A concrete type for a slot that takes `pattern`.
fn sample_mime(pattern: &str) -> &str {
    match pattern.split_once('/') {
        Some(("image", _)) => "image/png",
        Some(("video", _)) => "video/mp4",
        Some(("audio", _)) => "audio/wav",
        Some((_, sub)) if sub != "*" => pattern,
        _ => "application/octet-stream",
    }
}

/// A file extension for `mime`.
fn extension(mime: &str) -> &str {
    match mime {
        "image/png" => "png",
        "video/mp4" => "mp4",
        "audio/wav" => "wav",
        "application/json" => "json",
        "text/markdown" => "md",
        "text/plain" => "txt",
        _ => "bin",
    }
}

/// Where, in a panel builder's workspace, PolyWright leaves the project's
/// agents and how each stands, for the check to tell a missing one.
pub(crate) const AGENTS_FILE: &str = ".polywright/local/panel-check/agents.json";

/// Leave `agents` in the workspace at `work` ([`AGENTS_FILE`]); one that
/// can't be written is only logged, and the check then calls no agent
/// missing.
pub(crate) fn write_agents(work: &std::path::Path, agents: &BTreeMap<String, AgentState>) {
    let file = work.join(AGENTS_FILE);
    let text = serde_json::to_string_pretty(agents).unwrap_or_default();
    let written = file
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&file, text));
    if let Err(error) = written {
        tracing::warn!(%error, "the panel check has no list of the project's agents");
    }
}

/// The agents left in the workspace at `work`, when they were.
pub(crate) fn read_agents(work: &std::path::Path) -> Option<BTreeMap<String, AgentState>> {
    let text = std::fs::read_to_string(work.join(AGENTS_FILE)).ok()?;
    serde_json::from_str(&text).ok()
}
