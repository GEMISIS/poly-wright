//! Answering the protocol's requests: [`serve`] turns one request into a
//! [`Response`], reading from the disk. The adapter calls it off the UI
//! thread and hands the response to the webview.
//!
//! - A file in the panel's folder is served if it stays in the folder once
//!   links are followed. An HTML page gets the import map at the top of its
//!   `<head>`, as a built-in page does.
//! - A project file is served only if the view declared it (a path or a
//!   glob), and it stays in the project once links are followed.
//!   `polywright://project/` lists the declared files that exist.
//! - A bundled library file is served from the binary.
//!
//! Each is at most [`SERVE_CAP`] bytes, with its MIME type, and every
//! response carries the view's content security policy. Only `GET` and
//! `HEAD` are answered. A project file may also be asked for in part, with
//! one `Range: bytes=…` ([`serve_range`]), as a video player does: the part
//! is read on its own, so a long video plays from a file larger than the
//! cap.

use std::collections::BTreeSet;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use polywright_a2ui::web::declares;

use crate::url::{PANEL, Refusal, Route, UrlStyle, route};
use crate::{SERVE_CAP, Source, WebPage, builtin, csp, libs};

/// The most files `polywright://project/` lists.
pub const MAX_LISTED: usize = 2000;

/// The most folder entries one listing looks at.
pub const MAX_VISITED: usize = 50_000;

/// One response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    /// The HTTP status.
    pub status: u16,
    /// Its headers, in order.
    pub headers: Vec<(&'static str, String)>,
    /// Its body.
    pub body: Vec<u8>,
}

impl Response {
    /// The header `name`'s value, if it has one.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// Answer `method` on `uri` for `page`, spelling addresses in `style`.
pub fn serve(page: &WebPage, style: UrlStyle, method: &str, uri: &str) -> Response {
    serve_range(page, style, method, uri, None)
}

/// [`serve`], with the request's `Range` header, if it has one. A single
/// byte range of a project file is answered with `206` and that part (or
/// `416` when the file has no such part); any other range is ignored.
pub fn serve_range(
    page: &WebPage,
    style: UrlStyle,
    method: &str,
    uri: &str,
    range: Option<&str>,
) -> Response {
    let wanted = range.and_then(parse_range);
    let mut extra = Vec::new();
    let found = match method {
        "GET" | "HEAD" => route(uri, page).and_then(|route| match (&route, wanted) {
            (Route::Project(path), Some(wanted)) => part(page, path, wanted, &mut extra)
                .map(|(content_type, part)| (206, content_type, part)),
            _ => read(page, style, &route).map(|(content_type, body)| (200, content_type, body)),
        }),
        other => Err(Refusal::new(
            405,
            format!("{other} is not served; only GET is"),
        )),
    };
    let (status, content_type, mut body) = match found {
        Ok(found) => found,
        Err(refusal) => (
            refusal.status,
            "text/plain; charset=utf-8",
            refusal.why.into_bytes(),
        ),
    };
    if method == "HEAD" {
        body.clear();
    }
    let origin = match page.source {
        Source::Panel { .. } => style.origin(PANEL),
        Source::Builtin { .. } => style.origin(crate::url::BUILTIN),
    };
    let mut headers = vec![
        ("Content-Type", content_type.to_owned()),
        ("Content-Security-Policy", csp::policy(page, style)),
        ("X-Content-Type-Options", "nosniff".to_owned()),
        ("Cache-Control", "no-cache".to_owned()),
        ("Access-Control-Allow-Origin", origin),
        ("Accept-Ranges", "bytes".to_owned()),
    ];
    headers.extend(extra);
    Response {
        status,
        headers,
        body,
    }
}

/// The content type and bytes `route` names.
fn read(
    page: &WebPage,
    style: UrlStyle,
    route: &Route,
) -> Result<(&'static str, Vec<u8>), Refusal> {
    match route {
        Route::Panel { folder, file } => {
            let folder = page.root.join(folder);
            let bytes = capped(&page.root, &folder, &folder.join(file), file)?;
            Ok((mime(file), page_bytes(file, bytes, style)))
        }
        Route::Builtin { name, file } => builtin::get(name, file)
            .map(|bytes| (mime(file), page_bytes(file, bytes.to_vec(), style)))
            .ok_or_else(|| Refusal::new(404, format!("{file} is not part of the {name} page"))),
        Route::Project(path) => {
            declared(page, path)?;
            let bytes = capped(&page.root, &page.root, &page.root.join(path), path)?;
            Ok((mime(path), bytes))
        }
        Route::Listing => {
            let listed =
                serde_json::to_vec(&listing(page, MAX_LISTED, MAX_VISITED)).unwrap_or_default();
            Ok(("application/json", listed))
        }
        Route::Lib(path) => libs::get(path)
            .map(|bytes| (mime(path), bytes.to_vec()))
            .ok_or_else(|| Refusal::new(404, format!("{path} is not a bundled library file"))),
    }
}

/// `bytes` of `file`, with the import map in it when it is an HTML page.
fn page_bytes(file: &str, bytes: Vec<u8>, style: UrlStyle) -> Vec<u8> {
    match is_html(file) {
        true => with_import_map(&bytes, style),
        false => bytes,
    }
}

/// Why `name` could not be read, from `e`.
fn unreadable(name: &str, e: &io::Error) -> Refusal {
    match e.kind() {
        io::ErrorKind::NotFound => Refusal::new(404, format!("{name} doesn't exist")),
        _ => Refusal::new(403, format!("{name} can't be read: {e}")),
    }
}

/// Where `file` (shown as `name`) really is, if it stays inside `within`
/// once links are followed, and out of the `.git` folders of the project at
/// `root`, in any letter case: a declared path may be a link into one.
fn inside(root: &Path, within: &Path, file: &Path, name: &str) -> Result<PathBuf, Refusal> {
    let missing = |e: io::Error| unreadable(name, &e);
    let root = dunce::canonicalize(root).map_err(missing)?;
    let within = dunce::canonicalize(within).map_err(missing)?;
    let full = dunce::canonicalize(file).map_err(missing)?;
    let in_git = full.strip_prefix(&root).is_ok_and(|relative| {
        relative
            .components()
            .any(|part| part.as_os_str().eq_ignore_ascii_case(".git"))
    });
    match (full.starts_with(&within), in_git) {
        (true, false) => Ok(full),
        (true, true) => Err(Refusal::new(
            403,
            format!("{name} leads into .git, which belongs to version control"),
        )),
        (false, _) => Err(Refusal::new(
            403,
            format!("{name} leads outside its folder"),
        )),
    }
}

/// The bytes of `file` (shown as `name`), if it stays inside `within` once
/// links are followed, out of the `.git` folders of the project at `root`,
/// and is at most [`SERVE_CAP`] bytes.
fn capped(root: &Path, within: &Path, file: &Path, name: &str) -> Result<Vec<u8>, Refusal> {
    let full = inside(root, within, file, name)?;
    let mut bytes = Vec::new();
    std::fs::File::open(&full)
        .and_then(|file| file.take(SERVE_CAP + 1).read_to_end(&mut bytes))
        .map_err(|e| unreadable(name, &e))?;
    match bytes.len() as u64 > SERVE_CAP {
        true => Err(Refusal::new(
            413,
            format!("{name} is larger than the 100 MB limit"),
        )),
        false => Ok(bytes),
    }
}

/// A byte range a request asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wanted {
    /// From this byte to that one, both included, or to the end.
    From(u64, Option<u64>),
    /// The last this many bytes.
    Last(u64),
}

