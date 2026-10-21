use std::path::Path;
use std::sync::Arc;

use pipeui_core::mime::Mime;
use pipeui_core::payload::Payload;

use super::*;
use crate::tests::{HTTPS, URLS, builtin_page, panel_page, site_page};

/// A project with a panel folder, models, docs, a site and a secret beside
/// them.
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
    write("models/arm/v2/arm.gltf", b"{}");
    write("models/arm/v2/arm.bin", b"BIN");
    write("models/notes.txt", b"not a model");
    write("docs/parts.md", b"# Parts");
    write(
        "site/index.html",
        b"<!doctype html><head><title>Site</title></head>",
    );
    write("site/css/app.css", b"body{}");
    write(".git/config", b"[core]");
    temp
}

fn server() -> Server {
    Server::new(URLS, PipeStore::new())
}

fn get(page: &WebPage, uri: &str) -> Response {
    server().serve(page, "GET", uri, None)
}

/// `page`'s answer to `method` on `uri` with the range `range`.
fn ranged(page: &WebPage, method: &str, uri: &str, range: &str) -> Response {
    server().serve(page, method, uri, Some(range))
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
        Some(csp::policy(&page, URLS).as_str())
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
        libs::import_map(URLS)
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
    assert_eq!(server().urls(), URLS);
}

#[test]
fn the_import_map_goes_first_whatever_the_page_looks_like() {
    let map = format!(
        "<script type=\"importmap\">{}</script>",
        libs::import_map(URLS)
    );
    for (html, want) in [
        ("<head lang=x><b>", format!("<head lang=x>{map}<b>")),
        ("<!DOCTYPE html>\n<p>", format!("<!DOCTYPE html>{map}\n<p>")),
        ("<header><p>", format!("{map}<header><p>")),
        ("<p>no head", format!("{map}<p>no head")),
        ("<head", format!("{map}<head")),
    ] {
        let out = with_import_map(html.as_bytes(), URLS);
        assert_eq!(String::from_utf8_lossy(&out), want, "{html}");
    }
}

