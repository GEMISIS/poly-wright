//! The `pipeui:transform@0.1.0` world: its WIT, and the check that a
//! precompiled component implements it, with a diagnostic that names the
//! first thing that doesn't match.

use wasmtime::Engine;
use wasmtime::component::Component;
use wasmtime::component::types::{ComponentFunc, ComponentItem, Type};

/// The world's WIT, as shipped in `wit/transform.wit`.
pub const WIT: &str = include_str!("../wit/transform.wit");

/// The world's name, for diagnostics.
pub const WORLD: &str = "pipeui:transform@0.1.0";

/// The one non-WASI import's name.
pub const LOG: &str = "log";
/// `init`'s name.
pub const INIT: &str = "init";
/// `run`'s name.
pub const RUN: &str = "run";

/// `log`'s type, as [`render_func`] writes it.
pub const LOG_TYPE: &str = "func(level: u8, message: string)";
/// `init`'s type.
pub const INIT_TYPE: &str = "func(config: string) -> result<_, string>";
/// `run`'s type.
pub const RUN_TYPE: &str = "func(call: string, inputs: list<tuple<string, string, list<u8>>>) \
     -> result<list<tuple<string, string, list<u8>>>, string>";

/// Imports in this namespace are linked to the empty WASI context.
const WASI_PREFIX: &str = "wasi:";

/// Check `component` against the world: it imports only `log` and WASI,
/// and exports `init` and `run` with exactly the world's types.
pub fn check(engine: &Engine, component: &Component) -> Result<(), String> {
    let ty = component.component_type();
    for (name, item) in ty.imports(engine) {
        if name.starts_with(WASI_PREFIX) {
            continue;
        }
        if name != LOG {
            return Err(format!(
                "the component imports `{name}`, which {WORLD} doesn't provide; \
                 a transform may import only `log` and WASI 0.2 interfaces"
            ));
        }
        expect_func("imports", LOG, LOG_TYPE, &item.ty)?;
    }
    for (name, expected) in [(INIT, INIT_TYPE), (RUN, RUN_TYPE)] {
        let item = ty.get_export(engine, name).ok_or_else(|| {
            format!("the component doesn't export `{name}`; {WORLD} needs `{name}: {expected}`")
        })?;
        expect_func("exports", name, expected, &item.ty)?;
    }
    Ok(())
}

/// `item` is a function of type `expected`, or a diagnostic saying how it
/// differs.
fn expect_func(verb: &str, name: &str, expected: &str, item: &ComponentItem) -> Result<(), String> {
    let found = match item {
        ComponentItem::ComponentFunc(func) => render_func(func),
        other => kind(other),
    };
    if found == expected {
        return Ok(());
    }
    Err(format!(
        "the component {verb} `{name}` as `{found}`, but {WORLD} has `{name}: {expected}`"
    ))
}

/// What kind of item `item` is (`component-instance`, `module`...), from its
/// variant's name.
fn kind(item: &ComponentItem) -> String {
    kebab(&format!("{item:?}"))
}

/// The leading identifier of a `Debug` rendering, in kebab case:
/// `ComponentInstance(..)` is `component-instance`, `U32` is `u32`.
fn kebab(debug: &str) -> String {
    let head = debug
        .split(|c: char| !c.is_ascii_alphanumeric())
        .next()
        .unwrap_or_default();
    let mut out = String::new();
    for (i, c) in head.char_indices() {
        if c.is_ascii_uppercase() && i > 0 {
            out.push('-');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

/// A component function's type in WIT syntax.
pub fn render_func(func: &ComponentFunc) -> String {
    let params: Vec<String> = func
        .params()
        .map(|(name, ty)| format!("{name}: {}", render(&ty)))
        .collect();
    let result = func
        .results()
        .next()
        .map(|ty| format!(" -> {}", render(&ty)))
        .unwrap_or_default();
    format!("func({}){result}", params.join(", "))
}

/// A value type in WIT syntax. Types the world never uses are named by
/// kind only (`record`, `u32`), which is all a diagnostic needs.
fn render(ty: &Type) -> String {
    match ty {
        Type::U8 => "u8".to_string(),
        Type::String => "string".to_string(),
        Type::List(list) => format!("list<{}>", render(&list.ty())),
        Type::Tuple(tuple) => {
            let parts: Vec<String> = tuple.types().map(|ty| render(&ty)).collect();
            format!("tuple<{}>", parts.join(", "))
        }
        Type::Result(result) => {
            let side = |ty: Option<Type>| ty.map_or_else(|| "_".to_string(), |ty| render(&ty));
            format!("result<{}, {}>", side(result.ok()), side(result.err()))
        }
        other => kebab(&format!("{other:?}")),
    }
}

#[cfg(test)]
mod tests;
