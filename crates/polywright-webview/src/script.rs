//! What each A2UI page is given before it runs, and what the host runs in
//! it later.
//!
//! [`init_script`] is `bridge.js` with the current theme and the project
//! files' address filled in: it defines `window.polywright`, puts the
//! theme's CSS variables on the root element with a small base style,
//! closes `window.open`, and reports focus and readiness to the host.
//! [`theme_script`] hands a page a new theme, which also fires its
//! `polywright:theme` event.

use crate::Theme;
use crate::url::{PROJECT, UrlStyle};

/// The bridge, with [`THEME_SLOT`] and [`PROJECT_SLOT`] to fill in.
const BRIDGE: &str = include_str!("bridge.js");

/// What [`init_script`] replaces with the theme.
const THEME_SLOT: &str = "__POLYWRIGHT_THEME__";

/// What [`init_script`] replaces with the project files' origin.
const PROJECT_SLOT: &str = "__POLYWRIGHT_PROJECT__";

/// The script every page runs first, with `theme`, spelling addresses in
/// `style`.
pub fn init_script(theme: &Theme, style: UrlStyle) -> String {
    let project = serde_json::Value::String(style.origin(PROJECT));
    BRIDGE
        .replace(THEME_SLOT, &theme.to_json().to_string())
        .replace(PROJECT_SLOT, &project.to_string())
}

/// The script that hands a page `theme`.
pub fn theme_script(theme: &Theme) -> String {
    format!(
        "window.__polywright_host&&window.__polywright_host.theme({});",
        theme.to_json()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dark() -> Theme {
        Theme {
            dark: true,
            vars: vec![("--pw-base".to_owned(), "#1c1c1e".to_owned())],
        }
    }

    #[test]
    fn the_bridge_is_given_the_theme_and_where_files_are() {
        let script = init_script(&dark(), UrlStyle::Custom);
        assert!(!script.contains(THEME_SLOT) && !script.contains(PROJECT_SLOT));
        assert!(script.contains(r##"let theme = {"dark":true,"vars":{"--pw-base":"#1c1c1e"}};"##));
        assert!(script.contains(r#"const PROJECT = "polywright://project";"#));
        assert!(script.contains("Object.defineProperty(window, \"polywright\""));
        assert!(script.contains("window.open = () => null;"));
        let windows = init_script(&dark(), UrlStyle::Https);
        assert!(windows.contains(r#"const PROJECT = "https://polywright.project";"#));
    }

    #[test]
    fn a_new_theme_is_handed_over_by_script() {
        assert_eq!(
            theme_script(&dark()),
            r##"window.__polywright_host&&window.__polywright_host.theme({"dark":true,"vars":{"--pw-base":"#1c1c1e"}});"##
        );
    }
}
