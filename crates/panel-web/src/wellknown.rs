//! The media types a web view's built-in ports carry: an event a page
//! emits ([`EVENT`]) and a project file handed to a page ([`FILE_REF`],
//! [`FileRef`]).

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Something that happened on a page: `{"type": "ready"}`, a click.
pub const EVENT: &str = "application/vnd.pipeui.event+json";
/// One project file by path, for media `src` ports.
pub const FILE_REF: &str = "application/vnd.pipeui.file-ref+json";

/// The [`EVENT`] value of an event of `kind` with nothing else.
pub fn event(kind: &str) -> Value {
    json!({"type": kind})
}

/// [`FILE_REF`]: one project file.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FileRef {
    /// The project path.
    pub path: String,
    /// Its media type, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
}