#[test]
fn a_built_in_page_is_served_from_the_binary() {
    let temp = project();
    let page = builtin_page(temp.path(), "model:robot", "model3d");
    let html = Server::new(HTTPS, PipeStore::new()).serve(
        &page,
        "GET",
        "polywright://builtin/model3d/index.html",
        None,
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
    let js = get(&page, "polywright://builtin/model3d/viewer.js");
    assert!(text(&js).contains("from \"three\""));
    let css = get(&page, "polywright://builtin/model3d/viewer.css");
    assert_eq!(css.header("content-type"), Some("text/css; charset=utf-8"));
    let missing = get(&page, "polywright://builtin/model3d/nope.js");
    assert_eq!(missing.status, 404);
    assert_eq!(text(&missing), "nope.js is not part of the model3d page");
    // A host's own pages replace the built-in ones.
    const MINE: &[BuiltinFile] = &[BuiltinFile {
        page: "model3d",
        path: "viewer.js",
        bytes: b"mine",
    }];
    let own = server().with_builtins(MINE).serve(
        &page,
        "GET",
        "polywright://builtin/model3d/viewer.js",
        None,
    );
    assert_eq!(text(&own), "mine");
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
    let head = server().serve(&page, "HEAD", "polywright://project/docs/parts.md", None);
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
    let post = server().serve(&page, "POST", "polywright://panel/model/index.html", None);
    assert_eq!(
        (post.status, text(&post).as_str()),
        (405, "POST is not served; only GET is")
    );
    // The panel's folder went away while the project is still there.
    let moved = project();
    std::fs::remove_dir_all(moved.path().join(".polywright/panels/model")).expect("remove");
    let moved = panel_page(moved.path(), &[], &[]);
    let no_folder = get(&moved, "polywright://panel/model/index.html");
    assert_eq!(
        (no_folder.status, text(&no_folder).as_str()),
        (404, "index.html doesn't exist")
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
    std::os::unix::fs::symlink(temp.path().join("docs"), temp.path().join("site/docs"))
        .expect("link");
    let page = panel_page(temp.path(), &["models/**"], &[]);
    let linked = get(&page, "polywright://panel/model/out/key.txt");
    assert_eq!(
        (linked.status, text(&linked).as_str()),
        (403, "out/key.txt leads outside its folder")
    );
    let project = get(&page, "polywright://project/models/out/key.txt");
    assert_eq!(project.status, 403);
    assert!(!listing(&page, MAX_LISTED, MAX_VISITED).contains(&"models/out/key.txt".to_owned()));
    let site = site_page(temp.path(), "site", false);
    let escaped = get(&site, "polywright://site/site%3Apreview/docs/parts.md");
    assert_eq!(escaped.status, 403, "a site stays in its folder");
}

#[cfg(unix)]
#[test]
fn a_served_folder_or_piped_folder_linked_out_of_the_project_is_refused() {
    let temp = project();
    let outside = tempfile::tempdir().expect("outside");
    std::fs::write(outside.path().join("key.txt"), "secret").expect("write");
    std::os::unix::fs::symlink(outside.path(), temp.path().join("www")).expect("link");
    let site = site_page(temp.path(), "www", false);
    let escaped = get(&site, "polywright://site/site%3Apreview/key.txt");
    assert_eq!(
        (escaped.status, text(&escaped).as_str()),
        (403, "key.txt leads outside its folder")
    );
    let part = ranged(
        &site,
        "GET",
        "polywright://site/site%3Apreview/key.txt",
        "bytes=0-1",
    );
    assert_eq!(part.status, 403, "nor in part");
    let pipes = PipeStore::new();
    let server = Server::new(URLS, pipes.clone());
    let page = builtin_page(temp.path(), "m:arm", "model3d");
    let piped = |seq, path: String| {
        let file = Piped::File {
            path,
            mime: Mime::parse("text/plain").expect("mime"),
            neighbours: true,
        };
        pipes.put("m:arm", "src", seq, file).expect("kept");
    };
    piped(1, "www/key.txt".to_owned());
    let name = outside
        .path()
        .file_name()
        .and_then(|name| name.to_str())
        .expect("a name");
    piped(2, format!("../{name}/key.txt"));
    for uri in [
        "polywright://pipe/m%3Aarm/src/1/key.txt",
        "polywright://pipe/m%3Aarm/src/2/key.txt",
    ] {
        let response = server.serve(&page, "GET", uri, None);
        assert_eq!(response.status, 403, "{uri}: {}", text(&response));
    }
}

#[cfg(unix)]
#[test]
fn a_declared_link_into_git_is_refused() {
    let temp = project();
    std::os::unix::fs::symlink(temp.path().join(".git"), temp.path().join("models/repo"))
        .expect("link");
    std::os::unix::fs::symlink(
        temp.path().join(".git/config"),
        temp.path().join("docs/config.md"),
    )
    .expect("link");
    let page = panel_page(temp.path(), &["models/**", "docs/config.md"], &[]);
    let refused = |path: &str| {
        (
            403,
            format!("{path} leads into .git, which belongs to version control"),
        )
    };
    let whole = get(&page, "polywright://project/models/repo/config");
    assert_eq!((whole.status, text(&whole)), refused("models/repo/config"));
    let file = get(&page, "polywright://project/docs/config.md");
    assert_eq!((file.status, text(&file)), refused("docs/config.md"));
    let part = ranged(
        &page,
        "GET",
        "polywright://project/docs/config.md",
        "bytes=0-1",
    );
    assert_eq!((part.status, text(&part)), refused("docs/config.md"));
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
        ("a.ico", "image/x-icon"),
        ("a.ktx2", "image/ktx2"),
        ("a.hdr", "image/vnd.radiance"),
        ("a.stl", "model/stl"),
        ("a.mp4", "video/mp4"),
        ("a.m4v", "video/mp4"),
        ("a.MOV", "video/quicktime"),
        ("a.webm", "video/webm"),
        ("a.mp3", "audio/mpeg"),
        ("a.wav", "audio/wav"),
        ("a.ogg", "audio/ogg"),
        ("a.flac", "audio/flac"),
        ("a.aac", "audio/aac"),
        ("a.m4a", "audio/mp4"),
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

#[test]
fn ranges_parse_one_byte_range_only() {
    assert_eq!(parse_range("bytes=0-99"), Some(Wanted::From(0, Some(99))));
    assert_eq!(parse_range(" bytes= 5 - "), Some(Wanted::From(5, None)));
    assert_eq!(parse_range("bytes=-20"), Some(Wanted::Last(20)));
    for header in [
        "bytes=-0",
        "bytes=9-1",
        "bytes=0-1,4-5",
        "items=0-1",
        "bytes=a-",
        "bytes=5",
        "bytes=1-b",
        "bytes=a-5",
    ] {
        assert_eq!(parse_range(header), None, "{header}");
    }
}

#[test]
fn a_video_is_served_in_parts_past_the_cap() {
    let temp = project();
    std::fs::write(temp.path().join("models/clip.mp4"), b"0123456789").expect("write");
    let page = panel_page(temp.path(), &["models/*.mp4"], &[]);
    let clip = "polywright://project/models/clip.mp4";
    let ask = |range: &str| ranged(&page, "GET", clip, range);
    let part = ask("bytes=2-4");
    assert_eq!((part.status, text(&part).as_str()), (206, "234"));
    assert_eq!(part.header("Content-Range"), Some("bytes 2-4/10"));
    assert_eq!(part.header("Accept-Ranges"), Some("bytes"));
    assert_eq!(part.header("Content-Type"), Some("video/mp4"));
    let rest = ask("bytes=7-");
    assert_eq!(
        (text(&rest).as_str(), rest.header("Content-Range")),
        ("789", Some("bytes 7-9/10"))
    );
    let past = ask("bytes=8-100");
    assert_eq!(past.header("Content-Range"), Some("bytes 8-9/10"));
    assert_eq!(text(&ask("bytes=-3")), "789");
    assert_eq!(text(&ask("bytes=-30")), "0123456789");
    let none = ask("bytes=10-");
    assert_eq!(none.status, 416);
    assert_eq!(none.header("Content-Range"), Some("bytes */10"));
    // A range that does not parse is answered whole.
    let whole = ask("bytes=x");
    assert_eq!((whole.status, text(&whole).as_str()), (200, "0123456789"));
    // HEAD keeps the range's headers, without the bytes.
    let head = ranged(&page, "HEAD", clip, "bytes=0-1");
    assert_eq!((head.status, head.body.len()), (206, 0));
    // A part of an undeclared or missing file is refused like the whole.
    let other = ranged(
        &page,
        "GET",
        "polywright://project/docs/parts.md",
        "bytes=0-1",
    );
    assert_eq!(other.status, 403);
    std::fs::remove_file(temp.path().join("models/clip.mp4")).expect("remove");
    assert_eq!(ask("bytes=0-1").status, 404);
    // A built-in page ignores a range.
    let video = builtin_page(temp.path(), "v:c", "video");
    let player = ranged(
        &video,
        "GET",
        "polywright://builtin/video/player.js",
        "bytes=0-1",
    );
    assert_eq!(player.status, 200);
    // A large file's part is read on its own.
    let big = temp.path().join("models/huge.mp4");
    let file = std::fs::File::create(&big).expect("create");
    file.set_len(SERVE_CAP + 10).expect("sparse file");
    let huge = "polywright://project/models/huge.mp4";
    let tail = ranged(&page, "GET", huge, "bytes=-4");
    assert_eq!((tail.status, tail.body.len()), (206, 4));
    let capped = ranged(&page, "GET", huge, "bytes=0-");
    assert_eq!(capped.body.len() as u64, SERVE_CAP);
}

#[cfg(unix)]
#[test]
fn a_part_of_a_file_that_cannot_be_read_is_refused() {
    use std::os::unix::fs::PermissionsExt;
    let temp = project();
    let clip = temp.path().join("models/locked.mp4");
    std::fs::write(&clip, b"0123").expect("write");
    std::fs::set_permissions(&clip, std::fs::Permissions::from_mode(0o000)).expect("lock");
    let page = panel_page(temp.path(), &["models/*.mp4"], &[]);
    let response = ranged(
        &page,
        "GET",
        "polywright://project/models/locked.mp4",
        "bytes=0-1",
    );
    std::fs::set_permissions(&clip, std::fs::Permissions::from_mode(0o644)).expect("unlock");
    assert_eq!(response.status, 403, "{}", text(&response));
}

#[test]
fn a_site_is_served_as_it_is_from_its_folder_only() {
    let temp = project();
    let site = site_page(temp.path(), "site", true);
    let page = get(&site, "polywright://site/site%3Apreview/");
    assert_eq!(page.status, 200);
    assert_eq!(
        text(&page),
        "<!doctype html><head><title>Site</title></head>",
        "no import map, no bridge"
    );
    assert_eq!(
        page.header("Content-Security-Policy"),
        Some(csp::site_policy(&site, URLS).as_str())
    );
    assert_eq!(
        page.header("Access-Control-Allow-Origin"),
        Some("polywright://site")
    );
    let css = ranged(
        &site,
        "GET",
        "polywright://site/site%3Apreview/css/app.css",
        "bytes=0-3",
    );
    assert_eq!((css.status, text(&css).as_str()), (206, "body"));
    assert_eq!(
        get(&site, "polywright://site/site%3Apreview/missing.html").status,
        404
    );
    assert_eq!(
        get(&site, "polywright://project/docs/parts.md").status,
        403,
        "a site declares no project files"
    );
}

#[test]
fn piped_bytes_are_served_whole_or_in_part() {
    let temp = project();
    let pipes = PipeStore::new();
    let server = Server::new(URLS, pipes.clone());
    let page = builtin_page(temp.path(), "v:clip", "video");
    let mime = Mime::parse("video/mp4").expect("mime");
    let payload = Payload::new(mime, Arc::from(&b"0123456789"[..]));
    pipes
        .put("v:clip", "src", 3, Piped::Bytes(payload))
        .expect("kept");
    let uri = "polywright://pipe/v%3Aclip/src/3";
    let whole = server.serve(&page, "GET", uri, None);
    assert_eq!((whole.status, text(&whole).as_str()), (200, "0123456789"));
    assert_eq!(whole.header("content-type"), Some("video/mp4"));
    let part = server.serve(&page, "GET", uri, Some("bytes=-3"));
    assert_eq!((part.status, text(&part).as_str()), (206, "789"));
    assert_eq!(part.header("Content-Range"), Some("bytes 7-9/10"));
    let none = server.serve(&page, "GET", uri, Some("bytes=10-"));
    assert_eq!(
        (none.status, none.header("Content-Range")),
        (416, Some("bytes */10"))
    );
    let gone = server.serve(&page, "GET", "polywright://pipe/v%3Aclip/src/4", None);
    assert_eq!(
        (gone.status, text(&gone).as_str()),
        (404, "src #4 is no longer kept")
    );
}

#[test]
fn a_piped_file_is_read_from_the_project_with_a_gltfs_neighbours() {
    let temp = project();
    let pipes = PipeStore::new();
    let server = Server::new(URLS, pipes.clone());
    let page = builtin_page(temp.path(), "m:arm", "model3d");
    let file = |path: &str, mime: &str, neighbours| Piped::File {
        path: path.to_owned(),
        mime: Mime::parse(mime).expect("mime"),
        neighbours,
    };
    pipes
        .put(
            "m:arm",
            "src",
            1,
            file("models/arm/v2/arm.gltf", "model/gltf+json", true),
        )
        .expect("kept");
    pipes
        .put(
            "m:arm",
            "src",
            2,
            file("models/robot.glb", "model/gltf-binary", false),
        )
        .expect("kept");
    pipes
        .put(
            "m:arm",
            "src",
            3,
            file("docs/../.git/config", "text/plain", false),
        )
        .expect("kept");
    pipes
        .put("m:arm", "src", 4, file("README", "text/plain", false))
        .expect("kept");
    let get = |uri: &str| server.serve(&page, "GET", uri, None);
    let gltf = get("polywright://pipe/m%3Aarm/src/1/arm.gltf");
    assert_eq!((gltf.status, text(&gltf).as_str()), (200, "{}"));
    assert_eq!(gltf.header("content-type"), Some("model/gltf+json"));
    let bin = get("polywright://pipe/m%3Aarm/src/1/arm.bin");
    assert_eq!((bin.status, text(&bin).as_str()), (200, "BIN"));
    assert_eq!(bin.header("content-type"), Some("application/octet-stream"));
    let glb = get("polywright://pipe/m%3Aarm/src/2");
    assert_eq!(
        (glb.status, glb.header("content-type")),
        (200, Some("model/gltf-binary"))
    );
    let part = server.serve(
        &page,
        "GET",
        "polywright://pipe/m%3Aarm/src/2/robot.glb",
        Some("bytes=0-3"),
    );
    assert_eq!((part.status, text(&part).as_str()), (206, "glTF"));
    let beside = get("polywright://pipe/m%3Aarm/src/2/notes.txt");
    assert_eq!(
        (beside.status, text(&beside).as_str()),
        (403, "notes.txt is not the file src #2 names")
    );
    let escape = get("polywright://pipe/m%3Aarm/src/1/../../robot.glb");
    assert_eq!(escape.status, 403);
    assert_eq!(get("polywright://pipe/m%3Aarm/src/3").status, 403);
    assert_eq!(get("polywright://pipe/m%3Aarm/src/4").status, 404);
}

#[test]
fn a_pages_own_inline_scripts_are_allowed_where_it_is_served() {
    let temp = project();
    let root = temp.path();
    let html = "<!doctype html><head></head><script>go()</script>";
    for path in [
        ".polywright/panels/model/inline.html",
        "site/inline.html",
        "docs/inline.html",
    ] {
        std::fs::write(root.join(path), html).expect("write");
    }
    let allows = |response: &Response| {
        let policy = response
            .header("Content-Security-Policy")
            .unwrap_or_default();
        policy.contains(&format!("'{}'", csp::hash("go()")))
    };
    let panel = panel_page(root, &["docs/*.html"], &[]);
    let served = get(&panel, "polywright://panel/model/inline.html");
    assert!(allows(&served), "{served:?}");
    let head = server().serve(&panel, "HEAD", "polywright://panel/model/inline.html", None);
    assert!(head.body.is_empty() && allows(&head));
    let project_file = get(&panel, "polywright://project/docs/inline.html");
    assert_eq!(project_file.status, 200);
    assert!(
        !allows(&project_file),
        "a project file is not the panel's page"
    );
    assert!(!allows(&get(
        &panel,
        "polywright://panel/model/missing.html"
    )));
    let site = site_page(root, "site", false);
    let site_html = get(&site, "polywright://site/site%3Apreview/inline.html");
    assert!(allows(&site_html), "{site_html:?}");
    let script = get(&panel, "polywright://panel/model/main.js");
    assert_eq!(
        script.header("Content-Security-Policy"),
        Some(csp::policy(&panel, URLS).as_str())
    );
}
