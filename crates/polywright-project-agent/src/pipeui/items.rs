//! The project's items in panels ([`polywright_core::pipe_items`]): the
//! `items` source, read from the items' records and kept current as they
//! or their parts' files change, and the `item_update`, `item_create`,
//! `item_delete` and `dispatch` sinks, each change checked against the
//! project's kinds. The driver has already asked about a sink that asks
//! first (`item_delete` always, `dispatch` as the autonomy setting says)
//! by the time a value reaches it here.
//!
//! An `item_update` or `item_delete` bound to the panel's open item (its
//! `subject`, from the selection builtin) changes that item alone: a value
//! for any other is refused ([`pipe_items::for_subject`]).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use chrono::Utc;
use pipeui_core::host::{
    ChangeKind, ChangeSink, FileChange, HostCall, HostNodes, HostOutput, Named, PortError,
    PortErrorKind, Subscription,
};
use pipeui_core::mime::Mime;
use pipeui_core::payload::Payload;
use pipeui_core::wellknown::{STATUS, SUBJECT_PARAM, Subject};
use polywright_core::item::{ItemRecord, PartRef, PartStatus};
use polywright_core::kind::KindCatalog;
use polywright_core::pipe_items::{
    self, Dispatch, ITEM, ITEMS, ItemNew, ItemPatch, ItemView, PartTarget, PartWrite,
};
use polywright_core::pipe_status::{AgentStatus, DispatchState};
use polywright_core::store::{ITEMS_DIR, ItemStore};
use polywright_core::{MARKER_DIR, pipe_catalog};
use serde_json::{Map, Value, json};
use tokio::runtime::Handle;

use super::status::{Dispatched, StatusHub};
use super::watch::HubWatcher;

/// A panel's `dispatch`, once allowed: the agent, what the sink says about
/// it, and what reached it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PanelDispatch {
    /// The agent, by id.
    pub(crate) agent: String,
    /// What the task is called, when the sink says.
    pub(crate) title: Option<String>,
    /// What the sink asks the agent, besides the items.
    pub(crate) prompt: Option<String>,
    /// The items, and what this value asks.
    pub(crate) request: Dispatch,
}

/// What the item sinks and the `agent_status` source need from the
/// service.
pub(crate) trait ItemHost: Send + Sync {
    /// Start `dispatch` from the panel `panel` as a task, unless one on
    /// the same items is going: what it came to, or why it can't start.
    fn dispatch(&self, panel: &str, dispatch: PanelDispatch) -> Result<Dispatched, String>;

    /// How the agent `agent` stands now.
    fn agent_status(&self, agent: &str) -> AgentStatus;
}

/// The project's items as pipeui's host sources and sinks.
pub(crate) struct PolyItems {
    /// The project root.
    pub(crate) root: PathBuf,
    /// The items' records and the project's kinds.
    pub(crate) store: Arc<dyn ItemStore>,
    /// The project's watch.
    pub(crate) watcher: HubWatcher,
    /// Where a source's first read runs.
    pub(crate) runtime: Handle,
    /// The service, for `dispatch` and `agent_status`.
    pub(crate) host: Arc<dyn ItemHost>,
    /// The live `agent_status` sources.
    pub(crate) statuses: Arc<StatusHub>,
    /// The part each `item_part` sink saves, by panel and node, once told.
    pub(crate) targets: Mutex<BTreeMap<(String, String), PartTarget>>,
    /// The item open in the panel for each sink bound to one, by panel and
    /// node: `None` while nothing is open.
    pub(crate) subjects: Mutex<BTreeMap<(String, String), Option<String>>>,
}

/// How a part's file compares with its record, by its size alone, so no
/// file is read whole each time the items are: gone, a different size, or
/// as recorded.
pub(crate) fn part_status(root: &Path, part: &PartRef) -> PartStatus {
    match root.join(part.path.as_str()).metadata() {
        Err(_) => PartStatus::Missing,
        Ok(meta) if meta.len() != part.blob.size => PartStatus::Changed {
            sha256: String::new(),
        },
        Ok(_) => PartStatus::Present,
    }
}

