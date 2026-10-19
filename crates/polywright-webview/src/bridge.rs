//! `window.polywright`: what a page asks of the app, and the checks each
//! request passes on the host side before anything reaches the project.
//!
//! The page posts JSON through the webview's IPC channel:
//!
//! - a call, `{"id": 7, "method": "readFile", "params": {"path": "…"}}`,
//!   answered by `window.__polywright_host.resolve({"id": 7, "ok": …})`;
//! - an event, `{"event": "ready", "detail": {…}}`, which is not answered.
//!
//! | Method | Params | What the host checks |
//! |---|---|---|
//! | `theme` | none | answered by the host |
//! | `readFile` | `path` | declared in `capabilities.files` (a path or a glob) |
//! | `data` | none | none: the panel's own `data.json` |
//! | `setData` | `value` | at most 1 MB as JSON |
//! | `ask` | `text` | not blank, at most [`MAX_ASK`] characters, one per [`ASK_EVERY`] seconds |
//! | `openFile` | `path` | a project path (it opens in PolyWright's editor, never run) |
//! | `openPanel` | `id` | a panel id |
//! | `select` | `part` | a name of at most [`MAX_PART`] characters, or `null` |
//!
//! `listFiles()` and `fileUrl(path)` need no message: the page reads
//! `polywright://project/`, which serves only what it declared.
//!
//! Anything else (an unknown method, a missing or mistyped parameter, a
//! message that is not JSON or is larger than [`MAX_MESSAGE`]) is refused.

use polywright_a2ui::web::{declares, is_panel_id, project_path_error};
use serde_json::{Value, json};

use crate::{Source, WebPage};

/// The largest message a page may post, in bytes.
pub const MAX_MESSAGE: usize = 2 * 1024 * 1024;

/// The most `setData` stores, as JSON, in bytes.
pub const MAX_DATA: usize = 1024 * 1024;

/// The longest question `ask` sends, in characters.
pub const MAX_ASK: usize = 4000;

/// The longest part name `select` takes, in characters.
pub const MAX_PART: usize = 200;

/// The fewest seconds between two questions from one view.
pub const ASK_EVERY: f64 = 2.0;

/// What the bridge offers, for messages.
const METHODS: &str = "theme, readFile, data, setData, ask, openFile, openPanel, select";

/// A request the host checked, for the shell to carry out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelCall {
    /// Read a declared project file as text.
    ReadFile(String),
    /// Read the panel's own data.
    Data,
    /// Replace the panel's own data.
    SetData(Value),
    /// Ask the Project Agent, as the panel's ask bar does.
    Ask(String),
    /// Open a project file in PolyWright's editor.
    OpenFile(String),
    /// Show another panel.
    OpenPanel(String),
    /// A part of the view was selected, or none was.
    Select(Option<String>),
}

/// A checked request from a view's page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelRequest {
    /// The view: its instance key.
    pub key: String,
    /// The panel it is in.
    pub panel: String,
    /// The panel's folder, for its data, when its page is the panel's own.
    pub folder: Option<String>,
    /// The page's id for it.
    pub id: u64,
    /// What it asks.
    pub call: PanelCall,
}

impl PanelRequest {
    /// The reply to this request.
    pub fn reply(&self, result: Result<Value, String>) -> PanelReply {
        PanelReply {
            key: self.key.clone(),
            id: self.id,
            result,
        }
    }
}

/// The answer to a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelReply {
    /// The view: its instance key.
    pub key: String,
    /// The page's id for the request.
    pub id: u64,
    /// The value, or why there is none.
    pub result: Result<Value, String>,
}

impl PanelReply {
    /// The script that hands the reply to the page.
    pub fn script(&self) -> String {
        let message = match &self.result {
            Ok(value) => json!({"id": self.id, "ok": true, "value": value}),
            Err(error) => json!({"id": self.id, "ok": false, "error": error}),
        };
        format!("window.__polywright_host&&window.__polywright_host.resolve({message});")
    }
}

/// A page said it is ready: what it rendered with, for the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ready {
    /// The view: its instance key.
    pub key: String,
    /// What the page said, such as `{"renderer": "webgl2", "frames": 3}`.
    pub detail: Value,
}

