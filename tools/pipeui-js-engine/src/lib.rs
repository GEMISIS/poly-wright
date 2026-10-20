//! pipeui's JS transform engine: QuickJS-ng (through rquickjs) as a
//! `pipeui:transform@0.1.0` component.
//!
//! `init` takes an envelope from the host, as JSON:
//! `{"name": "transforms/x.js", "source": "...", "mode": "value"|"lines",
//! "config": <the node's config>}`. It evaluates the source as an ES module
//! and keeps its `run` (value mode) or `onLines` (lines mode) export.
//!
//! Errors returned to the host start with a kind, `syntax: `, `interface: `
//! or `runtime: `, then `<line>:<column>: ` when the error points into the
//! transform's source.
//!
//! The JS API itself (inputs, outputs, `console`) lives in `prelude.js`.

use std::cell::RefCell;

use rquickjs::{
    CatchResultExt, CaughtError, Context, Ctx, Function, Module, Object, Persistent, Promise,
    Runtime, TypedArray, Value,
};

wit_bindgen::generate!({ path: "../../crates/pipeui-wasm/wit", world: "transform" });

/// The API every transform sees, evaluated before its module.
const PRELUDE: &str = include_str!("prelude.js");

type Output = (String, String, Vec<u8>);

/// Everything one initialized instance keeps between calls.
struct Engine {
    _runtime: Runtime,
    context: Context,
    /// The transform's source name, to find its frames in a stack.
    name: String,
    /// `value` or `lines`.
    mode: String,
    /// `run` or `onLines`.
    entry: Persistent<Function<'static>>,
    /// The prelude's helpers (`value`, `lines`).
    helpers: Persistent<Object<'static>>,
    /// The node's config, passed to every call.
    config: Persistent<Value<'static>>,
    /// Lines mode's `state`, kept across batches.
    state: Persistent<Object<'static>>,
}

thread_local! {
    static ENGINE: RefCell<Option<Engine>> = const { RefCell::new(None) };
}

struct JsTransform;

impl Guest for JsTransform {
    fn init(envelope: String) -> Result<(), String> {
        let engine = start(&envelope)?;
        ENGINE.with(|slot| *slot.borrow_mut() = Some(engine));
        Ok(())
    }

    fn run(call: String, inputs: Vec<Output>) -> Result<Vec<Output>, String> {
        ENGINE.with(|slot| {
            let slot = slot.borrow();
            let engine = slot
                .as_ref()
                .ok_or_else(|| "interface: run was called before init".to_string())?;
            engine.call(&call, inputs)
        })
    }
}

export!(JsTransform);

/// A kind-prefixed error with the location `caught` points to in `name`.
fn describe(kind: &str, name: &str, caught: CaughtError<'_>) -> String {
    let (message, stack) = match &caught {
        CaughtError::Exception(exception) => (
            exception.to_string(),
            exception.stack().unwrap_or_default(),
        ),
        CaughtError::Value(value) => (show(value), String::new()),
        CaughtError::Error(error) => (error.to_string(), String::new()),
    };
    // QuickJS puts a syntax error's location in the message's stack too.
    let message = message.lines().next().unwrap_or_default().to_string();
    match locate(name, &stack) {
        Some((line, column)) => format!("{kind}: {line}:{column}: {message}"),
        None => format!("{kind}: {message}"),
    }
}

/// A thrown non-Error value, as text.
fn show(value: &Value<'_>) -> String {
    value
        .as_string()
        .and_then(|text| text.to_string().ok())
        .or_else(|| {
            value
                .ctx()
                .json_stringify(value.clone())
                .ok()
                .flatten()
                .and_then(|text| text.to_string().ok())
        })
        .unwrap_or_else(|| format!("{value:?}"))
}

/// The first `<name>:<line>:<column>` in `stack`.
fn locate(name: &str, stack: &str) -> Option<(u32, u32)> {
    let needle = format!("{name}:");
    stack.lines().find_map(|frame| {
        let at = frame.find(&needle)?;
        let rest = frame.get(at + needle.len()..)?;
        let mut parts = rest.split(|c: char| !c.is_ascii_digit());
        let line = parts.next()?.parse().ok()?;
        let column = parts.next().and_then(|c| c.parse().ok()).unwrap_or(1);
        Some((line, column))
    })
}

/// A copy of a Uint8Array's bytes.
fn bytes_of(array: &TypedArray<'_, u8>) -> Vec<u8> {
    // SAFETY: the slice is copied before any JavaScript runs again.
    unsafe { array.as_bytes() }.map(<[u8]>::to_vec).unwrap_or_default()
}