/// A refusal of what reached a sink, or of a node's fields.
fn invalid(message: impl Into<String>) -> PortError {
    PortError::new(PortErrorKind::Invalid, message)
}

/// The text field `field` of `call`'s node, when it has one.
fn text<'a>(call: &'a HostCall, field: &str) -> Option<&'a str> {
    call.config.get(field).and_then(Value::as_str)
}

/// The text field `field` `call`'s node needs.
fn needed<'a>(call: &'a HostCall, field: &str) -> Result<&'a str, PortError> {
    text(call, field).ok_or_else(|| invalid(format!("{} needs {field:?}", call.node)))
}

/// What reached a sink, as JSON: its JSON, or its text as a string.
fn json_of(payload: &Payload) -> Result<Value, PortError> {
    let read = match payload.mime.is_json() {
        true => payload.as_json().map_err(|e| e.to_string()),
        false => payload
            .as_text()
            .map(|text| Value::String(text.to_owned()))
            .map_err(|e| e.to_string()),
    };
    read.map_err(invalid)
}

/// `value` as a payload of the well-known `mime`.
fn typed(mime: &str, value: &Value) -> Payload {
    Payload::json_as(Mime::parse(mime).expect("PolyWright's types parse"), value)
}

impl PolyItems {
    /// The project's kinds; those that can't be used are left out.
    fn kinds(&self) -> Result<KindCatalog, PortError> {
        let kinds = self
            .store
            .load_kinds()
            .map_err(|e| invalid(e.to_string()))?;
        Ok(KindCatalog::with_project(kinds).0)
    }

    /// `record` on the port `port`, as the item it now is.
    fn item(&self, port: &str, record: &ItemRecord) -> Named {
        let view = ItemView::of(record, &|part| part_status(&self.root, part));
        let value = serde_json::to_value(view).unwrap_or_default();
        Named {
            port: port.to_owned(),
            payload: typed(ITEM, &value),
        }
    }

    /// Start the `agent_status` source `call`: its agent's status now, from
    /// a thread of its own, then again whenever it changes.
    fn agent_status(
        &self,
        call: &HostCall,
        output: HostOutput,
    ) -> Result<Box<dyn Subscription>, PortError> {
        let agent = needed(call, "agent")?;
        let (subscription, watch) = self.statuses.watch(agent, output);
        let host = Arc::clone(&self.host);
        self.runtime.spawn_blocking(move || {
            let status = host.agent_status(watch.agent());
            watch.first(status);
        });
        Ok(subscription)
    }

    /// Refuse a change to the item `key` from the sink `call` when it is
    /// bound to the panel's open item and that is another.
    /// A sink whose `subject` is piped is closed until the first one
    /// arrives.
    fn for_subject(&self, call: &HostCall, key: &str) -> Result<(), PortError> {
        let at = (call.panel.clone(), call.node.clone());
        let subjects = lock(&self.subjects);
        let wired = call.bound.iter().any(|port| port == "subject");
        let open = match subjects.get(&at) {
            Some(open) => Some(open.as_deref()),
            None => wired.then_some(None),
        };
        pipe_items::for_subject(open, key).map_err(invalid)
    }

    /// The panel `panel` (re)opened: its sinks forget the item it had open
    /// and the part they saved, until it says again.
    fn forget(&self, panel: &str) {
        lock(&self.subjects).retain(|(at, _), _| at != panel);
        lock(&self.targets).retain(|(at, _), _| at != panel);
    }