/// A message from a page.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Message {
    /// A call to answer.
    Call {
        /// Its id.
        id: u64,
        /// The method.
        method: String,
        /// Its parameters (`null` when there are none).
        params: Value,
    },
    /// Something that happened in the page.
    Event {
        /// What: `hello`, `focus`, `blur` or `ready`.
        name: String,
        /// About it.
        detail: Value,
    },
}

/// Why a message is not one: with the call's id when it has one, so the
/// page can be told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Unreadable {
    /// The call's id, if the message had one.
    pub(crate) id: Option<u64>,
    /// Why.
    pub(crate) why: String,
}

/// Read a page's message.
pub(crate) fn parse(body: &str) -> Result<Message, Unreadable> {
    let unreadable = |id, why: String| Unreadable { id, why };
    if body.len() > MAX_MESSAGE {
        return Err(unreadable(
            None,
            format!("a message is larger than {MAX_MESSAGE} bytes"),
        ));
    }
    let value: Value = serde_json::from_str(body)
        .map_err(|e| unreadable(None, format!("a message isn't JSON: {e}")))?;
    if let Some(name) = value.get("event").and_then(Value::as_str) {
        return Ok(Message::Event {
            name: name.to_owned(),
            detail: value.get("detail").cloned().unwrap_or(Value::Null),
        });
    }
    let id = value
        .get("id")
        .and_then(Value::as_u64)
        .ok_or_else(|| unreadable(None, "a call has no numeric \"id\"".to_owned()))?;
    let method = value
        .get("method")
        .and_then(Value::as_str)
        .ok_or_else(|| unreadable(Some(id), "a call has no \"method\"".to_owned()))?;
    Ok(Message::Call {
        id,
        method: method.to_owned(),
        params: value.get("params").cloned().unwrap_or(Value::Null),
    })
}

/// What a checked call needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Checked {
    /// The theme, which the host has.
    Theme,
    /// Something the shell does.
    Forward(PanelCall),
}

/// Check `method` with `params` against what `page` declared.
pub(crate) fn check(page: &WebPage, method: &str, params: &Value) -> Result<Checked, String> {
    let text = |name: &str| {
        params
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| format!("{method} needs a \"{name}\" string"))
    };
    let call = match method {
        "theme" => return Ok(Checked::Theme),
        "readFile" => {
            let path = text("path")?;
            if !declares(&page.files, &path) {
                return Err(format!(
                    "readFile can read only the files this view declares in \
                     capabilities.files, and {path} isn't one"
                ));
            }
            PanelCall::ReadFile(path)
        }
        "data" | "setData" if !matches!(page.source, Source::Panel { .. }) => {
            return Err(format!("{method} is for a panel's own pages"));
        }
        "data" => PanelCall::Data,
        "setData" => {
            let value = params.get("value").cloned().unwrap_or(Value::Null);
            if value.to_string().len() > MAX_DATA {
                return Err("setData takes at most 1 MB of JSON".to_owned());
            }
            PanelCall::SetData(value)
        }
        "ask" => {
            let question = text("text")?;
            if question.trim().is_empty() {
                return Err("ask needs a question".to_owned());
            }
            if question.chars().count() > MAX_ASK {
                return Err(format!("ask takes at most {MAX_ASK} characters"));
            }
            PanelCall::Ask(question.trim().to_owned())
        }
        "openFile" => {
            let path = text("path")?;
            if let Some(why) = project_path_error(&path) {
                return Err(format!("openFile can't open it: {why}"));
            }
            PanelCall::OpenFile(path)
        }
        "openPanel" => {
            let id = text("id")?;
            if !is_panel_id(&id) {
                return Err(format!("openPanel needs a panel id; {id:?} isn't one"));
            }
            PanelCall::OpenPanel(id)
        }
        "select" => match params.get("part") {
            None | Some(Value::Null) => PanelCall::Select(None),
            Some(Value::String(part)) if part.chars().count() <= MAX_PART => {
                PanelCall::Select(Some(part.clone()))
            }
            Some(_) => {
                return Err(format!(
                    "select needs a part name of at most {MAX_PART} characters, or null"
                ));
            }
        },
        other => {
            return Err(format!(
                "the bridge has no method {other:?}; it offers {METHODS}"
            ));
        }
    };
    Ok(Checked::Forward(call))
}

#[cfg(test)]
mod tests;
