use std::path::Path;

use super::*;
use crate::tests::panel_page;

/// A project with a panel folder, models, docs and a secret beside it.
fn project() -> tempfile::TempDir {
    let temp = tempfile::tempdir().expect("temp dir");
    let root = temp.path();
    let write = |path: &str, bytes: &[u8]| {
        let full = root.join(path);
        std::fs::create_dir_all(full.parent().expect("a parent")).expect("folders");
        std::fs::write(full, bytes).expect("write");
    };
    write(
        ".polywright/panels/model/index.html",
        b"<!doctype html><html><HEAD><title>x</title></head><body></body></html>",
    );
    write(".polywright/panels/model/main.js", b"export {};");
    write(".polywright/panels/other/secret.txt", b"other panel");
    write("models/robot.glb", b"glTF\x02\0\0\0");
    write("models/arm/v2/arm.glb", b"glTF");
    write("models/notes.txt", b"not a model");
    write("docs/parts.md", b"# Parts");
    write(".git/config", b"[core]");
    temp
}

fn get(page: &WebPage, uri: &str) -> Response {
    serve(page, UrlStyle::Custom, "GET", uri)
}

fn text(response: &Response) -> String {
    String::from_utf8_lossy(&response.body).into_owned()
}

#[test]
fn a_panel_page_is_served_with_the_import_map_and_the_policy() {
    let temp = project();
    let page = panel_page(temp.path(), &[], &[]);
    let response = get(&page, "polywright://panel/model/index.html");
    assert_eq!(response.status, 200);
    assert_eq!(
        response.header("content-type"),
        Some("text/html; charset=utf-8")
    );
    assert_eq!(
        response.header("Content-Security-Policy"),
        Some(csp::policy(&page, UrlStyle::Custom).as_str())
    );
    assert_eq!(response.header("X-Content-Type-Options"), Some("nosniff"));
    assert_eq!(response.header("Cache-Control"), Some("no-cache"));
    assert_eq!(
        response.header("Access-Control-Allow-Origin"),
        Some("polywright://panel")
    );
    assert_eq!(response.header("Referer"), None);
    let html = text(&response);
    let map = format!(
        "<script type=\"importmap\">{}</script>",
        libs::import_map(UrlStyle::Custom)
    );
    assert!(
        html.starts_with(&format!("<!doctype html><html><HEAD>{map}<title>")),
        "{html}"
    );
    let script = get(&page, "polywright://panel/model/main.js");
    assert_eq!((script.status, text(&script).as_str()), (200, "export {};"));
    assert_eq!(
        script.header("content-type"),
        Some("text/javascript; charset=utf-8")
    );
}

#[test]
fn the_import_map_goes_first_whatever_the_page_looks_like() {
    let style = UrlStyle::Custom;
    let map = format!(
        "<script type=\"importmap\">{}</script>",
        libs::import_map(style)
    );
    for (html, want) in [
        ("<head lang=x><b>", format!("<head lang=x>{map}<b>")),
        ("<!DOCTYPE html>\n<p>", format!("<!DOCTYPE html>{map}\n<p>")),
        ("<header><p>", format!("{map}<header><p>")),
        ("<p>no head", format!("{map}<p>no head")),
        ("<head", format!("{map}<head")),
    ] {
        let out = with_import_map(html.as_bytes(), style);
        assert_eq!(String::from_utf8_lossy(&out), want, "{html}");
    }
}

#[test]
fn a_built_in_page_is_served_from_the_binary() {
    let temp = project();
    let page = WebPage::model_3d(
        "model",
        "r",
        temp.path().to_path_buf(),
        "models/robot.glb",
        true,
    );
    let html = serve(
        &page,
        UrlStyle::Https,
        "GET",
        "polywright://builtin/model-viewer/index.html",
    );
    assert_eq!(html.status, 200);
    assert!(
        text(&html).contains("<script type=\"importmap\">"),
        "{}",
        text(&html)
    );
    assert_eq!(
        html.header("Access-Control-Allow-Origin"),
        Some("https://polywright.builtin")
    );
    let js = get(&page, "polywright://builtin/model-viewer/viewer.js");
    assert!(text(&js).contains("from \"three\""));
    let css = get(&page, "polywright://builtin/model-viewer/viewer.css");
    assert_eq!(css.header("content-type"), Some("text/css; charset=utf-8"));
    let missing = get(&page, "polywright://builtin/model-viewer/nope.js");
    assert_eq!(missing.status, 404);
    assert_eq!(
        text(&missing),
        "nope.js is not part of the model-viewer page"
    );
}