/// Evaluate the prelude and the transform's module.
fn start(envelope: &str) -> Result<Engine, String> {
    let runtime = Runtime::new().map_err(|e| format!("runtime: {e}"))?;
    let context = Context::full(&runtime).map_err(|e| format!("runtime: {e}"))?;
    let parts = context.with(|ctx| -> Result<_, String> {
        let envelope: Object = ctx
            .json_parse(envelope)
            .and_then(|v| Object::from_value(v).map_err(Into::into))
            .map_err(|e| format!("interface: the host's envelope isn't JSON: {e}"))?;
        let field = |key: &str| -> Result<String, String> {
            envelope
                .get::<_, String>(key)
                .map_err(|_| format!("interface: the host's envelope has no {key}"))
        };
        let name = field("name")?;
        let source = field("source")?;
        let mode = field("mode")?;
        let config: Value = envelope.get("config").unwrap_or_else(|_| Value::new_null(ctx.clone()));

        let helpers = prelude(&ctx).map_err(|e| format!("runtime: the prelude failed: {e}"))?;

        let declared = Module::declare(ctx.clone(), name.clone(), source)
            .catch(&ctx)
            .map_err(|caught| describe("syntax", &name, caught))?;
        let (module, done) = declared
            .eval()
            .catch(&ctx)
            .map_err(|caught| describe("runtime", &name, caught))?;
        done.finish::<Value>()
            .catch(&ctx)
            .map_err(|caught| describe("runtime", &name, caught))?;

        let export = if mode == "lines" { "onLines" } else { "run" };
        let usage = if mode == "lines" {
            "lines mode needs `export function onLines(lines, emit, state)`"
        } else {
            "value mode needs `export function run(inputs)`"
        };
        let namespace = module.namespace().map_err(|e| format!("runtime: {e}"))?;
        let entry: Value = namespace.get(export).map_err(|e| format!("runtime: {e}"))?;
        let entry = entry
            .into_function()
            .ok_or_else(|| format!("interface: {name} exports no `{export}` function; {usage}"))?;
        let state = Object::new(ctx.clone()).map_err(|e| format!("runtime: {e}"))?;
        Ok((
            name,
            mode,
            Persistent::save(&ctx, entry),
            Persistent::save(&ctx, helpers),
            Persistent::save(&ctx, config),
            Persistent::save(&ctx, state),
        ))
    })?;
    let (name, mode, entry, helpers, config, state) = parts;
    Ok(Engine {
        _runtime: runtime,
        context,
        name,
        mode,
        entry,
        helpers,
        config,
        state,
    })
}

/// Evaluate the prelude, handing it the natives, and return its helpers.
fn prelude<'js>(ctx: &Ctx<'js>) -> rquickjs::Result<Object<'js>> {
    let natives = Object::new(ctx.clone())?;
    natives.set(
        "log",
        Function::new(ctx.clone(), |level: u8, message: String| log(level, &message))?,
    )?;
    natives.set(
        "decode",
        Function::new(ctx.clone(), |ctx: Ctx<'js>, bytes: TypedArray<'js, u8>| {
            String::from_utf8(bytes_of(&bytes)).map_err(|_| {
                rquickjs::Exception::throw_type(&ctx, "the value is not UTF-8 text")
            })
        })?,
    )?;
    natives.set(
        "encode",
        Function::new(ctx.clone(), |ctx: Ctx<'js>, text: String| {
            TypedArray::<u8>::new(ctx, text.into_bytes())
        })?,
    )?;
    let make: Function = ctx.eval(PRELUDE)?;
    make.call((natives,))
}

impl Engine {
    /// One invocation.
    fn call(&self, call: &str, inputs: Vec<Output>) -> Result<Vec<Output>, String> {
        if call != self.mode {
            return Err(format!(
                "interface: {} was prepared for {} mode but called in {call} mode",
                self.name, self.mode
            ));
        }
        self.context.with(|ctx| {
            let run = || -> rquickjs::Result<Vec<Output>> {
                let helpers = self.helpers.clone().restore(&ctx)?;
                let entry = self.entry.clone().restore(&ctx)?;
                let config = self.config.clone().restore(&ctx)?;
                let result: Value = if call == "lines" {
                    let bytes = inputs.into_iter().next().map(|(_, _, b)| b).unwrap_or_default();
                    let lines: Function = helpers.get("lines")?;
                    let state = self.state.clone().restore(&ctx)?;
                    lines.call((entry, TypedArray::<u8>::new(ctx.clone(), bytes)?, state, config))?
                } else {
                    let entries = rquickjs::Array::new(ctx.clone())?;
                    for (i, (port, mime, bytes)) in inputs.into_iter().enumerate() {
                        let entry = rquickjs::Array::new(ctx.clone())?;
                        entry.set(0, port)?;
                        entry.set(1, mime)?;
                        entry.set(2, TypedArray::<u8>::new(ctx.clone(), bytes)?)?;
                        entries.set(i, entry)?;
                    }
                    let value: Function = helpers.get("value")?;
                    value.call((entry, entries, config))?
                };
                let result = match result.clone().into_promise() {
                    Some(promise) => settle(&promise)?,
                    None => result,
                };
                outputs(result)
            };
            run().catch(&ctx).map_err(|caught| {
                if let CaughtError::Error(rquickjs::Error::WouldBlock) = caught {
                    return format!(
                        "runtime: {}'s promise never settled (nothing else can run in a transform)",
                        self.name
                    );
                }
                describe("runtime", &self.name, caught)
            })
        })
    }
}

/// Drive the job queue until `promise` settles.
fn settle<'js>(promise: &Promise<'js>) -> rquickjs::Result<Value<'js>> {
    promise.finish::<Value>()
}

/// The prelude's `[[port, mime, bytes], ...]` as outputs.
fn outputs(result: Value<'_>) -> rquickjs::Result<Vec<Output>> {
    let array = rquickjs::Array::from_value(result)?;
    let mut out = Vec::with_capacity(array.len());
    for item in array.iter::<rquickjs::Array>() {
        let item = item?;
        let port: String = item.get(0)?;
        let mime: String = item.get(1)?;
        let bytes: TypedArray<u8> = item.get(2)?;
        out.push((port, mime, bytes_of(&bytes)));
    }
    Ok(out)
}
