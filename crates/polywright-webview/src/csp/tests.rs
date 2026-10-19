use std::path::Path;

use super::*;
use crate::tests::panel_page;

#[test]
fn the_policy_keeps_the_network_closed_but_lets_3d_work() {
    let page = panel_page(Path::new("/p"), &[], &[]);
    let policy = policy(&page, UrlStyle::Custom);
    let map = hash(&libs::import_map(UrlStyle::Custom));
    assert_eq!(
        policy,
        format!(
            "default-src 'self' polywright:; \
             script-src 'self' polywright: 'wasm-unsafe-eval' '{map}'; \
             img-src 'self' polywright: data: blob:; \
             media-src 'self' polywright: blob:; \
             worker-src 'self' polywright: blob:; \
             connect-src polywright:; \
             style-src 'self' polywright: 'unsafe-inline'; \
             object-src 'none'; base-uri 'none'; form-action 'none'"
        )
    );
}

#[test]
fn allowed_origins_may_serve_data_and_media_but_never_scripts() {
    let page = panel_page(
        Path::new("/p"),
        &[],
        &["https://tile.openstreetmap.org", "https://a.org"],
    );
    let policy = policy(&page, UrlStyle::Https);
    let own = "https://polywright.panel https://polywright.project https://polywright.lib";
    let origins = "https://tile.openstreetmap.org https://a.org";
    assert!(
        policy.starts_with(&format!("default-src 'self' {own} {origins};")),
        "{policy}"
    );
    assert!(
        policy.contains(&format!("connect-src {own} {origins};")),
        "{policy}"
    );
    assert!(policy.contains(&format!("img-src 'self' {own} data: blob: {origins};")));
    assert!(policy.contains(&format!("media-src 'self' {own} blob: {origins};")));
    let script = policy
        .split("; ")
        .find(|directive| directive.starts_with("script-src"))
        .expect("script-src");
    assert!(!script.contains("openstreetmap"), "{script}");
}

#[test]
fn an_inline_scripts_hash_is_its_base64_sha256() {
    // The well-known SHA-256 values of "" and "abc".
    assert_eq!(
        hash(""),
        "sha256-47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU="
    );
    assert_eq!(
        hash("abc"),
        "sha256-ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0="
    );
    assert_eq!(base64(b"a"), "YQ==");
    assert_eq!(base64(b"ab"), "YWI=");
    assert_eq!(base64(b"abc"), "YWJj");
    assert_eq!(base64(b""), "");
}
