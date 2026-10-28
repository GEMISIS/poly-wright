//! Panels' webview surfaces: everything about a web view (`video`,
//! `audio`, `model3d`, a served page) except the OS webview itself.
//!
//! Each instance gets its own child webview (WKWebView, WebView2) over its
//! rectangle in the window. A host's adapter makes the webviews; this crate
//! decides what they may do, behind the [`PanelView`] seam, under a scheme
//! the host names ([`Urls`]):
//!
//! - [`page`]: what a view shows ([`WebPage`]): its panel's own page, a
//!   built-in page ([`builtin`]) or a project folder served as a site, with
//!   the ports it accepts and emits ([`Ports`]), carrying [`payload`]s.
//! - [`url`] and [`serve`]: the protocol. `<scheme>://panel/<id>/…` reads
//!   the panel's folder, `builtin/<name>/…` a built-in page, `lib/…` the
//!   bundled libraries ([`libs`]), `project/<path>` a declared project file,
//!   `pipe/<instance>/<port>/<seq>` a payload too large to hand over inline
//!   ([`pipe`]), and `site/<instance>/…` a declared project folder, read
//!   only. Nothing else.
//! - [`csp`]: the content security policy every response carries, with
//!   each page's own inline scripts allowed by hash ([`html`]).
//! - [`bridge`] and [`script`]: `window.pipeui` (`on`, `ready`, `emit`,
//!   `theme`, `onTheme`), each message checked against the instance's
//!   declared ports ([`registry`]); what goes wrong in a page comes back
//!   as [`problems`], for its element's issue strip. A served site with
//!   the panel bridge's ports ([`Ports::panel_bridge`]) also gets
//!   `window.pw` (`slice`, `onChange`, `propose`) over the same channel,
//!   under the site's own strict policy.
//! - [`views`]: the webviews' lifecycle, frame by frame, with the jank
//!   fixes: a covered view is parked off-window instead of hidden, size
//!   changes are coalesced, and every change is counted ([`stats`]).
//!   [`occlusion`] is the pure policy deciding what covers a view.
//! - [`Host`]: all of it together for a panel's web views.
//!
//! ```text
//! UI ── Frame ──▶ Host ── PanelView ──▶ adapter (wry)
//!  ▲               │  ◀── page messages (IPC) ──┘
//!  └── Emitted ────┘
//! ```

mod base64;
pub mod bridge;
pub mod builtin;
pub mod csp;
mod host;
pub mod html;
pub mod inbox;
pub mod libs;
pub mod occlusion;
pub mod page;
pub mod payload;
pub mod pipe;
pub mod problems;
pub mod registry;
pub mod script;
pub mod serve;
pub mod stats;
pub mod url;
pub mod views;
pub mod wellknown;

pub use bridge::{Emitted, Encoding};
pub use host::{Host, MakeView, Problem};
pub use inbox::{Incoming, Messenger};
pub use occlusion::{Layer, LayerKind, place};
pub use page::{Port, Ports, Source, WebPage};
pub use payload::{Payload, PortMode, Signal};
pub use pipe::PipeStore;
pub use problems::{PageIssue, PageProblem, PageProblems, ProblemKind};
pub use serve::{Response, Server};
pub use stats::WebStats;
pub use url::{UrlStyle, Urls};
pub use views::{Frame, PanelView, Placement, Surface, Views};

/// The largest file the protocol serves whole, in bytes.
pub const SERVE_CAP: u64 = 100 * 1024 * 1024;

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

impl PixelRect {
    /// Its right edge, past its last pixel.
    pub fn right(self) -> i64 {
        i64::from(self.x) + i64::from(self.width)
    }

    /// Its bottom edge, past its last pixel.
    pub fn bottom(self) -> i64 {
        i64::from(self.y) + i64::from(self.height)
    }

    /// Whether it covers no pixel.
    pub fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }

    /// The part it shares with `other`, empty (at its own corner) when none.
    pub fn intersect(self, other: Self) -> Self {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        let size = |from: i32, to: i64| u32::try_from(to - i64::from(from)).unwrap_or(0);
        Self {
            x,
            y,
            width: size(x, right),
            height: size(y, bottom),
        }
    }

    /// Whether it shares at least one pixel with `other`.
    pub fn intersects(self, other: Self) -> bool {
        !self.intersect(other).is_empty()
    }

    /// Whether it has the same size as `other`.
    pub fn same_size(self, other: Self) -> bool {
        (self.width, self.height) == (other.width, other.height)
    }
}

#[cfg(test)]
mod tests;
