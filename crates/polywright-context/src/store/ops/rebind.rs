//! A field's constant binding ([`crate::bound`]) moved to another file
//! that defines the constant once, or dropped: [`Mutation::Rebind`], by
//! the user from a broken binding's card, or by the watcher when the
//! constant left its file for exactly one other (see
//! [`crate::files::bindings`]).
//!
//! [`Mutation::Rebind`]: panel_spec::slice::Mutation::Rebind

use panel_spec::error::ErrorCode;
use panel_spec::path::ProjectPath;
use panel_spec::slice::MutationKind;

use super::super::Refusal;
use super::super::commit::Plan;
use super::{Ctx, writes};
use crate::bound;

/// Bind `item`'s `field`, bound to the constant `name`, to it in `path`
/// instead, which must define it once; with no `path`, unbind it.
pub(super) fn rebind(
    ctx: &Ctx<'_>,
    item: &str,
    field: &str,
    name: &str,
    path: Option<&str>,
) -> Result<Plan, Refusal> {
    let before = ctx.changeable(item, MutationKind::Rebind)?;
    let at = before
        .constants
        .iter()
        .position(|binding| binding.field == field && binding.name == name)
        .ok_or_else(|| {
            Refusal::rejected(
                ErrorCode::BindingUnresolvable,
                format!("{item}'s {field} is bound to no constant {name}"),
            )
        })?;
    let mut record = ctx.touched(&before);
    match path {
        None => {
            record.constants.remove(at);
        }
        Some(path) => {
            let path = ProjectPath::new(path)
                .map_err(|message| Refusal::rejected(ErrorCode::AssetUnavailable, message))?;
            let here = ctx
                .backend
                .project_root()
                .and_then(|root| bound::defined_here(&root, &path, name));
            if let Some(why) = bound::broken_here(&path, here) {
                let label = ctx.catalog.field_label(before.kind.as_str(), field);
                return Err(Refusal::rejected(
                    ErrorCode::BindingUnresolvable,
                    format!("{label}'s constant {name} {why}, so it can't be bound there"),
                ));
            }
            record.constants[at].path = path;
        }
    }
    Ok(writes(record))
}
