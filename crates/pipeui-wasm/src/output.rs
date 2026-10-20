//! A transform's outputs, checked against its declaration: declared ports
//! only, a type each port accepts, bytes that are what the type says, and
//! within the output caps.

use std::collections::BTreeMap;

use pipeui_core::doc::PortDecl;
use pipeui_core::host::{Named, TransformError, TransformErrorKind};
use pipeui_core::mime::{Mime, MimePattern};
use pipeui_core::payload::Payload;

/// One output as the guest returns it: `(port, mime, bytes)`.
pub type Raw = (String, String, Vec<u8>);

/// The most values one call may return.
pub const MAX_OUTPUTS: usize = 32;

fn output_error(message: String) -> TransformError {
    TransformError::new(TransformErrorKind::Output, message)
}

/// `raw` as payloads on `declared` ports, within `cap` bytes in all.
pub fn check(
    raw: Vec<Raw>,
    declared: &BTreeMap<String, PortDecl>,
    cap: u64,
) -> Result<Vec<Named>, TransformError> {
    if raw.len() > MAX_OUTPUTS {
        return Err(output_error(format!(
            "it returned {} values; one call may return at most {MAX_OUTPUTS}",
            raw.len()
        )));
    }
    let total: u64 = raw.iter().map(|(_, _, bytes)| bytes.len() as u64).sum();
    if total > cap {
        return Err(output_error(format!(
            "it returned {total} bytes; its output limit is {cap} bytes"
        )));
    }
    raw.into_iter()
        .map(|(port, mime, bytes)| one(declared, port, &mime, bytes))
        .collect()
}

/// One output, checked.
fn one(
    declared: &BTreeMap<String, PortDecl>,
    port: String,
    mime: &str,
    bytes: Vec<u8>,
) -> Result<Named, TransformError> {
    let decl = declared.get(&port).ok_or_else(|| {
        let names: Vec<&str> = declared.keys().map(String::as_str).collect();
        output_error(format!(
            "it set `{port}`, which isn't one of its declared outputs ({})",
            names.join(", ")
        ))
    })?;
    let mime = if mime.is_empty() {
        decl.mime.clone()
    } else {
        Mime::parse(mime)
            .map_err(|e| output_error(format!("output `{port}` has a bad type: {e}")))?
    };
    if !MimePattern::Exact(decl.mime.clone()).matches(&mime) {
        return Err(output_error(format!(
            "output `{port}` is declared {}, but the transform set it to {mime}",
            decl.mime
        )));
    }
    if mime.is_json() {
        serde_json::from_slice::<serde_json::Value>(&bytes).map_err(|e| {
            output_error(format!(
                "output `{port}` is {mime}, but its bytes aren't JSON: {e}"
            ))
        })?;
    } else if mime.is_text() && std::str::from_utf8(&bytes).is_err() {
        return Err(output_error(format!(
            "output `{port}` is {mime}, but its bytes aren't UTF-8 text"
        )));
    }
    Ok(Named {
        port,
        payload: Payload::new(mime, bytes.into()),
    })
}

#[cfg(test)]
mod tests;