    /// Act on `value` for the item sink `call`.
    fn act(&self, call: &HostCall, value: Value) -> Result<Vec<Named>, PortError> {
        let of = text(call, "of");
        let store = self.store.as_ref();
        match call.kind.as_str() {
            "item_update" => {
                let patch: ItemPatch =
                    serde_json::from_value(value).map_err(|e| invalid(e.to_string()))?;
                self.for_subject(call, &patch.key)?;
                let saved = pipe_items::update(store, &self.kinds()?, &patch, of, Utc::now())
                    .map_err(invalid)?;
                Ok(vec![self.item("updated", &saved)])
            }
            "item_create" => {
                let new: ItemNew =
                    serde_json::from_value(value).map_err(|e| invalid(e.to_string()))?;
                let kind = needed(call, "of")?;
                let made = pipe_items::create(store, &self.kinds()?, kind, &new, Utc::now())
                    .map_err(invalid)?;
                Ok(vec![self.item("created", &made)])
            }
            "item_delete" => {
                let key = pipe_items::delete_key(&value).map_err(invalid)?;
                self.for_subject(call, &key)?;
                let gone = pipe_items::delete(store, &key, of).map_err(invalid)?;
                Ok(vec![self.item("deleted", &gone)])
            }
            "dispatch" => self.dispatch(call, &value),
            other => Err(PortError::new(
                PortErrorKind::Unsupported,
                format!("PolyWright has no {other} sink"),
            )),
        }
    }

    /// Start the `dispatch` sink `call`'s agent on what `value` names: the
    /// task it started and its state, or, when a run on the same items is
    /// going or the agent can't start, why not on `error` and its state.
    fn dispatch(&self, call: &HostCall, value: &Value) -> Result<Vec<Named>, PortError> {
        let dispatch = PanelDispatch {
            agent: needed(call, "agent")?.to_owned(),
            title: text(call, "title").map(str::to_owned),
            prompt: text(call, "prompt").map(str::to_owned),
            request: pipe_items::dispatch(value).map_err(invalid)?,
        };
        let agent = dispatch.agent.clone();
        let on = match dispatch.request.items.is_empty() {
            true => ("", ""),
            false => (" on these items", " on them"),
        };
        let (state, error) = match self.host.dispatch(&call.panel, dispatch) {
            Ok(Dispatched::Started(task, title)) => {
                let state = DispatchState {
                    started: true,
                    busy: true,
                    task: Some(task.0.clone()),
                    message: format!("Started {title}"),
                };
                let started = Named {
                    port: "started".to_owned(),
                    payload: Payload::json(&json!({"task": task.0, "title": title})),
                };
                return Ok(vec![started, dispatch_state(&state)]);
            }
            Ok(Dispatched::Going(task, title)) => {
                let why = format!(
                    "{title} is still going{}: wait for it to finish, or stop it, before \
                     starting {agent}{} again.",
                    on.0, on.1
                );
                let state = DispatchState {
                    started: false,
                    busy: true,
                    task: Some(task.0),
                    message: why.clone(),
                };
                (state, why)
            }
            Err(why) => {
                let state = DispatchState {
                    started: false,
                    busy: false,
                    task: None,
                    message: why.clone(),
                };
                (state, why)
            }
        };
        let error = Named {
            port: "error".to_owned(),
            payload: Payload::text(&error),
        };
        Ok(vec![dispatch_state(&state), error])
    }
}

/// `state` on a `dispatch` sink's `state` port, as a status.
fn dispatch_state(state: &DispatchState) -> Named {
    let badge = serde_json::to_value(state.badge()).unwrap_or_default();
    Named {
        port: "state".to_owned(),
        payload: typed(STATUS, &badge),
    }
}

/// One `items` source: what it reads, and where it delivers.
struct Reader {
    /// The project root.
    root: PathBuf,
    /// The items' records.
    store: Arc<dyn ItemStore>,
    /// The kind it lists.
    kind: String,
    /// What it keeps.
    query: Option<Map<String, Value>>,
    /// Where its values go.
    output: HostOutput,
    /// Its items' records' folder, `.polywright/items/<kind>/`.
    records: String,
    /// Its items' parts' files, as last read.
    parts: Mutex<BTreeSet<String>>,
    /// Held across a read and its delivery, so the last delivery is of
    /// the last read.
    reading: Mutex<()>,
    /// Cleared when the subscription ends.
    live: AtomicBool,
}

