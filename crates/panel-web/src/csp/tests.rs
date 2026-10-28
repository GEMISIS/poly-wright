use std::path::Path;

use super::*;
use crate::tests::{HTTPS, URLS, panel_page, site_page};

#[test]
fn the_policy_keeps_the_network_closed_but_lets_3d_work() {
    let page = panel_page(Path::new("/p"), &[], &[]);
    let policy = policy(&page, URLS);
    let map = hash(&libs::import_map(URLS));
    assert_eq!(
        policy,
        format!(
            "default-src 'self' polywright:; \
             script-src 'self' polywright: 'wasm-unsafe-eval' '{map}'; \
             img-src 'self' polywright: data: blob:; \
             media-src 'self' polywright: data: blob:; \
             font-src 'self' polywright: data:; \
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
    let policy = policy(&page, HTTPS);
    let own = "https://polywright.panel https://polywright.builtin https://polywright.project \
               https://polywright.lib https://polywright.pipe";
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
    assert!(policy.contains(&format!("media-src 'self' {own} data: blob: {origins};")));
    assert!(policy.contains(&format!("font-src 'self' {own} data: {origins};")));
    let script = policy
        .split("; ")
        .find(|directive| directive.starts_with("script-src"))
        .expect("script-src");
    assert!(!script.contains("openstreetmap"), "{script}");
}

#[test]
fn only_real_origins_reach_the_policy() {
    for origin in [
        "https://a.org",
        "https://api.example.com:8443",
        "http://localhost:3000",
        "wss://feed.example.com/",
        "https://*.tile.example",
    ] {
        assert!(is_origin(origin), "{origin}");
    }
    for origin in [
        "",
        "*",
        "https:",
        "https://",
        "https://*",
        "https://a.org; script-src 'unsafe-inline' *",
        "https://a.org https://b.org",
        "https://a.org/path",
        "https://a.org:port",
        "https://a.org:123456",
        "https://a..org",
        "https://a.*.org",
        "javascript://a.org",
        "file://a.org",
        "data:text/html,x",
        "'unsafe-inline'",
    ] {
        assert!(!is_origin(origin), "{origin}");
    }
    let page = panel_page(
        Path::new("/p"),
        &[],
        &["https://a.org", "https://b.org; script-src *", "*"],
    );
    let policy = policy(&page, URLS);
    assert!(
        policy.contains("connect-src polywright: https://a.org;"),
        "{policy}"
    );
    assert!(
        !policy.contains("b.org") && !policy.contains(" *"),
        "{policy}"
    );
    let mut site = site_page(Path::new("/p"), "site", false);
    site.network = vec!["https: data:".to_owned()];
    assert!(!site_policy(&site, URLS).contains("https:"));
}

#[test]
fn a_site_is_held_to_its_own_folder() {
    let mut site = site_page(Path::new("/p"), "site", false);
    site.network = vec!["https://api.example".to_owned()];
    let policy = policy(&site, URLS);
    let root = "polywright://site/site%3Apreview/";
    assert_eq!(
        policy,
        format!(
            "default-src {root}; script-src {root}; style-src {root} 'unsafe-inline'; \
             img-src {root} data: blob: https://api.example; \
             media-src {root} blob: https://api.example; \
             font-src {root} data: https://api.example; \
             connect-src {root} https://api.example; worker-src {root}; \
             frame-src 'none'; object-src 'none'; base-uri {root}; form-action 'none'"
        )
    );
    assert!(!policy.contains("'self'") && !policy.contains("unsafe-eval"));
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
}

#[test]
fn a_pages_own_inline_scripts_are_allowed_by_hash_and_nothing_else() {
    let html = format!(
        "<script type=\"importmap\">{}</script><script>a()</script>\
         <script>a()</script><script>b()\r\n</script>\
         <script type=\"application/json\">{{}}</script><button onclick=\"c()\">",
        libs::import_map(URLS)
    );
    let inline = inline_hashes(html.as_bytes());
    let map = hash(&libs::import_map(URLS));
    assert_eq!(inline, [map.clone(), hash("a()"), hash("b()\n")]);
    let page = panel_page(Path::new("/p"), &[], &[]);
    let policy = policy_with(&page, URLS, &inline);
    let script = format!(
        "script-src 'self' polywright: 'wasm-unsafe-eval' '{map}' '{}' '{}';",
        hash("a()"),
        hash("b()\n")
    );
    assert!(policy.contains(&script), "{policy}");
    let directive = policy
        .split("; ")
        .find(|directive| directive.starts_with("script-src"))
        .expect("script-src");
    assert!(!directive.contains("unsafe-inline") && !directive.contains("unsafe-hashes"));
    assert_eq!(policy_with(&page, URLS, &[]), super::policy(&page, URLS));

    let site = site_page(Path::new("/p"), "site", false);
    let root = "polywright://site/site%3Apreview/";
    let policy = policy_with(&site, URLS, &[hash("a()")]);
    assert!(
        policy.contains(&format!("script-src {root} '{}';", hash("a()"))),
        "{policy}"
    );

    let many: String = (0..MAX_INLINE + 5)
        .map(|n| format!("<script>s{n}()</script>"))
        .collect();
    assert_eq!(inline_hashes(many.as_bytes()).len(), MAX_INLINE);
    assert!(inline_hashes(b"\xff<p>no scripts").is_empty());
}
