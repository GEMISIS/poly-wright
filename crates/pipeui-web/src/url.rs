//! The protocol's addresses: what a page is loaded from, what each request
//! asks for, and whether a navigation or a message comes from the view's
//! own page. The scheme is the host's ([`Urls::scheme`]).
//!
//! | Address | Serves |
//! |---|---|
//! | `<scheme>://panel/<id>/<path>` | the panel's own folder |
//! | `<scheme>://builtin/<name>/<path>` | one of the built-in pages |
//! | `<scheme>://project/<path>` | a project file the view declared |
//! | `<scheme>://project/` | the declared files that exist, as JSON |
//! | `<scheme>://lib/<name>@<version>/<path>` | a bundled library |
//! | `<scheme>://pipe/<instance>/<port>/<seq>[/<name>]` | a payload handed over by address |
//! | `<scheme>://site/<instance>/<path>` | a served project folder |
//!
//! WebView2 has no custom schemes, so on Windows the same addresses are
//! `https://<scheme>.<host>/…` ([`UrlStyle::Https`]); `wry` hands the
//! protocol handler the `<scheme>://` form either way.

use pipeui_core::path::project_path_error;

use crate::{Source, WebPage};

/// The host of a panel's own folder.
pub const PANEL: &str = "panel";
/// The host of the built-in pages.
pub const BUILTIN: &str = "builtin";
/// The host of the project files a view declared.
pub const PROJECT: &str = "project";
/// The host of the bundled libraries.
pub const LIB: &str = "lib";
/// The host of payloads handed over by address.
pub const PIPE: &str = "pipe";
/// The host of served project folders.
pub const SITE: &str = "site";

/// How the webview spells the protocol's addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrlStyle {
    /// `<scheme>://<host>/…`: WKWebView (and WebKitGTK).
    Custom,
    /// `https://<scheme>.<host>/…`: WebView2.
    Https,
}

/// The protocol's addresses: the host's scheme, spelled as its webview
/// spells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Urls {
    /// The scheme, such as `polywright`: lowercase ASCII letters.
    pub scheme: &'static str,
    /// How the webview spells it.
    pub style: UrlStyle,
}

impl Urls {
    /// The addresses under `scheme`, spelled in `style`.
    pub const fn new(scheme: &'static str, style: UrlStyle) -> Self {
        Self { scheme, style }
    }

    /// The origin of `host`, such as `polywright://panel`.
    pub fn origin(self, host: &str) -> String {
        match self.style {
            UrlStyle::Custom => format!("{}://{host}", self.scheme),
            UrlStyle::Https => format!("https://{}.{host}", self.scheme),
        }
    }

    /// The folder `page`'s own files are served from, with a trailing `/`:
    /// the only place it may navigate to, and the only page whose messages
    /// count.
    pub fn home(self, page: &WebPage) -> String {
        match &page.source {
            Source::Panel { panel, .. } => format!("{}/{panel}/", self.origin(PANEL)),
            Source::Builtin { name, .. } => format!("{}/{name}/", self.origin(BUILTIN)),
            Source::Site { .. } => {
                format!("{}/{}/", self.origin(SITE), encode_component(&page.key))
            }
        }
    }

    /// The address `page` is loaded from.
    pub fn page_url(self, page: &WebPage) -> String {
        match &page.source {
            Source::Panel { page: file, .. } | Source::Site { page: file, .. } => {
                format!("{}{}", self.home(page), encode(file))
            }
            Source::Builtin { query, .. } if query.is_empty() => {
                format!("{}index.html", self.home(page))
            }
            Source::Builtin { query, .. } => format!("{}index.html?{query}", self.home(page)),
        }
    }

    /// Whether `url` is in `page`'s own folder.
    pub fn is_own(self, url: &str, page: &WebPage) -> bool {
        url.strip_prefix(&self.home(page))
            .is_some_and(|rest| !rest.is_empty())
    }

    /// The address of the payload `seq` on the view `key`'s `port`, ending
    /// with `name` when it is a file (so a glTF's neighbours resolve
    /// beside it).
    pub fn pipe_url(self, key: &str, port: &str, seq: u64, name: Option<&str>) -> String {
        let base = format!(
            "{}/{}/{}/{seq}",
            self.origin(PIPE),
            encode_component(key),
            encode_component(port)
        );
        match name {
            Some(name) => format!("{base}/{}", encode(name)),
            None => base,
        }
    }
}

/// What a request asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// A file in the panel's folder.
    Panel {
        /// The folder, relative to the project root.
        folder: String,
        /// The file, relative to the folder.
        file: String,
    },
    /// A file of a built-in page.
    Builtin {
        /// The page.
        name: String,
        /// The file, relative to the page's folder.
        file: String,
    },
    /// A project file, relative to the root.
    Project(String),
    /// The declared project files that exist.
    Listing,
    /// A bundled library's file, such as `three@0.186.1/build/three.module.js`.
    Lib(String),
    /// A payload the host handed over by address.
    Pipe {
        /// The port it was delivered on.
        port: String,
        /// Its sequence number.
        seq: u64,
        /// What follows, for a file: its own name, or a neighbour's path.
        rest: String,
    },
    /// A file of the view's served folder.
    Site {
        /// The folder, relative to the project root.
        dir: String,
        /// The file, relative to the folder.
        file: String,
    },
}