impl Reader {
    /// Read the items and deliver them.
    fn read(&self) {
        let _reading = self.reading.lock().unwrap_or_else(PoisonError::into_inner);
        if !self.live.load(Ordering::SeqCst) {
            return;
        }
        let status = |part: &PartRef| part_status(&self.root, part);
        let read = pipe_items::read(
            self.store.as_ref(),
            &self.kind,
            self.query.as_ref(),
            &status,
        );
        match read {
            Ok(items) => {
                *self.parts.lock().unwrap_or_else(PoisonError::into_inner) = items
                    .items
                    .iter()
                    .flat_map(|item| item.parts.iter().map(|part| part.path.clone()))
                    .collect();
                let value = serde_json::to_value(items).unwrap_or_default();
                (self.output)(Ok(vec![Named {
                    port: "value".to_owned(),
                    payload: typed(ITEMS, &value),
                }]));
            }
            Err(why) => (self.output)(Err(PortError::new(PortErrorKind::Io, why))),
        }
    }

    /// Whether `changes` touch the items: one of their records, or one of
    /// their parts' files (where it is, or where it was).
    fn touched(&self, changes: &[FileChange]) -> bool {
        let parts = self.parts.lock().unwrap_or_else(PoisonError::into_inner);
        let ours = |path: &str| path.starts_with(&self.records) || parts.contains(path);
        changes.iter().any(|change| {
            ours(change.path.as_str())
                || matches!(&change.kind, ChangeKind::Renamed { from } if ours(from.as_str()))
        })
    }
}

/// A live `items` source.
struct Items {
    /// Its watch of the project.
    watch: Box<dyn Subscription>,
    /// What it reads.
    reader: Arc<Reader>,
}

impl Subscription for Items {
    fn cancel(&self) {
        self.reader.live.store(false, Ordering::SeqCst);
        self.watch.cancel();
    }
}

impl HostNodes for PolyItems {
    fn subscribe(
        &self,
        call: &HostCall,
        output: HostOutput,
    ) -> Result<Box<dyn Subscription>, PortError> {
        if call.kind == "agent_status" {
            return self.agent_status(call, output);
        }
        self.forget(&call.panel);
        let kind = needed(call, "of")?.to_owned();
        let query = match call.config.get("query") {
            None => None,
            Some(Value::Object(query)) => Some(query.clone()),
            Some(_) => return Err(invalid(format!("{}'s query is an object", call.node))),
        };
        let records = format!("{MARKER_DIR}/{ITEMS_DIR}/{kind}/");
        let globs = vec![format!("{records}*.toml"), "**".to_owned()];
        let reader = Arc::new(Reader {
            root: self.root.clone(),
            store: Arc::clone(&self.store),
            kind,
            query,
            output,
            records,
            parts: Mutex::default(),
            reading: Mutex::new(()),
            live: AtomicBool::new(true),
        });
        let watching = Arc::clone(&reader);
        let sink: ChangeSink = Arc::new(move |changes| {
            if watching.touched(&changes) {
                watching.read();
            }
        });
        let watch = self.watcher.watch_owned(&globs, sink);
        let first = Arc::clone(&reader);
        self.runtime.spawn_blocking(move || first.read());
        Ok(Box::new(Items { watch, reader }))
    }

    fn send(&self, call: &HostCall, input: &Named) -> Result<Vec<Named>, PortError> {
        // The engine never sends one; this holds even if one did.
        if !call.by_user && pipe_catalog::user_only(&call.kind, &input.port) {
            return Err(on_its_own(call));
        }
        if call.kind == "item_part" {
            return self.part(call, input);
        }
        let value = json_of(&input.payload)?;
        if input.port == "subject" {
            let open = Subject::of(&value).map(|subject| subject.key);
            lock(&self.subjects).insert((call.panel.clone(), call.node.clone()), open);
            return Ok(Vec::new());
        }
        self.act(call, value)
    }
}