/// The one byte range a `Range` header asks for, such as `bytes=0-1023`,
/// `bytes=1024-` or `bytes=-500`; `None` for anything else (several
/// ranges, another unit, or nonsense), which is answered whole.
pub fn parse_range(header: &str) -> Option<Wanted> {
    let spec = header.trim().strip_prefix("bytes=")?.trim();
    let (start, end) = spec.split_once('-')?;
    let number = |text: &str| text.trim().parse::<u64>().ok();
    match (start.trim(), end.trim()) {
        ("", last) => number(last).filter(|last| *last > 0).map(Wanted::Last),
        (start, "") => number(start).map(|start| Wanted::From(start, None)),
        (start, end) => {
            let (start, end) = (number(start)?, number(end)?);
            (start <= end).then_some(Wanted::From(start, Some(end)))
        }
    }
}

/// The headers a response adds.
type Headers = Vec<(&'static str, String)>;

/// The part `wanted` of the declared project file `path` of `page`: at most
/// [`SERVE_CAP`] bytes of it, read on their own, with its `Content-Range`
/// added to `headers` (`bytes */<size>` when the file has no such part).
fn part(
    page: &WebPage,
    path: &str,
    wanted: Wanted,
    headers: &mut Headers,
) -> Result<(&'static str, Vec<u8>), Refusal> {
    declared(page, path)?;
    let full = inside(&page.root, &page.root, &page.root.join(path), path)?;
    let (size, first, bytes) = std::fs::File::open(&full)
        .and_then(|file| file.metadata().map(|metadata| (file, metadata.len())))
        .and_then(|(mut file, size)| {
            let (first, last) = span(wanted, size);
            let length = match first < size {
                true => (last - first + 1).min(SERVE_CAP),
                false => 0,
            };
            let mut bytes = Vec::new();
            file.seek(SeekFrom::Start(first.min(size)))
                .and_then(|_| file.take(length).read_to_end(&mut bytes))
                .map(|_| (size, first, bytes))
        })
        .map_err(|e| unreadable(path, &e))?;
    if first >= size {
        headers.push(("Content-Range", format!("bytes */{size}")));
        return Err(Refusal::new(416, format!("{path} has no byte {first}")));
    }
    let last = (first + bytes.len() as u64).saturating_sub(1);
    headers.push(("Content-Range", format!("bytes {first}-{last}/{size}")));
    Ok((mime(path), bytes))
}

/// The first and last byte `wanted` names in a file of `size` bytes.
fn span(wanted: Wanted, size: u64) -> (u64, u64) {
    let end = size.saturating_sub(1);
    match wanted {
        Wanted::From(first, last) => (first, last.unwrap_or(u64::MAX).min(end)),
        Wanted::Last(count) => (size.saturating_sub(count), end),
    }
}

/// Refuse `path` unless `page` declared it.
fn declared(page: &WebPage, path: &str) -> Result<(), Refusal> {
    match declares(&page.files, path) {
        true => Ok(()),
        false => Err(Refusal::new(
            403,
            format!(
                "{path} isn't one of this view's declared files; list it (or a glob that \
                 matches it) in the WebView's capabilities.files"
            ),
        )),
    }
}

/// The declared project files that exist, sorted: each entry that names a
/// file, and the files each glob matches, looking only below the glob's
/// fixed folders and never inside `.git/` or `.polywright/worktrees/`.
/// Links are not followed. At most `max_listed` files, looking at most at
/// `max_visited` folder entries.
pub fn listing(page: &WebPage, max_listed: usize, max_visited: usize) -> Vec<String> {
    let mut found = BTreeSet::new();
    let mut walk = Walk {
        page,
        found: &mut found,
        visited: 0,
        max_listed,
        max_visited,
    };
    for entry in &page.files {
        let fixed: Vec<&str> = entry
            .split('/')
            .take_while(|part| !part.contains(['*', '?']))
            .collect();
        let start = fixed.join("/");
        if fixed.len() == entry.split('/').count() {
            let is_file = std::fs::symlink_metadata(page.root.join(&start))
                .is_ok_and(|metadata| metadata.is_file());
            if is_file && declares(&page.files, &start) {
                walk.found.insert(start);
            }
            continue;
        }
        walk.folder(&start);
    }
    found.into_iter().take(max_listed).collect()
}

/// One listing's walk through the project.
struct Walk<'a> {
    /// The view whose files are listed.
    page: &'a WebPage,
    /// The files found so far.
    found: &'a mut BTreeSet<String>,
    /// How many folder entries it has looked at.
    visited: usize,
    /// The most files it lists.
    max_listed: usize,
    /// The most folder entries it looks at.
    max_visited: usize,
}

