//! pipeui's transform runner: JS and WebAssembly transforms in a sandbox.
//!
//! [`WasmRunner`] implements [`TransformRunner`] over wasmtime. Every
//! transform is a component of the `pipeui:transform@0.1.0` world
//! ([`world::WIT`], shipped as `wit/transform.wit`):
//!
//! - a `wasm` transform is the panel's own precompiled component, checked
//!   against the world when it is prepared;
//! - a `js` transform runs in the bundled JS engine ([`JS_ENGINE`],
//!   QuickJS-ng built from `tools/pipeui-js-engine` by
//!   `cargo xtask js-engine`), which takes the script in `init`.
//!
//! ```mermaid
//! flowchart LR
//!   PREP["prepare(spec)"] --> READ["AssetReader::read(src)"]
//!   READ -->|js| JS["bundled JS engine + envelope"]
//!   READ -->|wasm| CHECK["compile + check against the world"]
//!   JS --> NODE["Node: store + instance, init(config)"]
//!   CHECK --> NODE
//!   NODE -->|"run(call)"| OUT["outputs checked against the declared ports"]
//! ```
//!
//! # The JS API
//!
//! A `js` transform is an ES module (no imports; there is no `fetch`, file,
//! process or `std`/`os` module):
//!
//! - value mode: `export function run(inputs, config)` (sync or async).
//!   Each input has `.mime`, `.bytes` (a `Uint8Array`), and `.text` and
//!   `.json`, decoded on first use.
//! - lines mode: `export function onLines(lines, emit, state, config)`,
//!   where `emit(port, value)` sets an output and `state` is one object kept
//!   for the node's life.
//! - An output is `{json}`, `{text}` or `{bytes}`, each with an optional
//!   `mime` (the declared port's by default); a bare string is text, a
//!   `Uint8Array` bytes, any other value JSON. `run` returns
//!   `{port: output, ...}`.
//! - `console.debug/log/info/warn/error` write to the [`LogSink`].
//!
//! # Sandbox
//!
//! Each node is one component instance in its own store, with an empty WASI
//! context (no preopened directories, environment, arguments or sockets) and
//! per-call limits from [`pipeui_core::doc::Limits::resolve`]: fuel, wall
//! time (an epoch ticks every 10 ms; a [`CancelToken`](pipeui_core::host::CancelToken) stops a call at the
//! next tick, and a WASI sleep wakes by the next tick so neither can be
//! slept through), linear memory (all of a store's memories together, and
//! at most [`node::MAX_MEMORIES`] of them), and output size (at most
//! [`output::MAX_OUTPUTS`] values). Log lines are capped at
//! [`node::MAX_LOG`] bytes per call. A call that traps leaves no instance
//! behind: the next call starts a fresh one and calls `init` again.
//!
//! # Host requirements
//!
//! Wasmtime compiles to native code with Cranelift and maps it executable
//! with `mprotect` (no `MAP_JIT`), so a macOS app under the hardened runtime
//! needs the `com.apple.security.cs.allow-unsigned-executable-memory`
//! entitlement; `allow-jit` alone is not enough.

pub mod engine;
pub mod node;
pub mod output;
pub mod world;

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use pipeui_core::doc::{TransformEngine, TransformMode};
use pipeui_core::host::{
    AssetReader, Transform, TransformError, TransformErrorKind, TransformRunner, TransformSpec,
};
use serde_json::{Value, json};

pub use node::{LogLevel, LogLine, LogSink};

use engine::Shared;
use node::{Identity, Node, Plan};

/// The JS engine component, built from `tools/pipeui-js-engine`.
pub const JS_ENGINE: &[u8] = include_bytes!("../assets/pipeui-js-engine.wasm");

/// `assets/pipeui-js-engine.sha256`: the engine's SHA-256 and its sources',
/// which `cargo xtask js-engine --check` verifies.
pub const JS_ENGINE_SHA256: &str = include_str!("../assets/pipeui-js-engine.sha256");

/// The licences of the code compiled into [`JS_ENGINE`], for a host's
/// acknowledgements.
pub const THIRD_PARTY_NOTICES: &str = include_str!("../assets/THIRD-PARTY-NOTICES.txt");

