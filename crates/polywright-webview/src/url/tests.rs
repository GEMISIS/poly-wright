use std::path::{Path, PathBuf};

use super::*;
use crate::tests::panel_page;

fn page() -> WebPage {
    panel_page(Path::new("/p"), &["docs/a.md"], &[])
}

fn model() -> WebPage {
    WebPage::model_3d("model", "robot", PathBuf::from("/p"), "models/r.glb", true)
}

fn refused(uri: &str, page: &WebPage) -> (u16, String) {
    let refusal = route(uri, page).expect_err(uri);
    (refusal.status, refusal.why)
}

#[test]
fn origins_and_page_addresses_follow_the_style() {
    assert_eq!(UrlStyle::Custom.origin(PANEL), "polywright://panel");
    assert_eq!(UrlStyle::Https.origin(LIB), "https://polywright.lib");
    let mut spaced = page();
    spaced.source = Source::Panel {
        folder: ".polywright/panels/model".to_owned(),
        page: "my page.html".to_owned(),
    };
    assert_eq!(
        UrlStyle::Custom.page_url(&spaced),
        "polywright://panel/model/my%20page.html"
    );
    assert_eq!(
        UrlStyle::Https.page_url(&model()),
        "https://polywright.builtin/model-viewer/index.html?file=models%2Fr.glb&toolbar=1"
    );
}

#[test]
fn a_page_is_its_own_only_inside_its_home() {
    let page = page();
    let style = UrlStyle::Custom;
    assert!(style.is_own("polywright://panel/model/index.html", &page));
    assert!(style.is_own("polywright://panel/model/sub/x.html?a=1", &page));
    for url in [
        "polywright://panel/model/",
        "polywright://panel/other/index.html",
        "polywright://panel/modelx/index.html",
        "https://evil.example/polywright://panel/model/x",
        "file:///etc/passwd",
        "polywright://builtin/model-viewer/index.html",
    ] {
        assert!(!style.is_own(url, &page), "{url}");
    }
    assert!(UrlStyle::Https.is_own(
        "https://polywright.builtin/model-viewer/index.html",
        &model()
    ));
}

#[test]
fn requests_route_to_their_host() {
    let page = page();
    assert_eq!(
        route("polywright://panel/model/js/main.js?v=2#top", &page),
        Ok(Route::Panel {
            folder: ".polywright/panels/model".to_owned(),
            file: "js/main.js".to_owned(),
        })
    );
    assert_eq!(
        route("polywright://project/models/a%20b.glb", &page),
        Ok(Route::Project("models/a b.glb".to_owned()))
    );
    assert_eq!(route("polywright://project/", &page), Ok(Route::Listing));
    assert_eq!(route("polywright://project", &page), Ok(Route::Listing));
    assert_eq!(
        route(
            "polywright://lib/three@0.186.1/build/three.module.js",
            &page
        ),
        Ok(Route::Lib("three@0.186.1/build/three.module.js".to_owned()))
    );
    assert_eq!(
        route("polywright://builtin/model-viewer/viewer.js", &model()),
        Ok(Route::Builtin {
            name: "model-viewer",
            file: "viewer.js".to_owned(),
        })
    );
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
        refused("polywright://builtin/model-viewer/index.html", &page).0,
        403
    );
    assert_eq!(
        refused("polywright://panel/model/index.html", &model()).0,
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
        "polywright://builtin/model-viewer/../../x",
    ] {
        let target = if uri.contains("builtin") {
            model()
        } else {
            page.clone()
        };
        assert_eq!(refused(uri, &target).0, 403, "{uri}");
    }
    let (status, why) = refused("polywright://shell/run", &page);
    assert_eq!(status, 404);
    assert!(
        why.contains("the hosts are panel, builtin, project and lib"),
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
        route("polywright://project/caf%C3%A9.md", &page),
        Ok(Route::Project("café.md".to_owned()))
    );
}

#[test]
fn query_values_are_escaped_whole() {
    assert_eq!(encode_component("a/b c&d=é"), "a%2Fb%20c%26d%3D%C3%A9");
    assert_eq!(encode_component("A-z_0.9~"), "A-z_0.9~");
}
