//! Answering the protocol's requests: [`Server::serve`] turns one request
//! into a [`Response`], reading from the disk or the [`PipeStore`]. The
//! adapter calls it off the UI thread and hands the response to the
//! webview.
//!
//! - A file in the panel's folder is served if it stays in the folder once
//!   links are followed. An HTML page gets the import map at the top of its
//!   `<head>`, as a built-in page does.
//! - A project file is served only if the view declared it (a path or a
//!   glob), and it stays in the project once links are followed.
//!   `project/` lists the declared files that exist.
//! - A bundled library file or built-in page file is served from the
//!   binary.
//! - A piped payload is served from the store: its bytes, or the project
//!   file it names (and, for a glTF, the files beside it).
//! - A served site's file is served if it stays in the site's folder once
//!   links are followed, exactly as it is on disk: no import map, no
//!   bridge.
//!
//! Each is at most [`SERVE_CAP`] bytes, with its MIME type, and every
//! response carries the view's content security policy; an HTML page from
//! the panel's folder or the site is also allowed its own inline scripts,
//! by their hashes ([`csp::inline_hashes`]). Only `GET` and
//! `HEAD` are answered. A project file, a piped payload or a site file may
//! also be asked for in part, with one `Range: bytes=…`, as a media
//! element does: the part is read on its own, so a long video plays from a
//! file larger than the cap.

use std::collections::BTreeSet;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use pipeui_core::path::{declares, project_path_error};

use crate::builtin::{self, BuiltinFile};
use crate::pipe::{PipeStore, Piped};
use crate::url::{BUILTIN, PANEL, Refusal, Route, SITE, Urls, route};
use crate::{SERVE_CAP, Source, WebPage, csp, libs};

/// The most files `project/` lists.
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

/// What answers the protocol. Cheap to clone, and `Send`, for the thread
/// each request is answered on.
#[derive(Debug, Clone)]
pub struct Server {
    /// How addresses are spelled.
    urls: Urls,
    /// The payloads handed over by address.
    pipes: PipeStore,
    /// The built-in pages' files.
    builtins: &'static [BuiltinFile],
}

