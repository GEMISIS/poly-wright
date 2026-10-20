// pipeui's JS transform API, evaluated once per instance before the
// transform's own module. It returns the helpers the Rust side calls; the
// natives it is handed (`log`, `decode`, `encode`) are not reachable from
// transform code.
(natives) => {
  "use strict";
  const { log, decode, encode } = natives;

  const show = (value) => {
    if (typeof value === "string") return value;
    if (value instanceof Error) {
      return value.stack ? `${value}\n${value.stack}` : String(value);
    }
    try {
      const text = JSON.stringify(value);
      return text === undefined ? String(value) : text;
    } catch {
      return String(value);
    }
  };
  const writer = (level) => (...args) => log(level, args.map(show).join(" "));
  globalThis.console = Object.freeze({
    debug: writer(0),
    log: writer(1),
    info: writer(1),
    warn: writer(2),
    error: writer(3),
  });

  // One input port's value: `.mime`, `.bytes` (a Uint8Array), and `.text`
  // and `.json`, decoded on first use.
  class Input {
    #text;
    #json;
    #parsed = false;
    constructor(mime, bytes) {
      this.mime = mime;
      this.bytes = bytes;
    }
    get text() {
      if (this.#text === undefined) this.#text = decode(this.bytes);
      return this.#text;
    }
    get json() {
      if (!this.#parsed) {
        this.#json = JSON.parse(this.text);
        this.#parsed = true;
      }
      return this.#json;
    }
  }

  const WRAPPER_KEYS = new Set(["json", "text", "bytes", "mime"]);
  const isWrapper = (value) => {
    if (value === null || typeof value !== "object" || Array.isArray(value)) return false;
    if (value instanceof Uint8Array) return false;
    const keys = Object.keys(value);
    const bodies = keys.filter((key) => key !== "mime");
    return bodies.length === 1 && keys.every((key) => WRAPPER_KEYS.has(key));
  };
  const bytesOf = (port, bytes) => {
    if (bytes instanceof Uint8Array) return bytes;
    if (bytes instanceof ArrayBuffer) return new Uint8Array(bytes);
    if (Array.isArray(bytes)) return Uint8Array.from(bytes);
    throw new TypeError(`output "${port}": bytes must be a Uint8Array, an ArrayBuffer or an array of numbers`);
  };
  const jsonOf = (port, value) => {
    const text = JSON.stringify(value);
    if (text === undefined) throw new TypeError(`output "${port}": the value can't be written as JSON`);
    return encode(text);
  };

  // One output: `{json}`, `{text}` or `{bytes}` (each with an optional
  // `mime`); a bare string is text, a Uint8Array bytes, anything else JSON.
  // An empty mime means the port's declared one.
  const push = (outputs, port, value) => {
    if (value === undefined || value === null) return;
    port = String(port);
    if (isWrapper(value)) {
      const mime = value.mime === undefined ? "" : String(value.mime);
      let data;
      if ("json" in value) data = jsonOf(port, value.json);
      else if ("text" in value) data = encode(String(value.text));
      else data = bytesOf(port, value.bytes);
      outputs.push([port, mime, data]);
    } else if (typeof value === "string") {
      outputs.push([port, "", encode(value)]);
    } else if (value instanceof Uint8Array) {
      outputs.push([port, "", value]);
    } else {
      outputs.push([port, "", jsonOf(port, value)]);
    }
  };
  const collect = (outputs, result) => {
    if (result === undefined || result === null) return outputs;
    if (typeof result !== "object" || Array.isArray(result)) {
      throw new TypeError("a transform returns an object of outputs, such as {summary: {json: value}}");
    }
    for (const [port, value] of Object.entries(result)) push(outputs, port, value);
    return outputs;
  };
  const settle = (outputs, result) =>
    result !== null && typeof result === "object" && typeof result.then === "function"
      ? result.then((done) => collect(outputs, done))
      : collect(outputs, result);

  return Object.freeze({
    // `run(inputs, config)`: `entries` is [[port, mime, bytes], ...].
    value(run, entries, config) {
      const inputs = {};
      for (const [port, mime, bytes] of entries) inputs[port] = new Input(mime, bytes);
      return settle([], run(inputs, config));
    },
    // `onLines(lines, emit, state, config)`: `bytes` is a JSON array of the
    // batch's lines.
    lines(onLines, bytes, state, config) {
      const outputs = [];
      const emit = (port, value) => push(outputs, port, value);
      return settle(outputs, onLines(JSON.parse(decode(bytes)), emit, state, config));
    },
  });
}
