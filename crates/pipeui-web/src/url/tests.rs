use std::path::Path;

use super::*;
use crate::tests::{HTTPS, URLS, builtin_page, panel_page, site_page};

fn page() -> WebPage {
    panel_page(Path::new("/p"), &["docs/a.md"], &[])
}

fn model() -> WebPage {
    let mut model = builtin_page(Path::new("/p"), "model:robot", "model3d");
    model.source = Source::Builtin {
        name: "model3d".to_owned(),
        query: "toolbar=1".to_owned(),
    };
    model
}

fn site() -> WebPage {
    site_page(Path::new("/p"), "site", true)
}

fn refused(uri: &str, page: &WebPage) -> (u16, String) {
    let refusal = route(uri, page, URLS).expect_err(uri);
    (refusal.status, refusal.why)
}

#[test]
fn origins_and_page_addresses_follow_the_style_and_scheme() {
    assert_eq!(URLS.origin(PANEL), "polywright://panel");
    assert_eq!(HTTPS.origin(LIB), "https://polywright.lib");
    assert_eq!(
        Urls::new("demo", UrlStyle::Custom).origin(SITE),
        "demo://site"
    );
    let mut spaced = page();
    spaced.source = Source::Panel {
        panel: "model".to_owned(),
        folder: ".polywright/panels/model".to_owned(),
        page: "web/my page.html".to_owned(),
    };
    assert_eq!(
        URLS.page_url(&spaced),
        "polywright://panel/model/web/my%20page.html"
    );
    assert_eq!(
        HTTPS.page_url(&model()),
        "https://polywright.builtin/model3d/index.html?toolbar=1"
    );
    assert_eq!(
        URLS.page_url(&builtin_page(Path::new("/p"), "v:a", "video")),
        "polywright://builtin/video/index.html"
    );
    assert_eq!(
        URLS.page_url(&site()),
        "polywright://site/site%3Apreview/index.html"
    );
    assert_eq!(
        URLS.pipe_url("p:v#2", "src", 7, None),
        "polywright://pipe/p%3Av%232/src/7"
    );
    assert_eq!(
        URLS.pipe_url("p:v", "src", 7, Some("a b.gltf")),
        "polywright://pipe/p%3Av/src/7/a%20b.gltf"
    );
}

#[test]
fn a_page_is_its_own_only_inside_its_home() {
    let page = page();
    assert!(URLS.is_own("polywright://panel/model/index.html", &page));
    assert!(URLS.is_own("polywright://panel/model/sub/x.html?a=1", &page));
    for url in [
        "polywright://panel/model/",
        "polywright://panel/other/index.html",
        "polywright://panel/modelx/index.html",
        "https://evil.example/polywright://panel/model/x",
        "file:///etc/passwd",
        "polywright://builtin/model3d/index.html",
    ] {
        assert!(!URLS.is_own(url, &page), "{url}");
    }
    assert!(HTTPS.is_own("https://polywright.builtin/model3d/index.html", &model()));
    assert!(URLS.is_own("polywright://site/site%3Apreview/about.html", &site()));
    assert!(!URLS.is_own("polywright://site/other/index.html", &site()));
}

#[test]
fn requests_route_to_their_host() {
    let page = page();
    assert_eq!(
        route("polywright://panel/model/js/main.js?v=2#top", &page, URLS),
        Ok(Route::Panel {
            folder: ".polywright/panels/model".to_owned(),
            file: "js/main.js".to_owned(),
        })
    );
    assert_eq!(
        route("polywright://project/models/a%20b.glb", &page, URLS),
        Ok(Route::Project("models/a b.glb".to_owned()))
    );
    assert_eq!(
        route("polywright://project/", &page, URLS),
        Ok(Route::Listing)
    );
    assert_eq!(
        route("polywright://project", &page, URLS),
        Ok(Route::Listing)
    );
    assert_eq!(
        route(
            "polywright://lib/three@0.186.1/build/three.module.js",
            &page,
            URLS
        ),
        Ok(Route::Lib("three@0.186.1/build/three.module.js".to_owned()))
    );
    assert_eq!(
        route("polywright://builtin/model3d/viewer.js", &model(), URLS),
        Ok(Route::Builtin {
            name: "model3d".to_owned(),
            file: "viewer.js".to_owned(),
        })
    );
    for (uri, file) in [
        ("polywright://site/site%3Apreview/css/a.css", "css/a.css"),
        ("polywright://site/site%3Apreview/", "index.html"),
        ("polywright://site/site%3Apreview", "index.html"),
        ("polywright://site/site%3Apreview/docs/", "docs/index.html"),
    ] {
        assert_eq!(
            route(uri, &site(), URLS),
            Ok(Route::Site {
                dir: "site".to_owned(),
                file: file.to_owned(),
            }),
            "{uri}"
        );
    }
}

