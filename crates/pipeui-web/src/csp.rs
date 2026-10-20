//! The content security policy every response carries.
//!
//! A panel's page and a built-in page ([`policy`]) may run 3D and WASM
//! without opening the network: scripts only from the protocol (plus the
//! one import map the page is given, by its hash), WASM compilation, blob
//! workers (the Draco decoder needs both), images from `data:` and
//! `blob:`, and inline styles. Requests go to the protocol only, until the
//! user allows one of the origins the element declared; an allowed origin
//! may serve data, images, media and fonts, never scripts.
//!
//! A served site ([`site_policy`]) is held to its own folder: scripts,
//! styles, images, media, fonts and requests come from it alone (plus the
//! allowed origins for data), with no inline or evaluated scripts.

use sha2::{Digest, Sha256};

use crate::url::{BUILTIN, LIB, PANEL, PIPE, PROJECT, UrlStyle, Urls};
use crate::{Source, WebPage, base64, libs};

/// The policy for `page`, whose addresses are spelled by `urls`.
pub fn policy(page: &WebPage, urls: Urls) -> String {
    if let Source::Site { .. } = page.source {
        return site_policy(page, urls);
    }
    let own = match urls.style {
        UrlStyle::Custom => format!("{}:", urls.scheme),
        UrlStyle::Https => [PANEL, BUILTIN, PROJECT, LIB, PIPE]
            .map(|host| urls.origin(host))
            .join(" "),
    };
    let network = network(page);
    let map = hash(&libs::import_map(urls));
    [
        format!("default-src 'self' {own}{network}"),
        format!("script-src 'self' {own} 'wasm-unsafe-eval' '{map}'"),
        format!("img-src 'self' {own} data: blob:{network}"),
        format!("media-src 'self' {own} blob:{network}"),
        format!("worker-src 'self' {own} blob:"),
        format!("connect-src {own}{network}"),
        format!("style-src 'self' {own} 'unsafe-inline'"),
        "object-src 'none'".to_owned(),
        "base-uri 'none'".to_owned(),
        "form-action 'none'".to_owned(),
    ]
    .join("; ")
}

/// The policy for a served site: everything from its own folder only.
pub fn site_policy(page: &WebPage, urls: Urls) -> String {
    let root = urls.home(page);
    let network = network(page);
    [
        format!("default-src {root}"),
        format!("script-src {root}"),
        format!("style-src {root} 'unsafe-inline'"),
        format!("img-src {root} data: blob:{network}"),
        format!("media-src {root} blob:{network}"),
        format!("font-src {root} data:{network}"),
        format!("connect-src {root}{network}"),
        format!("worker-src {root}"),
        "frame-src 'none'".to_owned(),
        "object-src 'none'".to_owned(),
        format!("base-uri {root}"),
        "form-action 'none'".to_owned(),
    ]
    .join("; ")
}

/// The allowed origins of `page`, each after a space.
fn network(page: &WebPage) -> String {
    page.network.iter().fold(String::new(), |mut out, origin| {
        out.push(' ');
        out.push_str(origin);
        out
    })
}

/// The CSP source for an inline script whose text is `script`:
/// `sha256-<base64 of its SHA-256>`.
pub fn hash(script: &str) -> String {
    format!(
        "sha256-{}",
        base64::encode(&Sha256::digest(script.as_bytes()))
    )
}

#[cfg(test)]
mod tests;
