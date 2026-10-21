//! The panel's own assets: every transform script or component and every
//! webview page must exist in the panel folder, with the right extension
//! and within its size cap. A webview page is warned about for the code
//! its content security policy never runs ([`crate::html::blocked`]).

use super::graph::{Ctx, at};
use crate::diag::{Code, Diagnostic};
use crate::doc::TransformEngine;
use crate::host::AssetReader;
use crate::{html, pointer};

/// How many blocked attributes one warning names.
const NAMED: usize = 5;

/// The most bytes a script or page may have.
pub const TEXT_CAP: usize = 1 << 20;

/// The most bytes a wasm component may have.
pub const WASM_CAP: usize = 8 << 20;

/// What one asset must be.
struct Want {
    /// Where the reference is.
    at: String,
    /// The path in the panel folder.
    path: String,
    /// The extensions allowed.
    extensions: &'static [&'static str],
    /// The size cap.
    cap: usize,
}

/// Check every asset the document names.
pub(super) fn check(ctx: &mut Ctx<'_>, assets: &dyn AssetReader) {
    let doc = ctx.doc.clone();
    let mut wants = Vec::new();
    for (id, def) in &doc.transforms {
        let here = pointer::push(&at("transforms", id), "src");
        match &def.engine {
            TransformEngine::Js { src } => wants.push(Want {
                at: here,
                path: src.clone(),
                extensions: &["js", "mjs"],
                cap: TEXT_CAP,
            }),
            TransformEngine::Wasm { src } => wants.push(Want {
                at: here,
                path: src.clone(),
                extensions: &["wasm"],
                cap: WASM_CAP,
            }),
            TransformEngine::Builtin { .. } => {}
        }
    }
    doc.ui.walk("/ui", &mut |here, element| {
        if element.kind == "webview"
            && let Some(src) = element.prop("src").and_then(|v| v.as_str())
        {
            wants.push(Want {
                at: pointer::push(here, "src"),
                path: src.to_owned(),
                extensions: &["html", "htm"],
                cap: TEXT_CAP,
            });
        }
    });
    for want in wants {
        one(ctx, assets, &doc.id, &want);
    }
}

/// Check one asset.
fn one(ctx: &mut Ctx<'_>, assets: &dyn AssetReader, panel: &str, want: &Want) {
    let extension = want
        .path
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    if !want.extensions.contains(&extension.as_str()) {
        ctx.error(
            Code::BadAsset,
            &want.at,
            format!(
                "{:?} must be a .{} file",
                want.path,
                want.extensions.join(" or .")
            ),
            None,
        );
        return;
    }
    let folder = format!(".polywright/panels/{panel}/");
    match assets.read(panel, &want.path) {
        Ok(Some(bytes)) if bytes.len() > want.cap => ctx.error(
            Code::BadAsset,
            &want.at,
            format!(
                "{:?} is {} bytes; the most allowed is {}",
                want.path,
                bytes.len(),
                want.cap
            ),
            None,
        ),
        Ok(Some(bytes)) if want.extensions.contains(&"html") => {
            page_code(ctx, want, &String::from_utf8_lossy(&bytes));
        }
        Ok(Some(_)) => {}
        Ok(None) => ctx.error(
            Code::MissingAsset,
            &want.at,
            format!("the panel folder has no {:?}", want.path),
            Some(format!("write it to {folder}{}", want.path)),
        ),
        Err(error) => ctx.error(
            Code::MissingAsset,
            &want.at,
            format!("{:?} couldn't be read: {error}", want.path),
            None,
        ),
    }
}

/// Warn about the code in the page `html` (`want`'s) that never runs:
/// inline event handlers and `javascript:` URLs, the first [`NAMED`] of
/// them by line.
fn page_code(ctx: &mut Ctx<'_>, want: &Want, html: &str) {
    let blocked = html::blocked(html);
    let Some(first) = blocked.first() else {
        return;
    };
    let named: Vec<String> = blocked
        .iter()
        .take(NAMED)
        .map(|found| format!("line {}: <{} {}>", found.line, found.tag, found.attr))
        .collect();
    let more = match blocked.len().saturating_sub(NAMED) {
        0 => String::new(),
        more => format!(" and {more} more"),
    };
    let what = match first.handler {
        true => "an inline event handler",
        false => "a javascript: URL",
    };
    let message = format!(
        "{:?} has code that never runs ({}{more}): {what} is blocked by the page's \
         security policy",
        want.path,
        named.join(", ")
    );
    let hint = "attach listeners with addEventListener in a <script> (inline <script> blocks \
                run) instead of on*= attributes, and use a button with a listener instead of \
                a javascript: link";
    ctx.report
        .warning(Diagnostic::new(Code::WebBlocked, &want.at, message).with_hint(hint));
}