#[test]
fn pipe_addresses_reach_only_the_views_own_payloads() {
    let model = model();
    assert_eq!(
        route("polywright://pipe/model%3Arobot/src/12", &model, URLS),
        Ok(Route::Pipe {
            port: "src".to_owned(),
            seq: 12,
            rest: String::new(),
        })
    );
    assert_eq!(
        route(
            "polywright://pipe/model%3Arobot/src/12/tex/a%20b.png",
            &model,
            URLS
        ),
        Ok(Route::Pipe {
            port: "src".to_owned(),
            seq: 12,
            rest: "tex/a b.png".to_owned(),
        })
    );
    let (status, why) = refused("polywright://pipe/model%3Amap/src/12", &model);
    assert_eq!(status, 403);
    assert!(why.contains("only its own payloads"), "{why}");
    assert_eq!(
        refused("polywright://pipe/model%3Arobot/src/x", &model).0,
        404
    );
    assert_eq!(
        refused("polywright://pipe/model%3Arobot/src", &model).0,
        404
    );
    assert_eq!(
        refused("polywright://pipe/model%3Arobot/src/1/../../x", &model).0,
        403
    );
    for uri in [
        "polywright://pipe/model%zz/src/1",
        "polywright://pipe/model%3Arobot/s%zz/1",
        "polywright://pipe/model%3Arobot/src/%zz",
        "polywright://pipe/model%3Arobot/src/1/%zz",
    ] {
        assert_eq!(refused(uri, &model).0, 400, "{uri}");
    }
}

#[test]
fn traversal_other_folders_and_other_schemes_are_refused() {
    let page = page();
    let (status, why) = refused("file:///etc/passwd", &page);
    assert_eq!(
        (status, why.as_str()),
        (400, "file:///etc/passwd is not a polywright: address")
    );
    let (status, why) = refused("polywright://panel/other/index.html", &page);
    assert_eq!(status, 403);
    assert!(why.contains("only its own folder, not \"other\""), "{why}");
    assert_eq!(
        refused("polywright://builtin/model3d/index.html", &page).0,
        403
    );
    assert_eq!(
        refused("polywright://panel/model/index.html", &model()).0,
        403
    );
    assert_eq!(
        refused("polywright://site/model%3Amap/index.html", &page).0,
        403
    );
    assert_eq!(
        refused("polywright://site/other/index.html", &site()).0,
        403
    );
    for uri in [
        "polywright://panel/model/../../../.ssh/id_rsa",
        "polywright://panel/model/%2e%2e/%2e%2e/secret",
        "polywright://panel/model/a/..%2F..%2Fsecret",
        "polywright://project/.git/config",
        "polywright://project/.polywright/worktrees/t/a.rs",
        "polywright://project//etc/passwd",
        "polywright://lib/../Cargo.toml",
        "polywright://panel/model/",
        "polywright://site/site%3Apreview/../x",
        "polywright://site/site%3Apreview/a//",
    ] {
        let target = if uri.contains("site") {
            site()
        } else {
            page.clone()
        };
        assert_eq!(refused(uri, &target).0, 403, "{uri}");
    }
    assert_eq!(
        refused("polywright://builtin/model3d/../../x", &model()).0,
        403
    );
    let (status, why) = refused("polywright://shell/run", &page);
    assert_eq!(status, 404);
    assert!(
        why.contains("the hosts are panel, builtin, project, lib, pipe and site"),
        "{why}"
    );
}

#[test]
fn bad_escapes_are_refused() {
    let page = page();
    for uri in [
        "polywright://panel/model/%",
        "polywright://panel/model/%4",
        "polywright://panel/model/%zz",
        "polywright://panel/model/%+1",
        "polywright://panel/model/%ff%fe",
    ] {
        let (status, why) = refused(uri, &page);
        assert_eq!(status, 400, "{uri}");
        assert!(why.contains("has a bad %-escape"), "{why}");
    }
    assert_eq!(
        route("polywright://project/caf%C3%A9.md", &page, URLS),
        Ok(Route::Project("café.md".to_owned()))
    );
}

#[test]
fn query_values_are_escaped_whole() {
    assert_eq!(encode_component("a/b c&d=é"), "a%2Fb%20c%26d%3D%C3%A9");
    assert_eq!(encode_component("A-z_0.9~"), "A-z_0.9~");
    assert_eq!(encode("a b/c"), "a%20b/c");
}
