//! What an agent authoring a panel is told about web surfaces, for the
//! catalog's guide to include after the element list.

/// The agent-facing instructions for web surfaces (`webview`, and the
/// built-in `video`, `audio` and `model3d`), as Markdown.
pub const WEBVIEW_GUIDE: &str = r#"## Web surfaces

`video`, `audio` and `model3d` are drawn by built-in pages; you never write
their HTML. Drive them only through their ports: a button's `click` piped
to `play`, a file source piped to `src`. They show no controls of their own.

`webview` is the fallback. Use it only when no catalog element fits, and
always give it a `note` saying why (for example "custom force-directed
graph"). Prefer native elements: they are faster, accessible, and themed.

- To preview a site from the project, use `serve` and nothing else:
  `{"kind": "webview", "serve": {"dir": "site", "page": "index.html", "live": true}, "fill": true}`.
  The folder is served read-only, exactly as it is on disk, with no bridge;
  scripts load only from that folder. With `live: true` it reloads when its
  files change (a stylesheet-only change swaps the CSS without a flash).
- For a custom renderer, put the page in the panel folder's `web/`
  (`"src": "web/index.html"`), declare its ports under `ports`
  (`{"in": {"data": "application/vnd.pipeui.table+json"}, "out": {"pick": "application/json"}}`),
  and in the page:
  1. register listeners with `pipeui.on("data", (value, info) => render(value))`;
  2. then call `pipeui.ready()`: the latest value of every input port is
     replayed, so register first;
  3. send results with `pipeui.emit("pick", {"row": 3})`. Only declared
     output ports are accepted, the media type must fit the port, and a
     payload is at most 2 MB.
  JSON arrives parsed, text as a string, bytes as a `Uint8Array`, and large
  payloads or files as an address (`info.encoding === "url"`);
  `pipeui.objectUrl(value, info)` gives an address for any of them.
- Style with the theme's CSS variables (`var(--pw-base)`, `var(--pw-text)`,
  `var(--pw-accent)`, `var(--pw-font)`, ...); `pipeui.theme()` and
  `pipeui.onTheme(cb)` give the values and their changes.
- Load bundled libraries by name, never from a CDN:
  `import * as THREE from "three"` and `three/addons/...` work as is.
  There is no network unless the element declares origins in
  `capabilities.network` and the user allows them, and even then those
  origins may serve data, images and media, never scripts.
- Read project files only through declared `capabilities.files` (paths or
  globs), at the `project/` address relative to the page's scheme.
- A web surface can't sit inside `scroll`: give it a `height` or `fill`.
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_guide_covers_every_rule() {
        for rule in [
            "note",
            "serve",
            "pipeui.on(",
            "pipeui.ready()",
            "pipeui.emit(",
            "--pw-",
            "\"three\"",
            "height",
            "fill",
        ] {
            assert!(WEBVIEW_GUIDE.contains(rule), "{rule}");
        }
    }
}
