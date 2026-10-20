//! Web views' host (contract §16.8): everything about a `WebView` or a
//! `Model3D` except the OS webview itself.
//!
//! Each instance of either component in a panel gets its own child webview
//! (WKWebView, WebView2) over its rectangle in the window. A `WebView` shows
//! a page from its panel's folder; a `Model3D` shows PolyWright's own viewer
//! page ([`builtin`]) with the model's file, and a `Video` its own player
//! page with the video's. The binary's adapter makes the
//! webviews with `wry`; this crate decides what they may do, behind the
//! [`PanelView`] seam:
//!
//! - [`serve()`]: the `polywright:` protocol. `polywright://panel/<id>/…`
//!   reads the panel's own folder, `polywright://builtin/<name>/…` a
//!   built-in page, `polywright://project/<path>` a project file the view
//!   declared (and `polywright://project/` lists them), and
//!   `polywright://lib/<name>@<version>/…` the bundled libraries ([`libs`]).
//!   Nothing else: no `file://`, no traversal, no undeclared file.
//! - [`csp`]: the content security policy every response carries. The
//!   network stays closed unless the user allowed an origin.
//! - [`bridge`]: `window.polywright`, the page's way to the app, with every
//!   request checked here before it reaches the project.
//! - [`script`]: what each page is given before it runs: the bridge, the
//!   theme's CSS variables, and no way to open windows.
//! - [`Host`]: the webviews' lifecycle, frame by frame, from the
//!   [`WebFrame`] the shell reports.
//!
//! ```text
//! shell (egui) ── WebFrame ──▶ Host ── PanelView ──▶ adapter (wry)
//!      ▲                        │  ◀── page messages (IPC) ──┘
//!      └── PanelRequest ────────┘
//! ```

use std::path::PathBuf;

use polywright_a2ui::WebCapabilities;
use polywright_a2ui::web::panel_folder;

pub mod bridge;
pub mod builtin;
pub mod csp;
mod host;
pub mod libs;
pub mod script;
pub mod serve;
pub mod url;

pub use bridge::{PanelCall, PanelReply, PanelRequest, Ready};
pub use host::{Host, Messenger, PanelView};
pub use serve::{Response, serve, serve_range};
pub use url::UrlStyle;

/// The custom protocol's scheme.
pub const SCHEME: &str = "polywright";

/// The largest file the protocol serves, in bytes.
pub const SERVE_CAP: u64 = 100 * 1024 * 1024;

/// Where a web view's page comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// A page in the panel's own folder.
    Panel {
        /// The folder, relative to the project root:
        /// `.polywright/panels/<panel>` or `.polywright/local/panels/<panel>`.
        folder: String,
        /// The page, relative to the folder, such as `index.html`.
        page: String,
    },
    /// One of PolyWright's own pages, with what it is asked to show.
    Builtin {
        /// The page's name, such as `model-viewer`.
        name: &'static str,
        /// Its query, without the `?`, already escaped.
        query: String,
    },
}

/// One web view: its page and what it may reach.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebPage {
    /// The instance: the panel's id and the component's drawn id, such as
    /// `parts:robot` (or `parts:robot#2` in a template).
    pub key: String,
    /// The panel's id.
    pub panel: String,
    /// The project's root folder.
    pub root: PathBuf,
    /// Where its page comes from.
    pub source: Source,
    /// The project files it may reach: paths, or globs such as
    /// `models/**/*.glb`.
    pub files: Vec<String>,
    /// The network origins it declared that the user allowed.
    pub network: Vec<String>,
}

/// The instance key of the component `id` in the panel `panel`.
pub fn instance_key(panel: &str, id: &str) -> String {
    format!("{panel}:{id}")
}

impl WebPage {
    /// The `WebView` `id` of the panel `panel` in the project at `root`,
    /// showing `src` with `capabilities`, of which `allowed` are the network
    /// origins the user allowed.
    ///
    /// # Errors
    ///
    /// Why `src` can't be this panel's page: it must be in the panel's own
    /// folder.
    pub fn web_view(
        panel: &str,
        id: &str,
        root: PathBuf,
        src: &str,
        capabilities: &WebCapabilities,
        allowed: &[String],
    ) -> Result<Self, String> {
        let wrong = || {
            format!(
                "A web view's page must be in its panel's own folder, \
                 .polywright/panels/{panel}/; this one is {src}"
            )
        };
        let (folder, owner) = panel_folder(src).ok_or_else(wrong)?;
        if owner != panel {
            return Err(wrong());
        }
        let page = src
            .strip_prefix(&folder)
            .and_then(|rest| rest.strip_prefix('/'))
            .unwrap_or_default()
            .to_owned();
        let network = capabilities
            .network
            .iter()
            .filter(|origin| allowed.contains(origin))
            .cloned()
            .collect();
        Ok(Self {
            key: instance_key(panel, id),
            panel: panel.to_owned(),
            root,
            source: Source::Panel { folder, page },
            files: capabilities.files.clone(),
            network,
        })
    }

