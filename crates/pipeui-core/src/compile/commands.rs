//! The command rules: `argv[0]` is a literal, every placeholder has a
//! param, every param is guarded by a `pattern` or `enum` and reads a real
//! port.

use std::collections::BTreeSet;

use super::graph::{Ctx, Side, at, resolve};
use crate::diag::{Code, did_you_mean};
use crate::doc::placeholders;
use crate::pointer;

/// Check every command.
pub(super) fn check(ctx: &mut Ctx<'_>) {
    let commands = ctx.doc.commands.clone();
    for (id, command) in &commands {
        let base = at("commands", id);
        let argv_at = pointer::push(&base, "argv");
        let params: Vec<&str> = command.params.keys().map(String::as_str).collect();
        let mut used = BTreeSet::new();
        match command.argv.first() {
            None => ctx.error(
                Code::BadArgv,
                &argv_at,
                format!("{id}'s argv is empty"),
                Some("argv[0] is the program, such as [\"npm\", \"test\"]".to_owned()),
            ),
            Some(program) if program.is_empty() || program.contains(['{', '}']) => ctx.error(
                Code::BadArgv,
                &pointer::push(&argv_at, "0"),
                format!("{id}'s program {program:?} must be a literal name"),
                Some(
                    "argv[0] is never a placeholder or empty; put values in later arguments"
                        .to_owned(),
                ),
            ),
            Some(_) => {}
        }
        let templates = command
            .argv
            .iter()
            .enumerate()
            .skip(1)
            .map(|(index, arg)| (pointer::push(&argv_at, &index.to_string()), arg))
            .chain(
                command
                    .env
                    .iter()
                    .map(|(key, value)| (pointer::push(&pointer::push(&base, "env"), key), value)),
            );
        for (here, template) in templates {
            match placeholders(template) {
                Err(why) => ctx.error(Code::BadPlaceholder, &here, why, None),
                Ok(names) => {
                    for name in names {
                        used.insert(name.to_owned());
                        if !command.params.contains_key(name) {
                            let hint = did_you_mean(name, &params).or_else(|| {
                                Some(format!(
                                    "declare it in params: {{\"{name}\": {{\"from\": \"node.port\", \"pattern\": \"...\"}}}}"
                                ))
                            });
                            ctx.error(
                                Code::BadPlaceholder,
                                &here,
                                format!("{{{name}}} names no param of {id}"),
                                hint,
                            );
                        }
                    }
                }
            }
        }
        for (name, param) in &command.params {
            let here = pointer::push(&pointer::push(&base, "params"), name);
            if param.pattern.is_none() && param.one_of.is_none() {
                ctx.error(
                    Code::UnguardedParam,
                    &here,
                    format!("{id}'s param {name:?} has neither a pattern nor an enum"),
                    Some(
                        "every value that reaches a command must be checked: add \"pattern\" \
                         or \"enum\""
                            .to_owned(),
                    ),
                );
            }
            if param.one_of.as_ref().is_some_and(Vec::is_empty) {
                ctx.error(
                    Code::BadValue,
                    &pointer::push(&here, "enum"),
                    format!("{id}'s param {name:?} allows no values"),
                    None,
                );
            }
            resolve(ctx, &param.from, Side::Emits, &pointer::push(&here, "from"));
            if !used.contains(name) {
                ctx.warn(
                    Code::Unused,
                    &here,
                    format!("{id}'s param {name:?} is used by no placeholder"),
                );
            }
        }
    }
}