#[test]
fn declared_project_files_are_served_binary_included() {
    let temp = project();
    let page = panel_page(temp.path(), &["models/**/*.glb", "docs/parts.md"], &[]);
    let glb = get(&page, "polywright://project/models/robot.glb");
    assert_eq!(glb.status, 200);
    assert_eq!(glb.body, b"glTF\x02\0\0\0");
    assert_eq!(glb.header("content-type"), Some("model/gltf-binary"));
    let nested = get(&page, "polywright://project/models/arm/v2/arm.glb");
    assert_eq!(nested.status, 200);
    let head = serve(
        &page,
        UrlStyle::Custom,
        "HEAD",
        "polywright://project/docs/parts.md",
    );
    assert_eq!((head.status, head.body.len()), (200, 0));
}

#[test]
fn undeclared_outside_and_missing_files_are_refused() {
    let temp = project();
    let page = panel_page(temp.path(), &["models/*.glb", "docs/gone.md", "**"], &[]);
    let narrow = panel_page(temp.path(), &["models/*.glb"], &[]);
    let undeclared = get(&narrow, "polywright://project/docs/parts.md");
    assert_eq!(undeclared.status, 403);
    assert!(text(&undeclared).contains("isn't one of this view's declared files"));
    let not_a_match = get(&narrow, "polywright://project/models/notes.txt");
    assert_eq!(not_a_match.status, 403);
    let git = get(&page, "polywright://project/.git/config");
    assert_eq!(git.status, 403, "never .git, even under **");
    let missing = get(&page, "polywright://project/docs/gone.md");
    assert_eq!(
        (missing.status, text(&missing).as_str()),
        (404, "docs/gone.md doesn't exist")
    );
    let folder = get(&page, "polywright://project/docs");
    assert_eq!(folder.status, 403);
    assert!(
        text(&folder).starts_with("docs can't be read: "),
        "{}",
        text(&folder)
    );
    let other = get(&page, "polywright://panel/other/secret.txt");
    assert_eq!(other.status, 403);
    let traversal = get(&page, "polywright://panel/model/../other/secret.txt");
    assert_eq!(traversal.status, 403);
    let post = serve(
        &page,
        UrlStyle::Custom,
        "POST",
        "polywright://panel/model/index.html",
    );
    assert_eq!(
        (post.status, text(&post).as_str()),
        (405, "POST is not served; only GET is")
    );
    let gone = panel_page(&temp.path().join("gone"), &[], &[]);
    assert_eq!(
        get(&gone, "polywright://panel/model/index.html").status,
        404
    );
}

#[cfg(unix)]
#[test]
fn a_link_out_of_its_folder_is_refused() {
    let temp = project();
    let outside = tempfile::tempdir().expect("outside");
    std::fs::write(outside.path().join("key.txt"), "secret").expect("write");
    let panel = temp.path().join(".polywright/panels/model");
    std::os::unix::fs::symlink(outside.path(), panel.join("out")).expect("link");
    std::os::unix::fs::symlink(outside.path(), temp.path().join("models/out")).expect("link");
    let page = panel_page(temp.path(), &["models/**"], &[]);
    let linked = get(&page, "polywright://panel/model/out/key.txt");
    assert_eq!(
        (linked.status, text(&linked).as_str()),
        (403, "out/key.txt leads outside its folder")
    );
    let project = get(&page, "polywright://project/models/out/key.txt");
    assert_eq!(project.status, 403);
    assert!(!listing(&page, MAX_LISTED, MAX_VISITED).contains(&"models/out/key.txt".to_owned()));
}