    /// The `Model3D` `id` of the panel `panel` in the project at `root`,
    /// showing `file`, with or without its `toolbar`. It may reach its file
    /// and, for a `.gltf`, everything beside it (its buffers and textures).
    pub fn model_3d(panel: &str, id: &str, root: PathBuf, file: &str, toolbar: bool) -> Self {
        let mut files = vec![file.to_owned()];
        if file.to_ascii_lowercase().ends_with(".gltf") {
            let folder = file.rsplit_once('/').map_or("", |(folder, _)| folder);
            files.push(match folder {
                "" => "**".to_owned(),
                folder => format!("{folder}/**"),
            });
        }
        let query = format!(
            "file={}&toolbar={}",
            url::encode_component(file),
            u8::from(toolbar)
        );
        Self {
            key: instance_key(panel, id),
            panel: panel.to_owned(),
            root,
            source: Source::Builtin {
                name: builtin::MODEL_VIEWER,
                query,
            },
            files,
            network: Vec::new(),
        }
    }
}

/// What a `Video`'s player is asked to play, and how.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Player<'a> {
    /// The video, relative to the project root.
    pub file: &'a str,
    /// The image shown before it plays.
    pub poster: Option<&'a str>,
    /// Whether it shows the system's controls.
    pub controls: bool,
    /// Whether it starts muted.
    pub muted: bool,
    /// Whether it shows trim handles.
    pub trim: bool,
}

impl WebPage {
    /// The `Video` `id` of the panel `panel` in the project at `root`,
    /// playing as `player` says. It may reach its file and its poster.
    pub fn video(panel: &str, id: &str, root: PathBuf, player: &Player<'_>) -> Self {
        let mut files = vec![player.file.to_owned()];
        let mut query = format!("file={}", url::encode_component(player.file));
        if let Some(poster) = player.poster {
            files.push(poster.to_owned());
            query.push_str(&format!("&poster={}", url::encode_component(poster)));
        }
        query.push_str(&format!(
            "&controls={}&muted={}&trim={}",
            u8::from(player.controls),
            u8::from(player.muted),
            u8::from(player.trim)
        ));
        Self {
            key: instance_key(panel, id),
            panel: panel.to_owned(),
            root,
            source: Source::Builtin {
                name: builtin::VIDEO_PLAYER,
                query,
            },
            files,
            network: Vec::new(),
        }
    }
}

/// The theme a page is given: whether it is dark, and a value for each CSS
/// variable, such as `("--pw-accent", "#e8505b")`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Theme {
    /// Whether the shell is dark.
    pub dark: bool,
    /// Each variable's name and value.
    pub vars: Vec<(String, String)>,
}

impl Theme {
    /// The theme as the page sees it: `{"dark": …, "vars": {"--pw-…": …}}`.
    pub fn to_json(&self) -> serde_json::Value {
        let vars: serde_json::Map<String, serde_json::Value> = self
            .vars
            .iter()
            .map(|(name, value)| (name.clone(), serde_json::Value::String(value.clone())))
            .collect();
        serde_json::json!({"dark": self.dark, "vars": vars})
    }
}

/// A rectangle in the window's physical pixels, from its top left.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PixelRect {
    /// Its left edge.
    pub x: i32,
    /// Its top edge.
    pub y: i32,
    /// Its width.
    pub width: u32,
    /// Its height.
    pub height: u32,
}

/// One web view in this frame: its page, and where it shows, or `None`
/// when it is not showing (another page is, it is scrolled away, or an
/// overlay covers it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebSurface {
    /// The page.
    pub page: WebPage,
    /// Where it shows, if it does.
    pub bounds: Option<PixelRect>,
}

/// What the shell reports each frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WebFrame {
    /// Every web view to keep, showing or not. One left out has its
    /// webview closed.
    pub surfaces: Vec<WebSurface>,
    /// The theme.
    pub theme: Theme,
    /// Whether the user pressed somewhere in the window outside every web
    /// view this frame, which takes the keyboard back from a webview.
    pub pressed_outside: bool,
    /// egui's input time, in seconds.
    pub now: f64,
}

#[cfg(test)]
mod tests;