impl Walk<'_> {
    /// Add the declared files below the project folder `folder`.
    fn folder(&mut self, folder: &str) {
        let Ok(entries) = std::fs::read_dir(self.page.root.join(folder)) else {
            return;
        };
        for entry in entries.flatten() {
            self.visited += 1;
            if self.visited > self.max_visited || self.found.len() >= self.max_listed {
                return;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = match folder {
                "" => name,
                folder => format!("{folder}/{name}"),
            };
            if polywright_a2ui::web::project_path_error(&path).is_some() {
                continue;
            }
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => self.folder(&path),
                Ok(kind) if kind.is_file() && declares(&self.page.files, &path) => {
                    self.found.insert(path);
                }
                _ => {}
            }
        }
    }
}

/// Whether `file` is an HTML page.
fn is_html(file: &str) -> bool {
    let lower = file.to_ascii_lowercase();
    lower.ends_with(".html") || lower.ends_with(".htm")
}

/// `html` with the import map as the first thing in its `<head>` (or, with
/// no `<head>`, just after the doctype), so it comes before any module.
fn with_import_map(html: &[u8], style: UrlStyle) -> Vec<u8> {
    let tag = format!(
        "<script type=\"importmap\">{}</script>",
        libs::import_map(style)
    );
    let lower = html.to_ascii_lowercase();
    let after = |open: &[u8]| {
        find(&lower, open)
            .filter(|start| {
                matches!(
                    lower.get(start + open.len()),
                    Some(b'>' | b' ' | b'\t' | b'\n' | b'\r')
                )
            })
            .and_then(|start| find(&lower[start..], b">").map(|end| start + end + 1))
    };
    let at = after(b"<head").or_else(|| after(b"<!doctype")).unwrap_or(0);
    let mut out = Vec::with_capacity(html.len() + tag.len());
    out.extend_from_slice(&html[..at]);
    out.extend_from_slice(tag.as_bytes());
    out.extend_from_slice(&html[at..]);
    out
}

/// Where `needle` first starts in `haystack`.
fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// The MIME type of `file`, by its extension.
pub fn mime(file: &str) -> &'static str {
    let extension = file
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "gltf" => "application/json",
        "md" | "txt" | "obj" | "mtl" | "csv" | "tsv" => "text/plain; charset=utf-8",
        "wasm" => "application/wasm",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ktx2" => "image/ktx2",
        "hdr" => "image/vnd.radiance",
        "glb" => "model/gltf-binary",
        "stl" => "model/stl",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests;
