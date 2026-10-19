//! The content security policy every response carries (contract §16.8.1).
//!
//! It lets 3D and WASM work without opening the network: scripts only from
//! the protocol (plus the one import map the page is given, by its hash),
//! WASM compilation, blob workers (the Draco decoder needs both), images
//! from `data:` and `blob:`, and inline styles. Requests go to the protocol
//! only, until the user allows one of the origins the panel declared; an
//! allowed origin may serve data, images, media and fonts, never scripts.

use sha2::{Digest, Sha256};

use crate::url::{LIB, PANEL, PROJECT, UrlStyle};
use crate::{WebPage, libs};

/// The policy for `page`, whose addresses are spelled in `style`.
pub fn policy(page: &WebPage, style: UrlStyle) -> String {
    let own = match style {
        UrlStyle::Custom => format!("{}:", crate::SCHEME),
        UrlStyle::Https => [PANEL, PROJECT, LIB]
            .map(|host| style.origin(host))
            .join(" "),
    };
    let network = page.network.iter().fold(String::new(), |mut out, origin| {
        out.push(' ');
        out.push_str(origin);
        out
    });
    let map = hash(&libs::import_map(style));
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

/// The CSP source for an inline script whose text is `script`:
/// `sha256-<base64 of its SHA-256>`.
pub fn hash(script: &str) -> String {
    format!("sha256-{}", base64(&Sha256::digest(script.as_bytes())))
}

/// `bytes` in standard base64, padded.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or_default(),
            chunk.get(2).copied().unwrap_or_default(),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (index, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if index <= chunk.len() {
                out.push(char::from(ALPHABET[((n >> shift) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests;