/// Why a request is refused, and the HTTP status that says so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// The status.
    pub status: u16,
    /// Why, for the page's console.
    pub why: String,
}

impl Refusal {
    /// A refusal with `status`.
    pub(crate) fn new(status: u16, why: impl Into<String>) -> Self {
        Self {
            status,
            why: why.into(),
        }
    }
}

/// What `uri` (`<scheme>://<host>/<path>`) asks of `page`.
///
/// # Errors
///
/// A [`Refusal`] for anything but the protocol's hosts, another view's
/// folder, a path that is not a plain relative path once decoded, or bad
/// escapes.
pub fn route(uri: &str, page: &WebPage, urls: Urls) -> Result<Route, Refusal> {
    let scheme = urls.scheme;
    let rest = uri
        .strip_prefix(&format!("{scheme}://"))
        .ok_or_else(|| Refusal::new(400, format!("{uri} is not a {scheme}: address")))?;
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let (host, raw) = rest.split_once('/').unwrap_or((rest, ""));
    let path = decode(raw)?;
    let (folder, file) = path.split_once('/').unwrap_or((&path, ""));
    let own = || {
        Refusal::new(
            403,
            format!("a web view reads only its own folder, not {folder:?}"),
        )
    };
    match (host, &page.source) {
        (
            PANEL,
            Source::Panel {
                panel,
                folder: own_folder,
                ..
            },
        ) if folder == panel => Ok(Route::Panel {
            folder: own_folder.clone(),
            file: plain(file)?,
        }),
        (BUILTIN, Source::Builtin { name, .. }) if folder == name => Ok(Route::Builtin {
            name: name.clone(),
            file: plain(file)?,
        }),
        (SITE, Source::Site { dir, .. }) if folder == page.key => Ok(Route::Site {
            dir: dir.clone(),
            file: match file {
                "" => "index.html".to_owned(),
                file if file.ends_with('/') => plain(&format!("{file}index.html"))?,
                file => plain(file)?,
            },
        }),
        (PANEL | BUILTIN | SITE, _) => Err(own()),
        (PIPE, _) => pipe(raw, page),
        (PROJECT, _) if path.is_empty() => Ok(Route::Listing),
        (PROJECT, _) => plain(&path).map(Route::Project),
        (LIB, _) => plain(&path).map(Route::Lib),
        (other, _) => Err(Refusal::new(
            404,
            format!(
                "{scheme}://{other}/ is not served; the hosts are panel, builtin, project, \
                 lib, pipe and site"
            ),
        )),
    }
}

/// `path` when it is a plain relative path.
fn plain(path: &str) -> Result<String, Refusal> {
    match project_path_error(path) {
        None => Ok(path.to_owned()),
        Some(why) => Err(Refusal::new(403, why)),
    }
}

/// What the still-escaped `raw` (`<instance>/<port>/<seq>[/<rest>]`) asks
/// of `page`: only its own payloads.
fn pipe(raw: &str, page: &WebPage) -> Result<Route, Refusal> {
    // Each part decodes: the whole path did, and no escape spans a `/`.
    let mut parts = raw
        .splitn(4, '/')
        .map(|part| decode(part).unwrap_or_default());
    let mut next = || parts.next().unwrap_or_default();
    let (instance, port, seq, rest) = (next(), next(), next(), next());
    if instance != page.key {
        return Err(Refusal::new(
            403,
            format!("a web view reads only its own payloads, not {instance:?}'s"),
        ));
    }
    let seq = seq
        .parse()
        .map_err(|_| Refusal::new(404, format!("{seq:?} is not a payload's number")))?;
    let rest = match rest.as_str() {
        "" => rest,
        rest => plain(rest)?,
    };
    Ok(Route::Pipe { port, seq, rest })
}

/// `path` with its `%XX` escapes decoded, as UTF-8.
pub(crate) fn decode(path: &str) -> Result<String, Refusal> {
    let bad = || Refusal::new(400, format!("{path:?} has a bad %-escape"));
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        if byte == b'%' {
            let hex = bytes
                .get(at + 1..at + 3)
                .filter(|hex| hex.iter().all(u8::is_ascii_hexdigit))
                .ok_or_else(bad)?;
            let value = hex.iter().fold(0, |value, digit| {
                value * 16 + char::from(*digit).to_digit(16).unwrap_or_default()
            });
            out.push(u8::try_from(value).unwrap_or_default());
            at += 3;
        } else {
            out.push(byte);
            at += 1;
        }
    }
    String::from_utf8(out).map_err(|_| bad())
}

/// `path` with everything but unreserved characters and `/` escaped.
pub fn encode(path: &str) -> String {
    escape(path, b"/")
}

/// `text` escaped for a query value or one path part: everything but
/// unreserved characters.
pub fn encode_component(text: &str) -> String {
    escape(text, b"")
}

/// `text` with everything but unreserved characters and `keep` escaped.
fn escape(text: &str, keep: &[u8]) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) || keep.contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests;
