// pipeui's bridge for web surfaces, given to every page (but a served site)
// before it runs. `window.pipeui` is the page's way to its panel's pipes:
//
//   pipeui.on(port, (value, info) => …)   listen on an input port
//   pipeui.ready()                        start listening: the host replays
//                                         the latest value of every port
//   pipeui.emit(port, value[, mime])      send on an output port
//   pipeui.theme() / pipeui.onTheme(cb)   the theme, and its changes
//   pipeui.objectUrl(value, info)         an address for a delivered value
//
// The page's own failures (uncaught errors, unhandled rejections, files
// that didn't load, code the security policy blocked) go to the host,
// which shows them on the element for the agent to fix. Every message is
// checked again by the host, so nothing here is a security line.
(() => {
  "use strict";
  if (window.pipeui) return;

  // This view's ports: {accepts: {name: {mimes, mode}}, emits: {…}}.
  const PORTS = __PIPEUI_PORTS__;
  const post = (message) => window.ipc.postMessage(JSON.stringify(message));

  // A problem for the host: each distinct one once, at most MAX_PROBLEMS a
  // load, each cut to MAX_TEXT characters, so a failing frame loop can't
  // flood it.
  const MAX_PROBLEMS = 20;
  const MAX_TEXT = 500;
  const reported = new Set();
  const report = (kind, text) => {
    const line = String(text).slice(0, MAX_TEXT);
    if (reported.size >= MAX_PROBLEMS || reported.has(kind + line)) return;
    reported.add(kind + line);
    post({ t: "problem", kind, text: line });
  };
  const at = (file, line, column) => {
    if (!file) return "";
    const name = String(file).split("/").pop();
    return ` (${name}${line ? `:${line}` : ""}${column ? `:${column}` : ""})`;
  };
  const describe = (error) =>
    error && error.stack ? String(error.stack) : error instanceof Error ? error.message : String(error);
  addEventListener("securitypolicyviolation", (event) => {
    const blocked = event.blockedURI || "";
    const kind =
      blocked === "inline" ? "csp-inline" : blocked === "eval" || blocked === "wasm-eval" ? "csp-eval" : "csp-url";
    const sample = event.sample ? `: ${event.sample}` : "";
    const directive = event.effectiveDirective || event.violatedDirective;
    report(kind, `${directive} blocked ${blocked || "a resource"}${sample}${at(event.sourceFile, event.lineNumber, event.columnNumber)}`);
  });
  addEventListener(
    "error",
    (event) => {
      if (event instanceof ErrorEvent) {
        report("error", `${event.message}${at(event.filename, event.lineno, event.colno)}`);
        return;
      }
      const target = event.target;
      if (target && target !== window && target.localName) {
        const url = target.currentSrc || target.src || target.href || "its file";
        report("load", `<${target.localName}> couldn't load ${url}`);
      }
    },
    true,
  );
  addEventListener("unhandledrejection", (event) => report("rejection", describe(event.reason)));

  // The theme: CSS variables on the root element, light or dark, and a
  // small base style so a page looks native before it styles anything.
  let theme = __PIPEUI_THEME__;
  const themeListeners = new Set();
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
    if (!document.getElementById("pipeui-base")) {
      const style = document.createElement("style");
      style.id = "pipeui-base";
      style.textContent = BASE_STYLE;
      (document.head || root).prepend(style);
    }
  };

  // Bytes from base64, and back.
  const fromBase64 = (text) => Uint8Array.from(atob(text), (c) => c.charCodeAt(0));
  const toBase64 = (bytes) => {
    let text = "";
    for (let at = 0; at < bytes.length; at += 0x8000) {
      text += String.fromCharCode.apply(null, bytes.subarray(at, at + 0x8000));
    }
    return btoa(text);
  };
  const isJson = (mime) => {
    const essence = String(mime).split(";")[0].trim().toLowerCase();
    return essence === "application/json" || essence.endsWith("+json");
  };

  // Each port's listeners, and the last value delivered on each value port
  // (so a listener added late still gets it).
  const listeners = new Map();
  const last = new Map();
  const call = (listener, value, info) => {
    try {
      listener(value, info);
    } catch (error) {
      console.error(error);
      report("error", describe(error));
    }
  };
  const decode = (delivery) => {
    switch (delivery.encoding) {
      case "base64":
        return fromBase64(delivery.data);
      default:
        return delivery.data;
    }
  };

  // What the host calls: a delivery, a new theme, or a refused emit.
  const host = Object.freeze({
    deliver(delivery) {
      const info = Object.freeze({
        port: delivery.port,
        seq: delivery.seq,
        mime: delivery.mime,
        encoding: delivery.encoding,
        name: delivery.name || null,
        end: !!delivery.end,
        error: delivery.error || null,
      });
      const value = delivery.end ? null : decode(delivery);
      const accepted = PORTS.accepts[delivery.port];
      if (accepted && accepted.mode === "value") last.set(delivery.port, [value, info]);
      for (const listener of listeners.get(delivery.port) || []) call(listener, value, info);
    },
    theme(next) {
      theme = next;
      applyTheme();
      for (const listener of themeListeners) call(listener, next);
    },
    refused(refusal) {
      console.warn(`pipeui: ${refusal.port}: ${refusal.why}`);
    },
  });
  Object.defineProperty(window, "__pipeui_host", { value: host });

  // The media type an emit on `port` gets when none is named: the port's
  // first concrete type, or by the value: plain text, raw bytes or JSON.
  const defaultMime = (declared, value) => {
    const concrete = (declared.mimes || []).find((mime) => !mime.includes("*"));
    if (concrete) return concrete;
    if (typeof value === "string") return "text/plain";
    if (value instanceof ArrayBuffer || ArrayBuffer.isView(value)) return "application/octet-stream";
    return "application/json";
  };

  const api = Object.freeze({
    /** Call `listener(value, info)` for each delivery on `port`; returns an unsubscribe. */
    on(port, listener) {
      if (!PORTS.accepts[port]) console.warn(`pipeui.on: this view accepts no port "${port}"`);
      if (!listeners.has(port)) listeners.set(port, new Set());
      listeners.get(port).add(listener);
      if (last.has(port)) call(listener, ...last.get(port));
      return () => listeners.get(port).delete(listener);
    },
    /** Start listening: the host replays the latest value of every port. */
    ready: () => post({ t: "ready" }),
    /** Send `value` on the output `port`, as `mime` (by default the port's). */
    emit(port, value, mime) {
      const declared = PORTS.emits[port];
      if (!declared) throw new Error(`pipeui.emit: this view declares no output port "${port}"`);
      const type = mime || defaultMime(declared, value);
      if (value instanceof ArrayBuffer || ArrayBuffer.isView(value)) {
        const bytes =
          value instanceof ArrayBuffer
            ? new Uint8Array(value)
            : new Uint8Array(value.buffer, value.byteOffset, value.byteLength);
        post({ t: "emit", port, mime: type, encoding: "base64", data: toBase64(bytes) });
      } else if (typeof value === "string" && !isJson(type)) {
        post({ t: "emit", port, mime: type, encoding: "utf8", data: value });
      } else {
        post({ t: "emit", port, mime: type, encoding: "json", data: value === undefined ? null : value });
      }
    },
    /** The theme: `{dark, vars: {"--pw-…": value}}`. */
    theme: () => theme,
    /** Call `listener(theme)` when the theme changes; returns an unsubscribe. */
    onTheme(listener) {
      themeListeners.add(listener);
      return () => themeListeners.delete(listener);
    },
    /** An address for a delivered value: its own for a `url`, else a blob's. */
    objectUrl(value, info) {
      if (info.encoding === "url") return value;
      const body = typeof value === "string" ? value : value instanceof Uint8Array ? value : JSON.stringify(value);
      return URL.createObjectURL(new Blob([body], { type: info.mime }));
    },
    /** This view's ports, as declared. */
    ports: () => PORTS,
  });
  Object.defineProperty(window, "pipeui", { value: api });

  // The panel bridge, for a panel's web view with `ctl.web_bridge`:
  //
  //   pw.slice()            the component's slice, as JSON (null until it arrives)
  //   pw.onChange(cb)       call `cb(slice)` each time it re-resolves; returns an unsubscribe
  //   pw.propose(mutation)  propose one mutation (or a list); the host checks it
  //                         against the pack's `emits` before anything is applied
  if (PORTS.accepts.slice && PORTS.emits.propose) {
    const changeListeners = new Set();
    api.on("slice", (value) => {
      for (const listener of changeListeners) call(listener, value);
    });
    const pw = Object.freeze({
      slice: () => (last.has("slice") ? last.get("slice")[0] : null),
      onChange(listener) {
        changeListeners.add(listener);
        return () => changeListeners.delete(listener);
      },
      propose(mutation) {
        api.emit("propose", mutation, "application/json");
      },
    });
    Object.defineProperty(window, "pw", { value: pw });
  }

  // The page stays in its panel: no new windows.
  window.open = () => null;
  addEventListener("focus", () => post({ t: "focus" }));
  addEventListener("blur", () => post({ t: "blur" }));
  // Said before any of the page's scripts run, so it always comes before
  // their `ready()`: the host forgets an older load's readiness.
  post({ t: "hello" });
  // A panel bridge listens from the start: its slice is kept for
  // `pw.slice()` whatever the page does.
  if (window.pw) post({ t: "ready" });
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", applyTheme, { once: true });
  }
  applyTheme();
})();
