//! What an agent authoring a panel is told about web surfaces, for the
//! catalog's guide to include after the element list.

/// The agent-facing instructions for web surfaces (`webview`, and the
/// built-in `video`, `audio` and `model3d`), as Markdown.
pub const WEBVIEW_GUIDE: &str = r#"## Web surfaces

`video`, `audio` and `model3d` are drawn by built-in pages; you never write
their HTML. Drive them only through their ports: a button's `click` piped
to `play`, a file source piped to `src`. They show no controls of their own.

`webview` is for what no catalog element does, and always gets a `note`
saying why (for example "custom force-directed graph"). Prefer native
elements for forms, tables, lists and buttons: they are faster,
accessible, and themed.

- Pixel or sprite art, a tile map or level, and clips in time are
  composed from the native primitives (`raster`, `tile_grid`, `lanes`),
  never webviews. Only an editor they can't make is a webview: vector
  drawing, a node canvas, image annotation, waveform editing. Draw its canvas in a page in
  the panel's `web/` with typed ports (the document in, each edit or save
  out), and keep the forms, tables and buttons around it native.
  Never approximate a canvas with number inputs and a "Paint" button.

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
- Scripts: inline `<script>` blocks (classic or `type="module"`) and files
  in `web/` run. Inline `on*=` handler attributes (`onclick="go()"`),
  `javascript:` URLs and `eval` are blocked and never run: attach listeners
  with `addEventListener` in a script. Canvas 2D, WebGL and WASM work, and
  `blob:` workers, images and media.
- What goes wrong in the page (an uncaught error, an unhandled rejection, a
  file that didn't load, blocked code) is reported back: it shows on the
  element and reaches you when the user asks you to fix it.
- To preview something with a visual interface and no web UI (a desktop
  app, a device screen, a plugin's window), read its source (layouts,
  widgets, sizes, labels, styles) and draw a faithful mock with the
  app-mock recipe; never reduce it to a text summary. Use its own colours
  and fonts for the mock, not `--pw-` variables, and mirror its simple
  behaviour in JS. A custom-rendered mock declares ports for its
  interactive parts (`out`: the widget used and the mock's state; `in`: a
  state to show) so pipes, transforms, sinks and commands can drive it and
  react to it like any element. Its edits reach the real thing through an
  "Apply to project" button and an `agent` sink with `mode: change`.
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
- To save a binary file (a PNG sprite sheet, a WAV), emit its bytes as a
  `Uint8Array` on an output port typed with the file's media type
  (`{"out": {"sheet": {"mime": "image/png", "mode": "event"}}}`) and pipe
  it to a `file` sink for that file (`"create": true` for a new one). A
  binary file takes only its own type and bytes that start as its files
  do (a real PNG), at most 2 MB from a page; a canvas gives them with
  `canvas.toBlob` then `blob.arrayBuffer()`.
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
            "addEventListener",
            "javascript:",
            "reported back",
            "app-mock",
            "never reduce it to a text summary",
            "composed from the native primitives (`raster`, `tile_grid`, `lanes`),",
            "Never approximate a canvas",
            "Uint8Array",
            "\"mime\": \"image/png\"",
        ] {
            assert!(WEBVIEW_GUIDE.contains(rule), "{rule}");
        }
    }
}
