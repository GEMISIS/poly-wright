//! The `mermaid-to-graph` builtin: a Mermaid flowchart read by
//! [`pipeui_graph::Graph::from_mermaid`], emitted as `graph+json`.

use pipeui_graph::Graph;
use serde_json::Value;

use super::{emit, fail, single};
use crate::host::{
    CancelToken, Named, Transform, TransformCall, TransformError, TransformErrorKind,
};
use crate::mime::Mime;

/// Mermaid source text.
pub(super) const MERMAID: &str = "text/vnd.mermaid";

/// `mermaid-to-graph`.
pub(super) struct MermaidToGraph {
    /// The output port and type.
    pub(super) out: (String, Mime),
}

impl Transform for MermaidToGraph {
    fn run(&mut self, call: TransformCall, _: &CancelToken) -> Result<Vec<Named>, TransformError> {
        let text = match single(call)? {
            Value::String(text) => text,
            other => {
                return Err(fail(
                    TransformErrorKind::Runtime,
                    format!(
                        "mermaid-to-graph needs Mermaid text, not {}",
                        crate::pointer::describe(&other)
                    ),
                ));
            }
        };
        let graph = Graph::from_mermaid(&text).map_err(|why| {
            fail(
                TransformErrorKind::Runtime,
                format!("the Mermaid doesn't read: {why}"),
            )
        })?;
        let value = serde_json::to_value(&graph).unwrap_or(Value::Null);
        Ok(vec![emit(&self.out.0, &self.out.1, &value)])
    }
}
