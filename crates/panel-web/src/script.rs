//! What each page is given before it runs, and what the host runs in it
//! later.
//!
//! [`init_script`] is `bridge.js` with the theme and the view's ports
//! filled in: it defines `window.pipeui`, puts the theme's CSS variables on
//! the root element with a small base style, closes `window.open`, and
//! reports loading, focus and readiness to the host. A served site gets no
//! script at all. The rest are what the host runs: a new theme, a
//! delivery, a refusal for the console, and a live reload.

use crate::Theme;
use crate::bridge::Delivery;
use crate::page::Ports;

/// The bridge, with [`THEME_SLOT`] and [`PORTS_SLOT`] to fill in.
const BRIDGE: &str = include_str!("bridge.js");

/// What [`init_script`] replaces with the theme.
const THEME_SLOT: &str = "__PIPEUI_THEME__";

/// What [`init_script`] replaces with the view's ports.
const PORTS_SLOT: &str = "__PIPEUI_PORTS__";

/// The query parameter a live reload adds to a stylesheet's address.
pub const RELOAD_PARAM: &str = "pipeui-reload";

/// The script every page but a site runs first, with `theme` and `ports`.
pub fn init_script(theme: &Theme, ports: &Ports) -> String {
    BRIDGE
        .replace(THEME_SLOT, &theme.to_json().to_string())
        .replace(PORTS_SLOT, &ports.to_json().to_string())
}

/// The script that hands a page `theme`.
pub fn theme_script(theme: &Theme) -> String {
    format!(
        "window.__pipeui_host&&window.__pipeui_host.theme({});",
        theme.to_json()
    )
}

/// The script that hands a page `delivery`.
pub fn deliver_script(delivery: &Delivery) -> String {
    format!(
        "window.__pipeui_host&&window.__pipeui_host.deliver({});",
        delivery.to_json()
    )
}

/// The script that tells a page's console why its emit on `port` was
/// refused.
pub fn refused_script(port: &str, why: &str) -> String {
    format!(
        "window.__pipeui_host&&window.__pipeui_host.refused({});",
        serde_json::json!({"port": port, "why": why})
    )
}

/// The script that reloads a served site: only its stylesheets when
/// `css_only` (each linked one again with a fresh [`RELOAD_PARAM`], so the
/// page never flashes), or the whole page.
pub fn reload_script(css_only: bool, stamp: u64) -> String {
    match css_only {
        true => format!(
            "(()=>{{for(const l of document.querySelectorAll('link[rel~=\"stylesheet\"]')){{\
             const u=new URL(l.href,location.href);u.searchParams.set('{RELOAD_PARAM}','{stamp}');\
             const n=l.cloneNode();n.href=u.href;n.onload=()=>l.remove();n.onerror=()=>l.remove();\
             l.after(n);}}}})();"
        ),
        false => "location.reload();".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::bridge::Encoding;

    fn dark() -> Theme {
        Theme {
            dark: true,
            vars: vec![("--pw-base".to_owned(), "#1c1c1e".to_owned())],
        }
    }

    #[test]
    fn the_bridge_is_given_the_theme_and_the_ports() {
        let script = init_script(&dark(), &Ports::default());
        assert!(!script.contains(THEME_SLOT) && !script.contains(PORTS_SLOT));
        assert!(script.contains(r##"let theme = {"dark":true,"vars":{"--pw-base":"#1c1c1e"}};"##));
        assert!(script.contains(r#"const PORTS = {"accepts":{},"emits":{}};"#));
        assert!(script.contains("Object.defineProperty(window, \"pipeui\""));
        assert!(script.contains("window.open = () => null;"));
    }

    #[test]
    fn the_host_talks_to_the_page_by_script() {
        assert_eq!(
            theme_script(&dark()),
            r##"window.__pipeui_host&&window.__pipeui_host.theme({"dark":true,"vars":{"--pw-base":"#1c1c1e"}});"##
        );
        let delivery = Delivery {
            port: "seek".to_owned(),
            seq: 3,
            mime: "application/json".to_owned(),
            encoding: Encoding::Json,
            data: json!(4.5),
            name: None,
            end: None,
        };
        assert_eq!(
            deliver_script(&delivery),
            r#"window.__pipeui_host&&window.__pipeui_host.deliver({"data":4.5,"encoding":"json","mime":"application/json","port":"seek","seq":3});"#
        );
        assert_eq!(
            refused_script("x", "no"),
            r#"window.__pipeui_host&&window.__pipeui_host.refused({"port":"x","why":"no"});"#
        );
        assert_eq!(reload_script(false, 1), "location.reload();");
        let css = reload_script(true, 7);
        assert!(
            css.contains("searchParams.set('pipeui-reload','7')"),
            "{css}"
        );
        assert!(css.contains("l.after(n)"));
    }
}
