//! The propose tools' arguments read into the changes they ask for: each
//! tool's typed arguments ([`super::args`]) become one mutation, with what
//! to do about duplicates, where it goes and its note.

use panel_spec::error::PanelError;
use panel_spec::slice::Mutation;
use polywright_context::stage::Placement;
use polywright_context::store::OnDuplicate;
use serde_json::Value;

use super::{Run, args};

/// What a propose tool asks: the mutation, what to do about duplicates,
/// where it goes and its note.
pub(super) type Asked = (Mutation, OnDuplicate, Placement, String);

/// The mutation the propose tool `name` asks for with `args`, each read
/// whole into its typed arguments ([`args`]): where it goes is the run's
/// default only when it says none.
pub(super) fn mutation(run: &Run, name: &str, args: &Value) -> Result<Asked, PanelError> {
    let placed = |placement: Option<Placement>| placement.unwrap_or(run.desk.placement);
    let asked =
        |mutation, placement, note| Ok((mutation, OnDuplicate::Ask, placed(placement), note));
    match name {
        "propose_create" => {
            let args::Create {
                kind,
                id,
                fields,
                on_duplicate,
                placement,
                note,
            } = args::parse(args)?;
            let mutation = Mutation::CreateItem { kind, id, fields };
            Ok((mutation, on_duplicate.into(), placed(placement), note))
        }
        "propose_copy" => {
            let args::Copy {
                from,
                onto,
                kind,
                id,
                fields,
                parts,
                links,
                map,
                set,
                placement,
                note,
            } = args::parse(args)?;
            let mutation = Mutation::CopyItem {
                from,
                onto,
                kind,
                id,
                fields,
                parts,
                links,
                map,
                set,
            };
            asked(mutation, placement, note)
        }
        "propose_set_field" => {
            let args::SetField {
                item,
                path,
                value,
                placement,
                note,
            } = args::parse(args)?;
            asked(Mutation::SetField { item, path, value }, placement, note)
        }
        // propose_link or propose_unlink: the access gives it no other.
        _ => {
            let args::Link {
                from,
                link,
                to,
                placement,
                note,
            } = args::parse(args)?;
            let mutation = match name == "propose_link" {
                true => Mutation::AddLink { from, link, to },
                false => Mutation::RemoveLink { from, link, to },
            };
            asked(mutation, placement, note)
        }
    }
}