#[test]
fn a_file_past_the_cap_is_refused() {
    let temp = project();
    let big = temp.path().join("models/huge.glb");
    let file = std::fs::File::create(&big).expect("create");
    file.set_len(SERVE_CAP + 1).expect("sparse file");
    let page = panel_page(temp.path(), &["models/*.glb"], &[]);
    let response = get(&page, "polywright://project/models/huge.glb");
    assert_eq!(
        (response.status, text(&response).as_str()),
        (413, "models/huge.glb is larger than the 100 MB limit")
    );
}

#[test]
fn bundled_libraries_are_served_and_others_are_not() {
    let temp = project();
    let page = panel_page(temp.path(), &[], &[]);
    let wasm = get(
        &page,
        "polywright://lib/three@0.186.1/examples/jsm/libs/draco/draco_decoder.wasm",
    );
    assert_eq!(wasm.status, 200);
    assert_eq!(wasm.header("content-type"), Some("application/wasm"));
    let missing = get(&page, "polywright://lib/leaflet@1.9.4/leaflet.js");
    assert_eq!(
        (missing.status, text(&missing).as_str()),
        (
            404,
            "leaflet@1.9.4/leaflet.js is not a bundled library file"
        )
    );
}

#[test]
fn the_listing_names_the_declared_files_that_exist() {
    let temp = project();
    let page = panel_page(
        temp.path(),
        &[
            "models/**/*.glb",
            "docs/parts.md",
            "docs/gone.md",
            "nothing/*/x",
            "docs/parts.md/*",
        ],
        &[],
    );
    let response = get(&page, "polywright://project/");
    assert_eq!(response.header("content-type"), Some("application/json"));
    let listed: Vec<String> = serde_json::from_slice(&response.body).expect("JSON");
    assert_eq!(
        listed,
        ["docs/parts.md", "models/arm/v2/arm.glb", "models/robot.glb"]
    );
    let everything = panel_page(temp.path(), &["**"], &[]);
    let all = listing(&everything, MAX_LISTED, MAX_VISITED);
    assert!(all.contains(&".polywright/panels/model/main.js".to_owned()));
    assert!(!all.iter().any(|path| path.starts_with(".git")), "{all:?}");
    assert_eq!(listing(&everything, 2, MAX_VISITED).len(), 2);
    assert!(listing(&everything, MAX_LISTED, 3).len() < all.len());
}

#[test]
fn content_types_follow_the_extension() {
    for (file, want) in [
        ("a.HTM", "text/html; charset=utf-8"),
        ("a.mjs", "text/javascript; charset=utf-8"),
        ("a.gltf", "application/json"),
        ("a.obj", "text/plain; charset=utf-8"),
        ("a.svg", "image/svg+xml"),
        ("a.png", "image/png"),
        ("a.JPEG", "image/jpeg"),
        ("a.gif", "image/gif"),
        ("a.webp", "image/webp"),
        ("a.avif", "image/avif"),
        ("a.ktx2", "image/ktx2"),
        ("a.hdr", "image/vnd.radiance"),
        ("a.stl", "model/stl"),
        ("a.mp4", "video/mp4"),
        ("a.webm", "video/webm"),
        ("a.mp3", "audio/mpeg"),
        ("a.wav", "audio/wav"),
        ("a.ogg", "audio/ogg"),
        ("a.woff2", "font/woff2"),
        ("a.woff", "font/woff"),
        ("a.ttf", "font/ttf"),
        ("a.otf", "font/otf"),
        ("a.bin", "application/octet-stream"),
        ("README", "application/octet-stream"),
    ] {
        assert_eq!(mime(file), want, "{file}");
    }
}

#[test]
fn the_listing_of_a_project_without_the_folder_is_empty() {
    let page = panel_page(Path::new("/nowhere/at/all"), &["models/**"], &[]);
    assert!(listing(&page, MAX_LISTED, MAX_VISITED).is_empty());
}