/// The headers a response adds.
type Headers = Vec<(&'static str, String)>;

/// A found body: its status, content type and bytes.
type Found = (u16, String, Vec<u8>);

impl Server {
    /// A server spelling addresses with `urls`, reading piped payloads
    /// from `pipes`, with the built-in pages.
    pub fn new(urls: Urls, pipes: PipeStore) -> Self {
        Self {
            urls,
            pipes,
            builtins: builtin::FILES,
        }
    }

    /// The same server with `builtins` as its built-in pages' files.
    pub fn with_builtins(mut self, builtins: &'static [BuiltinFile]) -> Self {
        self.builtins = builtins;
        self
    }

    /// How it spells addresses.
    pub fn urls(&self) -> Urls {
        self.urls
    }

    /// Answer `method` on `uri` for `page`, with the request's `Range`
    /// header, if it has one. A single byte range of a project file, a
    /// piped payload or a site file is answered with `206` and that part
    /// (or `416` when there is no such part); any other range is ignored.
    pub fn serve(&self, page: &WebPage, method: &str, uri: &str, range: Option<&str>) -> Response {
        let wanted = range.and_then(parse_range);
        let mut extra = Vec::new();
        let mut own_page = false;
        let found = match method {
            "GET" | "HEAD" => route(uri, page, self.urls).and_then(|route| {
                own_page = matches!(route, Route::Panel { .. } | Route::Site { .. });
                self.read(page, &route, wanted, &mut extra)
            }),
            other => Err(Refusal::new(
                405,
                format!("{other} is not served; only GET is"),
            )),
        };
        let (status, content_type, mut body) = found.unwrap_or_else(|refusal| {
            (
                refusal.status,
                "text/plain; charset=utf-8".to_owned(),
                refusal.why.into_bytes(),
            )
        });
        // A page from the panel's folder or the site runs its own inline
        // scripts: the policy allows each by its hash.
        let inline = match own_page && status == 200 && content_type.starts_with("text/html") {
            true => csp::inline_hashes(&body),
            false => Vec::new(),
        };
        if method == "HEAD" {
            body.clear();
        }
        let origin = match page.source {
            Source::Panel { .. } => self.urls.origin(PANEL),
            Source::Builtin { .. } => self.urls.origin(BUILTIN),
            Source::Site { .. } => self.urls.origin(SITE),
        };
        let mut headers = vec![
            ("Content-Type", content_type),
            (
                "Content-Security-Policy",
                csp::policy_with(page, self.urls, &inline),
            ),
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

    /// What `route` names, in part when `wanted` says so and the route
    /// can be read in part.
    fn read(
        &self,
        page: &WebPage,
        route: &Route,
        wanted: Option<Wanted>,
        headers: &mut Headers,
    ) -> Result<Found, Refusal> {
        let whole = |content_type: &str, body: Vec<u8>| Ok((200, content_type.to_owned(), body));
        match route {
            Route::Panel { folder, file } => {
                let folder = page.root.join(folder);
                let bytes = capped(&page.root, &folder, &folder.join(file), file)?;
                whole(mime(file), self.page_bytes(file, bytes))
            }
            Route::Builtin { name, file } => builtin::get(self.builtins, name, file)
                .map(|bytes| (mime(file), self.page_bytes(file, bytes.to_vec())))
                .ok_or_else(|| Refusal::new(404, format!("{file} is not part of the {name} page")))
                .and_then(|(content_type, body)| whole(content_type, body)),
            Route::Project(path) => {
                declared(page, path)?;
                file(&page.root, &page.root, path, path, wanted, headers)
            }
            Route::Listing => {
                let listed =
                    serde_json::to_vec(&listing(page, MAX_LISTED, MAX_VISITED)).unwrap_or_default();
                whole("application/json", listed)
            }
            Route::Lib(path) => libs::get(path)
                .ok_or_else(|| Refusal::new(404, format!("{path} is not a bundled library file")))
                .and_then(|bytes| whole(mime(path), bytes.to_vec())),
            Route::Pipe { port, seq, rest } => self.pipe(page, port, *seq, rest, wanted, headers),
            Route::Site { dir, file: name } => {
                let folder = page.root.join(dir);
                file(&page.root, &folder, name, name, wanted, headers)
            }
        }
    }

    /// The piped payload `seq` on `page`'s `port`, or, for a file, the
    /// file `rest` names: its own name, or a neighbour's path when it may.
    fn pipe(
        &self,
        page: &WebPage,
        port: &str,
        seq: u64,
        rest: &str,
        wanted: Option<Wanted>,
        headers: &mut Headers,
    ) -> Result<Found, Refusal> {
        let gone = || Refusal::new(404, format!("{port} #{seq} is no longer kept"));
        match self.pipes.get(&page.key, port, seq).ok_or_else(gone)? {
            Piped::Bytes(payload) => {
                let content_type = payload.mime.to_string();
                Ok(match wanted {
                    Some(wanted) => {
                        let (status, body) = slice(&payload.data, wanted, headers);
                        (status, content_type, body)
                    }
                    None => (200, content_type, payload.data.to_vec()),
                })
            }
            Piped::File {
                path,
                mime,
                neighbours,
            } => {
                let (folder, name) = path.rsplit_once('/').unwrap_or(("", &path));
                let target = match (rest, neighbours) {
                    ("", _) => name.to_owned(),
                    (rest, _) if rest == name => name.to_owned(),
                    (rest, true) => rest.to_owned(),
                    (rest, false) => {
                        return Err(Refusal::new(
                            403,
                            format!("{rest} is not the file {port} #{seq} names"),
                        ));
                    }
                };
                let within = page.root.join(folder);
                let shown = match folder {
                    "" => target.clone(),
                    folder => format!("{folder}/{target}"),
                };
                let found = file(&page.root, &within, &target, &shown, wanted, headers)?;
                Ok(match target == name {
                    true => (found.0, mime.to_string(), found.2),
                    false => found,
                })
            }
        }
    }

    /// `bytes` of `file`, with the import map in it when it is an HTML
    /// page.
    fn page_bytes(&self, file: &str, bytes: Vec<u8>) -> Vec<u8> {
        match is_html(file) {
            true => with_import_map(&bytes, self.urls),
            false => bytes,
        }
    }
}

/// The file `name` in `within` (shown as `shown`), out of the `.git`
/// folders of the project at `root`: whole, or the part `wanted`.
fn file(
    root: &Path,
    within: &Path,
    name: &str,
    shown: &str,
    wanted: Option<Wanted>,
    headers: &mut Headers,
) -> Result<Found, Refusal> {
    let full = within.join(name);
    match wanted {
        Some(wanted) => part(root, within, &full, shown, wanted, headers)
            .map(|(status, body)| (status, mime(name).to_owned(), body)),
        None => capped(root, within, &full, shown).map(|body| (200, mime(name).to_owned(), body)),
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
/// and the project at `root` once links are followed, and out of the
/// project's `.git` folders, in any letter case: a declared path may be a
/// link into one.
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
    // `within` may itself be a link out of the project (a served folder
    // or a piped file's folder), so the project bounds the file too.
    let contained = full.starts_with(&within) && full.starts_with(&root);
    match (contained, in_git) {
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

/// The part `wanted` of the file `file` (shown as `name`): at most
/// [`SERVE_CAP`] bytes of it, read on their own, with its `Content-Range`
/// added to `headers` (`bytes */<size>` when the file has no such part).
fn part(
    root: &Path,
    within: &Path,
    file: &Path,
    name: &str,
    wanted: Wanted,
    headers: &mut Headers,
) -> Result<(u16, Vec<u8>), Refusal> {
    let full = inside(root, within, file, name)?;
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
        .map_err(|e| unreadable(name, &e))?;
    ranged(size, first, bytes, headers)
        .map_err(|()| Refusal::new(416, format!("{name} has no byte {first}")))
}

/// The part `wanted` of the in-memory `data`, with its status and its
/// `Content-Range` added to `headers`.
fn slice(data: &[u8], wanted: Wanted, headers: &mut Headers) -> (u16, Vec<u8>) {
    let size = data.len() as u64;
    let (first, last) = span(wanted, size);
    let bytes = data
        .get(first as usize..=last as usize)
        .map(<[u8]>::to_vec)
        .unwrap_or_default();
    ranged(size, first, bytes, headers).unwrap_or((416, Vec::new()))
}

/// `206` and `bytes`, which start at `first` of `size`, with their
/// `Content-Range` added to `headers`; `Err` (and `bytes */<size>`) when
/// there is no byte `first`.
fn ranged(
    size: u64,
    first: u64,
    bytes: Vec<u8>,
    headers: &mut Headers,
) -> Result<(u16, Vec<u8>), ()> {
    if first >= size {
        headers.push(("Content-Range", format!("bytes */{size}")));
        return Err(());
    }
    let last = (first + bytes.len() as u64).saturating_sub(1);
    headers.push(("Content-Range", format!("bytes {first}-{last}/{size}")));
    Ok((206, bytes))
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
                 matches it) in the element's capabilities.files"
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
            if project_path_error(&path).is_some() {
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
fn with_import_map(html: &[u8], urls: Urls) -> Vec<u8> {
    let tag = format!(
        "<script type=\"importmap\">{}</script>",
        libs::import_map(urls)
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
        "json" | "gltf" | "map" => "application/json",
        "md" | "txt" | "obj" | "mtl" | "csv" | "tsv" => "text/plain; charset=utf-8",
        "wasm" => "application/wasm",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "ktx2" => "image/ktx2",
        "hdr" => "image/vnd.radiance",
        "glb" => "model/gltf-binary",
        "stl" => "model/stl",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "flac" => "audio/flac",
        "aac" => "audio/aac",
        "m4a" => "audio/mp4",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests;
