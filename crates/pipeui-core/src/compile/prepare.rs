//! The check-time transform pass: prepare every transform (syntax and
//! interface errors) and run its inline tests, validating each output
//! against its declared type and schema.

use std::collections::BTreeMap;

use serde_json::Value;

use super::Compiled;
use super::graph::at;
use crate::builtins;
use crate::diag::{Code, Diagnostic, Report};
use crate::doc::{PortDecl, TestValue, Transform as Def, TransformEngine, TransformMode};
use crate::host::{
    AssetReader, CancelToken, Named, Transform, TransformCall, TransformError, TransformErrorKind,
    TransformRunner, TransformSpec,
};
use crate::mime::MimePattern;
use crate::payload::Payload;
use crate::pointer;
use crate::schema;

/// Prepare every transform of `compiled` and run its tests, adding what
/// fails to `report`. JS and wasm transforms need `runner`; without one
/// only builtins are run.
pub(super) fn check(
    compiled: &Compiled,
    assets: &dyn AssetReader,
    runner: Option<&dyn TransformRunner>,
    report: &mut Report,
) {
    for (id, def) in &compiled.doc.transforms {
        let base = at("transforms", id);
        let spec = TransformSpec {
            panel: compiled.doc.id.clone(),
            node: id.clone(),
            def: def.clone(),
        };
        let prepare = || -> Option<Result<Box<dyn Transform>, TransformError>> {
            match &def.engine {
                TransformEngine::Builtin { name } => Some(builtins::prepare(name, &spec)),
                _ => runner.map(|runner| runner.prepare(&spec, assets)),
            }
        };
        let first = match prepare() {
            None => continue,
            Some(Ok(transform)) => transform,
            Some(Err(error)) => {
                report.error(prepare_error(&base, &error));
                continue;
            }
        };
        let mut instance = Some(first);
        for (index, test) in def.tests.iter().enumerate() {
            let here = pointer::push(&pointer::push(&base, "tests"), &index.to_string());
            let name = test.name.clone().unwrap_or_else(|| format!("test {index}"));
            let transform = match instance.take().map(Ok).or_else(prepare) {
                Some(Ok(transform)) => transform,
                _ => continue,
            };
            if let Err(why) = run_test(&compiled.doc.schemas, def, transform, test) {
                report.error(Diagnostic::new(
                    Code::TransformTest,
                    &here,
                    format!("{id}'s {name:?} failed: {why}"),
                ));
            }
        }
    }
}

/// The diagnostic for a failed `prepare`.
fn prepare_error(base: &str, error: &TransformError) -> Diagnostic {
    let code = match error.kind {
        TransformErrorKind::Syntax => Code::TransformSyntax,
        TransformErrorKind::Asset => Code::MissingAsset,
        _ => Code::TransformInterface,
    };
    Diagnostic::new(code, &pointer::push(base, "src"), error.to_string())
}

/// Run one test on a fresh instance; why it failed.
fn run_test(
    schemas: &BTreeMap<String, Value>,
    def: &Def,
    mut transform: Box<dyn Transform>,
    test: &crate::doc::TransformTest,
) -> Result<(), String> {
    for port in test.inputs.keys() {
        if !def.inputs.contains_key(port) {
            return Err(format!("it gives {port:?}, which is not an input"));
        }
    }
    let call = match def.mode {
        TransformMode::Lines => {
            let (port, value) = test
                .inputs
                .iter()
                .next()
                .ok_or("a lines test gives its one input")?;
            TransformCall::Lines {
                port: port.clone(),
                lines: as_lines(value),
            }
        }
        TransformMode::Value => TransformCall::Value(
            test.inputs
                .iter()
                .map(|(port, value)| Named {
                    port: port.clone(),
                    payload: literal(&def.inputs[port], value),
                })
                .collect(),
        ),
    };
    let outputs = transform
        .run(call, &CancelToken::new())
        .map_err(|e| e.to_string())?;
    let named = |name: &str| schemas.get(name).cloned();
    for output in &outputs {
        let decl = def.outputs.get(&output.port).ok_or_else(|| {
            format!(
                "it emitted {:?}, which is not a declared output",
                output.port
            )
        })?;
        if !MimePattern::Exact(decl.mime.clone()).matches(&output.payload.mime) {
            return Err(format!(
                "{} is declared {} but it emitted {}",
                output.port, decl.mime, output.payload.mime
            ));
        }
        let labelled = Payload::new(decl.mime.clone(), output.payload.data.clone());
        if let Some(problem) = schema::validate_payload(&labelled, &named).first() {
            return Err(format!(
                "{} doesn't fit its type {}: {}: {}",
                output.port,
                decl.mime,
                if problem.pointer.is_empty() {
                    "(value)"
                } else {
                    &problem.pointer
                },
                problem.message
            ));
        }
    }
    for (port, want) in &test.expect {
        let got = outputs
            .iter()
            .find(|output| &output.port == port)
            .ok_or_else(|| format!("it was expected to emit {port:?} but didn't"))?;
        if !same(want, &got.payload) {
            return Err(format!(
                "{port} was expected to be {} but was {}",
                show(want),
                String::from_utf8_lossy(&got.payload.data)
            ));
        }
    }
    Ok(())
}

/// A test literal as lines.
fn as_lines(value: &TestValue) -> Vec<String> {
    match value {
        TestValue::Lines(lines) => lines.clone(),
        TestValue::Text(text) => text.lines().map(str::to_owned).collect(),
        TestValue::Json(json) => vec![json.to_string()],
    }
}

/// A test literal as a payload of the input's declared type.
fn literal(decl: &PortDecl, value: &TestValue) -> Payload {
    match value {
        TestValue::Json(json) => Payload::json_as(decl.mime.clone(), json),
        TestValue::Text(text) => Payload::new(decl.mime.clone(), text.as_bytes().into()),
        TestValue::Lines(lines) => {
            Payload::new(decl.mime.clone(), lines.join("\n").into_bytes().into())
        }
    }
}

/// Whether `got` is what `want` describes.
fn same(want: &TestValue, got: &Payload) -> bool {
    match want {
        TestValue::Json(json) => got.as_json().ok().as_ref() == Some(json),
        TestValue::Text(text) => got.as_text().ok() == Some(text.as_str()),
        TestValue::Lines(lines) => {
            got.as_text()
                .ok()
                .map(|text| text.lines().collect::<Vec<_>>())
                == Some(lines.iter().map(String::as_str).collect())
        }
    }
}

/// A test literal as it was written.
fn show(value: &TestValue) -> String {
    match value {
        TestValue::Json(json) => json.to_string(),
        TestValue::Text(text) => format!("{text:?}"),
        TestValue::Lines(lines) => format!("{lines:?}"),
    }
}
