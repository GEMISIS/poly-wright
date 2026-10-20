//! pipeui's transform runner.
//!
//! Implements [`pipeui_core::host::TransformRunner`] for `js` and `wasm`
//! transforms: a bundled JS engine (QuickJS compiled to a wasm component)
//! and precompiled components of the `pipeui:transform@0.1.0` WIT world,
//! run under wasmtime with fuel, an epoch deadline, a memory cap and an
//! output cap, and an empty WASI (no preopens, env or sockets).
//!
//! Scope (filled in by its owner): the WIT world, limits, instance caching,
//! the vendored engine and its hash check, and WAT-based tests.

pub use pipeui_core;
