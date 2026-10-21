//! The content security policy every response carries.
//!
//! A panel's page and a built-in page ([`policy`]) may run 3D and WASM
//! without opening the network: scripts only from the protocol (plus the
//! one import map the page is given, and the page's own inline scripts,
//! each by its hash), WASM compilation, blob workers (the Draco decoder
//! needs both), images, media and fonts from `data:` and `blob:`, and
//! inline styles. Inline event handlers (`onclick=`), `javascript:` URLs,
//! `eval` and scripts a page injects at run time never run. Requests go to the protocol only, until the
//! user allows one of the origins the element declared; an allowed origin
//! may serve data, images, media and fonts, never scripts.
//!
//! A served site ([`site_policy`]) is held to its own folder: scripts,
//! styles, images, media, fonts and requests come from it alone (plus the
//! allowed origins for data), with no evaluated scripts and no inline ones
//! but the page's own, by their hashes.

use sha2::{Digest, Sha256};

use crate::url::{BUILTIN, LIB, PANEL, PIPE, PROJECT, UrlStyle, Urls};
use crate::{Source, WebPage, base64, libs};

/// The most inline scripts of one page a policy allows by hash.
pub const MAX_INLINE: usize = 256;

/// The policy for `page`, whose addresses are spelled by `urls`.
pub fn policy(page: &WebPage, urls: Urls) -> String {
    policy_with(page, urls, &[])
}

/// The policy for `page`, whose addresses are spelled by `urls`, also
/// allowing the inline scripts whose sources (`sha256-…`, from
/// [`inline_hashes`]) are `inline`.
pub fn policy_with(page: &WebPage, urls: Urls, inline: &[String]) -> String {
    if let Source::Site { .. } = page.source {
        return site_policy_with(page, urls, inline);
    }
    let own = match urls.style {
        UrlStyle::Custom => format!("{}:", urls.scheme),
        UrlStyle::Https => [PANEL, BUILTIN, PROJECT, LIB, PIPE]
            .map(|host| urls.origin(host))
            .join(" "),
    };
    let network = network(page);
    let map = hash(&libs::import_map(urls));
    let scripts = sources(inline.iter().filter(|source| **source != map));
    [
        format!("default-src 'self' {own}{network}"),
        format!("script-src 'self' {own} 'wasm-unsafe-eval' '{map}'{scripts}"),
        format!("img-src 'self' {own} data: blob:{network}"),
        format!("media-src 'self' {own} data: blob:{network}"),
        format!("font-src 'self' {own} data:{network}"),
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
    site_policy_with(page, urls, &[])
}

/// [`site_policy`], also allowing the inline scripts whose sources are
/// `inline`.
fn site_policy_with(page: &WebPage, urls: Urls, inline: &[String]) -> String {
    let root = urls.home(page);
    let network = network(page);
    let scripts = sources(inline.iter());
    [
        format!("default-src {root}"),
        format!("script-src {root}{scripts}"),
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

/// Each of `inline`, quoted, after a space.
fn sources<'a>(inline: impl Iterator<Item = &'a String>) -> String {
    inline.fold(String::new(), |mut out, source| {
        out.push_str(" '");
        out.push_str(source);
        out.push('\'');
        out
    })
}

/// The sources that allow the inline scripts of the HTML page `body`
/// (read as UTF-8, as it is served), each once, at most [`MAX_INLINE`]:
/// what a browser hashes, from [`pipeui_core::html::inline_scripts`].
pub fn inline_hashes(body: &[u8]) -> Vec<String> {
    let html = String::from_utf8_lossy(body);
    let mut out: Vec<String> = Vec::new();
    for script in pipeui_core::html::inline_scripts(&html) {
        let source = hash(&script);
        if out.len() < MAX_INLINE && !out.contains(&source) {
            out.push(source);
        }
    }
    out
}

/// The allowed origins of `page` that are origins ([`is_origin`]), each
/// after a space. Anything else is left out, so a declared "origin" can't
/// add a directive (`;`), a second source (a space) or a wildcard (`*`,
/// `https:`) to the policy.
fn network(page: &WebPage) -> String {
    page.network
        .iter()
        .filter(|origin| is_origin(origin))
        .fold(String::new(), |mut out, origin| {
            out.push(' ');
            out.push_str(origin);
            out
        })
}

/// Whether `origin` is a network origin a policy may name: `https`,
/// `http`, `wss` or `ws`, then a host of letters, digits and dashes in
/// dot-separated labels (the first may be `*`, for its subdomains), an
/// optional port, and at most a trailing `/`.
pub fn is_origin(origin: &str) -> bool {
    let Some((scheme, rest)) = origin.split_once("://") else {
        return false;
    };
    if !matches!(scheme, "https" | "http" | "wss" | "ws") {
        return false;
    }
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    let (host, port) = rest.split_once(':').unwrap_or((rest, "80"));
    let port_ok = (1..=5).contains(&port.len()) && port.bytes().all(|b| b.is_ascii_digit());
    let label = |label: &str| {
        !label.is_empty()
            && label.len() <= 63
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    let mut labels = host.split('.');
    let first_ok = labels
        .next()
        .is_some_and(|first| first == "*" || label(first));
    let rest_ok = labels.all(label);
    let named = host.split('.').any(|part| part != "*");
    port_ok && first_ok && rest_ok && named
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
