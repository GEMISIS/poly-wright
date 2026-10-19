//! The protocol's addresses: what a page is loaded from, what each request
//! asks for, and whether a navigation or a message comes from the view's
//! own page.
//!
//! | Address | Serves |
//! |---|---|
//! | `polywright://panel/<id>/<path>` | the panel's own folder |
//! | `polywright://builtin/<name>/<path>` | one of PolyWright's own pages |
//! | `polywright://project/<path>` | a project file the view declared |
//! | `polywright://project/` | the declared files that exist, as JSON |
//! | `polywright://lib/<name>@<version>/<path>` | a bundled library |
//!
//! WebView2 has no custom schemes, so on Windows the same addresses are
//! `https://polywright.<host>/…` ([`UrlStyle::Https`]); `wry` hands the
//! protocol handler the `polywright://` form either way.

use polywright_a2ui::web::project_path_error;

use crate::{SCHEME, Source, WebPage};

/// The host of a panel's own folder.
pub const PANEL: &str = "panel";
/// The host of PolyWright's own pages.
pub const BUILTIN: &str = "builtin";
/// The host of the project files a view declared.
pub const PROJECT: &str = "project";
/// The host of the bundled libraries.
pub const LIB: &str = "lib";

/// How the webview spells the protocol's addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrlStyle {
    /// `polywright://<host>/…`: WKWebView (and WebKitGTK).
    Custom,
    /// `https://polywright.<host>/…`: WebView2.
    Https,
}

impl UrlStyle {
    /// The origin of `host`, such as `polywright://panel`.
    pub fn origin(self, host: &str) -> String {
        match self {
            Self::Custom => format!("{SCHEME}://{host}"),
            Self::Https => format!("https://{SCHEME}.{host}"),
        }
    }

    /// The folder `page`'s own files are served from, with a trailing `/`:
    /// the only place it may navigate to, and the only page whose messages
    /// count.
    pub fn home(self, page: &WebPage) -> String {
        match &page.source {
            Source::Panel { .. } => format!("{}/{}/", self.origin(PANEL), page.panel),
            Source::Builtin { name, .. } => format!("{}/{name}/", self.origin(BUILTIN)),
        }
    }

    /// The address `page` is loaded from.
    pub fn page_url(self, page: &WebPage) -> String {
        match &page.source {
            Source::Panel { page: file, .. } => format!("{}{}", self.home(page), encode(file)),
            Source::Builtin { query, .. } => format!("{}index.html?{query}", self.home(page)),
        }
    }

    /// Whether `url` is in `page`'s own folder.
    pub fn is_own(self, url: &str, page: &WebPage) -> bool {
        url.strip_prefix(&self.home(page))
            .is_some_and(|rest| !rest.is_empty())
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
        name: &'static str,
        /// The file, relative to the page's folder.
        file: String,
    },
    /// A project file, relative to the root.
    Project(String),
    /// The declared project files that exist.
    Listing,
    /// A bundled library's file, such as `three@0.186.1/build/three.module.js`.
    Lib(String),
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

/// What `uri` (`polywright://<host>/<path>`) asks of `page`.
///
/// # Errors
///
/// A [`Refusal`] for anything but the protocol's hosts, another view's
/// folder, a path that is not a plain relative path once decoded, or bad
/// escapes.
pub fn route(uri: &str, page: &WebPage) -> Result<Route, Refusal> {
    let rest = uri
        .strip_prefix(&format!("{SCHEME}://"))
        .ok_or_else(|| Refusal::new(400, format!("{uri} is not a {SCHEME}: address")))?;
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let path = decode(path)?;
    let plain = |path: &str| match project_path_error(path) {
        None => Ok(path.to_owned()),
        Some(why) => Err(Refusal::new(403, why)),
    };
    let (folder, file) = path.split_once('/').unwrap_or((&path, ""));
    match (host, &page.source) {
        (PANEL, Source::Panel { folder: own, .. }) if folder == page.panel => Ok(Route::Panel {
            folder: own.clone(),
            file: plain(file)?,
        }),
        (BUILTIN, Source::Builtin { name, .. }) if folder == *name => Ok(Route::Builtin {
            name,
            file: plain(file)?,
        }),
        (PANEL | BUILTIN, _) => Err(Refusal::new(
            403,
            format!("a web view reads only its own folder, not {folder:?}"),
        )),
        (PROJECT, _) if path.is_empty() => Ok(Route::Listing),
        (PROJECT, _) => plain(&path).map(Route::Project),
        (LIB, _) => plain(&path).map(Route::Lib),
        (other, _) => Err(Refusal::new(
            404,
            format!(
                "{SCHEME}://{other}/ is not served; the hosts are panel, builtin, project and lib"
            ),
        )),
    }
}

/// `path` with its `%XX` escapes decoded, as UTF-8.
fn decode(path: &str) -> Result<String, Refusal> {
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
fn encode(path: &str) -> String {
    escape(path, b"/")
}

/// `text` escaped for a query value: everything but unreserved characters.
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
