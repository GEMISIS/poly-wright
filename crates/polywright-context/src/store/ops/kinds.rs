//! Registering kinds: a new one, a new definition for one the project
//! has, or several at once that may link to each other. Core kinds can't
//! be replaced.

use panel_spec::error::{ErrorCode, PanelError};
use panel_spec::slice::Mutation;
use serde_json::Value;

use super::super::Refusal;
use super::super::commit::{Plan, Write};
use super::Ctx;
use crate::kind::{KindCatalog, KindDef, KindProblem, lint};

/// Register `kind` as `definition` (a kind's YAML or JSON as a value; its
/// `id` may be left out).
pub(super) fn register(ctx: &Ctx<'_>, kind: &str, definition: &Value) -> Result<Plan, Refusal> {
    let mut definition = definition.clone();
    let Value::Object(fields) = &mut definition else {
        return Err(Refusal::rejected(
            ErrorCode::SchemaViolation,
            "a kind's definition is an object: its name, fields, parts and refs",
        ));
    };
    fields
        .entry("id")
        .or_insert_with(|| Value::String(kind.to_owned()));
    let def: KindDef = serde_json::from_value(definition).map_err(|error| {
        Refusal::rejected(
            ErrorCode::SchemaViolation,
            format!("the kind {kind:?} doesn't read as a kind: {error}"),
        )
    })?;
    if def.id.as_str() != kind {
        return Err(Refusal::rejected(
            ErrorCode::SchemaViolation,
            format!("the definition is of {:?}, not {kind:?}", def.id.as_str()),
        ));
    }
    register_all(ctx, vec![def])
}

/// Register every one of `defs` together: each checked on its own, and
/// all of them against the project's other kinds and each other, so
/// kinds that link to each other register at once.
pub(super) fn register_all(ctx: &Ctx<'_>, defs: Vec<KindDef>) -> Result<Plan, Refusal> {
    let project = ctx.backend.load_kinds()?;
    for def in &defs {
        let kind = def.id.as_str();
        let known = project.iter().any(|other| other.id == def.id);
        if let Some(scope) = ctx.envelope.and_then(|envelope| envelope.scope.as_ref()) {
            let allowed =
                scope.mutate_kinds.contains(kind) || (!known && scope.create_kinds.contains(kind));
            if !allowed {
                return Err(Refusal::Rejected(
                    PanelError::new(
                        ErrorCode::OutOfScope,
                        format!("this run may not register the kind {kind:?}"),
                    )
                    .actual(kind.to_owned()),
                ));
            }
        }
        lint::reserved(def).map_err(|message| {
            Refusal::rejected(
                ErrorCode::SchemaViolation,
                format!("the kind {kind:?} can't be used: {message}"),
            )
        })?;
    }
    let (_, before) = KindCatalog::with_project(project.clone());
    let mut after: Vec<KindDef> = project
        .into_iter()
        .filter(|other| defs.iter().all(|def| def.id != other.id))
        .collect();
    after.extend(defs.iter().cloned());
    let (_, problems) = KindCatalog::with_project(after);
    let new: Vec<&KindProblem> = problems.iter().filter(|p| !before.contains(p)).collect();
    if !new.is_empty() {
        let text: Vec<String> = new.iter().map(ToString::to_string).collect();
        return Err(Refusal::rejected(
            ErrorCode::SchemaViolation,
            text.join("; "),
        ));
    }
    let mut plan = Plan::new(
        defs.iter()
            .map(|def| Write::Kind(Box::new(def.clone())))
            .collect(),
    );
    if defs.len() > 1 {
        plan.effects = defs.iter().map(registration).collect();
    }
    Ok(plan)
}

/// The mutation that registers `def`.
pub(super) fn registration(def: &KindDef) -> Mutation {
    Mutation::RegisterType {
        kind: def.id.to_string(),
        definition: serde_json::to_value(def).unwrap_or(Value::Null),
    }
}