/// How a [`WasmRunner`] is set up.
#[derive(Clone)]
pub struct RunnerOptions {
    /// Where compiled code is cached between runs; none compiles every
    /// component on each start.
    pub cache_dir: Option<PathBuf>,
    /// How many transforms may be live at once.
    pub slots: u32,
    /// The JS engine component ([`JS_ENGINE`] unless a host brings its own
    /// build).
    pub js_engine: &'static [u8],
    /// Where transforms' log lines go.
    pub log: LogSink,
}

impl Default for RunnerOptions {
    fn default() -> Self {
        Self {
            cache_dir: default_cache_dir(),
            slots: engine::DEFAULT_SLOTS,
            js_engine: JS_ENGINE,
            log: Arc::new(drop),
        }
    }
}

/// `<user cache dir>/pipeui/wasmtime`.
pub fn default_cache_dir() -> Option<PathBuf> {
    dirs::cache_dir().map(|dir| dir.join("pipeui").join("wasmtime"))
}

/// Runs `js` and `wasm` transforms. Its engine starts on first use, and
/// every transform it prepares shares it.
pub struct WasmRunner {
    options: RunnerOptions,
    shared: OnceLock<Result<Arc<Shared>, String>>,
}

impl WasmRunner {
    /// A runner set up by `options`.
    pub fn new(options: RunnerOptions) -> Self {
        Self {
            options,
            shared: OnceLock::new(),
        }
    }

    /// The engine, started on first use.
    fn shared(&self) -> Result<Arc<Shared>, TransformError> {
        self.shared
            .get_or_init(|| Shared::new(self.options.slots, self.options.cache_dir.as_deref()))
            .clone()
            .map_err(|message| TransformError::new(TransformErrorKind::Runtime, message))
    }
}

impl TransformRunner for WasmRunner {
    fn prepare(
        &self,
        spec: &TransformSpec,
        assets: &dyn AssetReader,
    ) -> Result<Box<dyn Transform>, TransformError> {
        let (src, js) = match &spec.def.engine {
            TransformEngine::Js { src } => (src, true),
            TransformEngine::Wasm { src } => (src, false),
            TransformEngine::Builtin { name } => {
                return Err(TransformError::new(
                    TransformErrorKind::Interface,
                    format!("`{name}` is a builtin transform, which the core runs itself"),
                ));
            }
        };
        let asset_error = |message: String| TransformError::new(TransformErrorKind::Asset, message);
        let bytes = assets
            .read(&spec.panel, src)
            .map_err(|e| asset_error(format!("{src} couldn't be read: {e}")))?
            .ok_or_else(|| asset_error(format!("{src} doesn't exist in the panel's folder")))?;
        let shared = self.shared()?;
        let config = spec.def.config.clone().unwrap_or(Value::Null);
        let interface =
            |message: String| TransformError::new(TransformErrorKind::Interface, message);
        let (pre, init) = if js {
            let source = std::str::from_utf8(&bytes)
                .map_err(|_| asset_error(format!("{src} isn't UTF-8 text")))?;
            let pre = shared
                .prepare(self.options.js_engine)
                .map_err(|e| interface(format!("the JS engine couldn't start: {e}")))?;
            let mode = match spec.def.mode {
                TransformMode::Value => "value",
                TransformMode::Lines => "lines",
            };
            let envelope = json!({"name": src, "source": source, "mode": mode, "config": config});
            (pre, envelope.to_string())
        } else {
            let pre = shared
                .prepare(&bytes)
                .map_err(|e| interface(format!("{src} isn't a pipeui transform: {e}")))?;
            (pre, config.to_string())
        };
        let who = Identity {
            panel: spec.panel.clone(),
            node: spec.node.clone(),
            sink: self.options.log.clone(),
        };
        let plan = Plan {
            init,
            limits: spec.def.limits.resolve(),
            outputs: spec.def.outputs.clone(),
        };
        let node = Node::start(shared, pre, who, plan)?;
        Ok(Box::new(node))
    }
}

#[cfg(test)]
mod tests;