impl PolyItems {
    /// Act for the `item_part` sink `call` on `input`: a part to edit,
    /// remembered for the sink, its JSON file's content sent back; or an
    /// editor's save, written as that part's file and recorded.
    fn part(&self, call: &HostCall, input: &Named) -> Result<Vec<Named>, PortError> {
        let at = (call.panel.clone(), call.node.clone());
        let kinds = self.kinds()?;
        let store = self.store.as_ref();
        if input.port == "target" {
            // The item it had is forgotten first: a target that can't be
            // read leaves nothing to save into, never the last item.
            lock(&self.targets).remove(&at);
            let value = json_of(&input.payload)?;
            // Nothing picked (no items yet, or the pick cleared): the sink
            // waits for an item, with nothing to show.
            if nothing_picked(&value) {
                return Ok(Vec::new());
            }
            let mut target = pipe_items::part_target(&value).map_err(invalid)?;
            if target.slot.is_none() {
                target.slot = text(call, "slot").map(str::to_owned);
            }
            let read =
                pipe_items::read_part(store, &kinds, &self.root, &target).map_err(invalid)?;
            let text = pipe_items::part_is_text(&kinds, &target);
            lock(&self.targets).insert(at, target);
            let content = read.map(|bytes| part_content(&bytes, text));
            return Ok(content.into_iter().collect());
        }
        let target = lock(&self.targets).get(&at).cloned().ok_or_else(|| {
            invalid("pick the item first: nothing told this sink which item's file it saves")
        })?;
        // An editor's save names the item it was made on: one for another
        // item than the sink's is refused.
        let made_on = input.payload.mime.param(SUBJECT_PARAM);
        let saves = pipe_items::key_text(&target.key);
        if let Some(made_on) = made_on.filter(|made_on| *made_on != saves) {
            return Err(invalid(format!(
                "this was edited on {made_on}, but this sink now saves {saves}'s file, so \
                 nothing was saved"
            )));
        }
        let write = PartWrite {
            target: &target,
            mime: &input.payload.mime.essence(),
            bytes: &input.payload.data,
        };
        let of = text(call, "of");
        let saved = pipe_items::write_part(store, &kinds, &self.root, write, of, Utc::now())
            .map_err(invalid)?;
        Ok(vec![self.item("written", &saved)])
    }
}

/// What an `item_part` sink sends of its part's file `bytes` as
/// `content`: a `text` part's (a chapter's markdown script) as text, any
/// other's as JSON. A JSON part's file that isn't JSON, or a text part's
/// that isn't UTF-8, comes back as null, so the editor never keeps the
/// last item's document under this one's name; no file sends nothing, and
/// the editor starts a new document.
pub(crate) fn part_content(bytes: &[u8], text: bool) -> Named {
    let written = text.then(|| std::str::from_utf8(bytes).ok()).flatten();
    let payload = match written {
        Some(written) => Payload::text(written),
        None => Payload::json(&serde_json::from_slice::<Value>(bytes).unwrap_or(Value::Null)),
    };
    Named {
        port: "content".to_owned(),
        payload,
    }
}

/// Whether a part sink's `target` names no item, as a selection with
/// nothing picked sends it: null, an empty object, or a null or blank key.
pub(crate) fn nothing_picked(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Object(fields) => match fields.get("key") {
            None => fields.is_empty(),
            Some(Value::Null) => true,
            Some(key) => key.as_str().is_some_and(|key| key.trim().is_empty()),
        },
        _ => false,
    }
}

/// Why the sink `call` refused to act on something the user didn't do:
/// starting an agent or changing items is only ever the user's doing.
pub(crate) fn on_its_own(call: &HostCall) -> PortError {
    let title = text(call, "title").unwrap_or(&call.node);
    let message = format!("This panel tried to set off {title} on its own; PolyWright stopped it.");
    tracing::warn!(panel = %call.panel, node = %call.node, "{message}");
    PortError::new(PortErrorKind::Denied, message)
}

/// Lock `mutex`; a poisoned one is still used.
fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests;
