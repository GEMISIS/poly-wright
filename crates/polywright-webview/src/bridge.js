// PolyWright's bridge for web panels (contract §16.8), given to every page
// before it runs. `window.polywright` is the page's way to the app; every
// request is checked again by the host, so nothing here is a security line.
(() => {
  "use strict";
  if (window.polywright) return;

  // Where the view's declared project files are served.
  const PROJECT = __POLYWRIGHT_PROJECT__;
  const post = (message) => window.ipc.postMessage(JSON.stringify(message));
  const pending = new Map();
  let nextId = 1;
  const call = (method, params) =>
    new Promise((resolve, reject) => {
      const id = nextId++;
      pending.set(id, { resolve, reject });
      post({ id, method, params: params === undefined ? null : params });
    });
  const event = (name, detail) =>
    post({ event: name, detail: detail === undefined ? null : detail });

  // The theme: CSS variables on the root element, light or dark, and a
  // small base style so a page looks native before it styles anything.
  let theme = __POLYWRIGHT_THEME__;
  const themeListeners = new Set();
  const controlListeners = new Set();
  const BASE_STYLE =
    ":where(html){background:var(--pw-base);color:var(--pw-text);" +
    "font-family:var(--pw-font);font-size:13px;-webkit-font-smoothing:antialiased}" +
    ":where(body){margin:0}";
  const applyTheme = () => {
    const root = document.documentElement;
    if (!root) return;
    root.dataset.theme = theme.dark ? "dark" : "light";
    root.style.colorScheme = theme.dark ? "dark" : "light";
    for (const [name, value] of Object.entries(theme.vars)) {
      root.style.setProperty(name, value);
    }
    if (!document.getElementById("polywright-base")) {
      const style = document.createElement("style");
      style.id = "polywright-base";
      style.textContent = BASE_STYLE;
      (document.head || root).prepend(style);
    }
  };

  // What the host calls: a reply to a request, or a new theme.
  const host = Object.freeze({
    resolve(reply) {
      const waiter = pending.get(reply.id);
      if (!waiter) return;
      pending.delete(reply.id);
      if (reply.ok) waiter.resolve(reply.value);
      else waiter.reject(new Error(reply.error));
    },
    theme(next) {
      theme = next;
      applyTheme();
      for (const listener of themeListeners) {
        try {
          listener(next);
        } catch (error) {
          console.error(error);
        }
      }
      window.dispatchEvent(new CustomEvent("polywright:theme", { detail: next }));
    },
    control(state) {
      for (const listener of controlListeners) {
        try {
          listener(state);
        } catch (error) {
          console.error(error);
        }
      }
    },
  });
  Object.defineProperty(window, "__polywright_host", { value: host });

  let capabilities = null;
  const probe = () => {
    let webgl2 = false;
    try {
      webgl2 = !!document.createElement("canvas").getContext("webgl2");
    } catch (_) {
      webgl2 = false;
    }
    return Object.freeze({ webgl2, webgpu: !!navigator.gpu });
  };

  const api = Object.freeze({
    /** The theme: `{dark, vars: {"--pw-…": value}}`. */
    theme: () => theme,
    /** Call `listener(theme)` when the theme changes; returns an unsubscribe. */
    onThemeChange(listener) {
      themeListeners.add(listener);
      return () => themeListeners.delete(listener);
    },
    /** What the GPU offers: `{webgl2, webgpu}`. */
    capabilities: () => (capabilities = capabilities || probe()),
    /** A file the view declared, as text (at most 1 MB). */
    readFile: (path) => call("readFile", { path }),
    /** The address of a declared project file, for loaders and <img>. */
    fileUrl: (path) => PROJECT + "/" + path.split("/").map(encodeURIComponent).join("/"),
    /** The declared project files that exist, as paths. */
    listFiles: () =>
      fetch(PROJECT + "/").then((response) =>
        response.ok
          ? response.json()
          : response.text().then((why) => Promise.reject(new Error(why))),
      ),
    /** Tell the app which part is selected (`null` for none). */
    select: (part) => call("select", { part: part === undefined ? null : part }),
    /** The panel's own data (`null` before any is saved). */
    data: () => call("data"),
    /** Replace the panel's own data. */
    setData: (value) => call("setData", { value }),
    /** Ask the Project Agent about something in the panel. */
    ask: (text) => call("ask", { text }),
    /** Open a project file in PolyWright's editor. */
    openFile: (path) => call("openFile", { path }),
    /** Show another panel. */
    openPanel: (id) => call("openPanel", { id }),
    /** Tell the host the page is ready, and what it rendered with. */
    ready: (detail) => event("ready", detail),
    /** Tell the app where playback stands: `{time, playing, in, out}`. */
    media: (state) => event("media", state),
    /** Call `listener(state)` when the panel's controls change playback. */
    onControl(listener) {
      controlListeners.add(listener);
      return () => controlListeners.delete(listener);
    },
  });
  Object.defineProperty(window, "polywright", { value: api });

  // The page stays in its panel: no new windows.
  window.open = () => null;
  addEventListener("focus", () => event("focus"));
  addEventListener("blur", () => event("blur"));
  const hello = () => {
    applyTheme();
    event("hello");
  };
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", hello, { once: true });
  } else {
    hello();
  }
  applyTheme();
})();
