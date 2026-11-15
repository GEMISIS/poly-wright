//! The propose tools' arguments read into the changes they ask for: each
//! tool's typed arguments ([`super::args`]) become one mutation, with what
//! to do about duplicates, where it goes and its note.

use panel_spec::error::{ErrorCode, PanelError};
use panel_spec::slice::Mutation;
use polywright_context::stage::Placement;
use polywright_context::store::OnDuplicate;
use serde_json::Value;

use super::{Run, args, parts};

/// What a propose tool asks: the mutation, what to do about duplicates,
/// where it goes and its note.
pub(super) type Asked = (Mutation, OnDuplicate, Placement, String);

/// The mutation the propose tool `name` asks for with `args`, each read
/// whole into its typed arguments ([`args`]): where it goes is the run's
/// default only when it says none.
/// A slice run is never answered one but `propose_annotate`: its access
/// gives it no other ([`tool_names`]).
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
        "propose_set_asset" => {
            let args::SetAsset {
                item,
                slot,
                path,
                placement,
                note,
            } = args::parse(args)?;
            let bytes = wrote(run, &path)?;
            parts::holds_contract(run, (&item, &slot), (&path, &bytes))?;
            asked(Mutation::SetAsset { item, slot, path }, placement, note)
        }
        "propose_link" | "propose_unlink" => {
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
        "propose_annotate" => {
            let args::Annotate {
                item,
                note,
                region,
                placement,
            } = args::parse(args)?;
            let mutation = Mutation::Annotate {
                item,
                note: note.clone(),
                region,
            };
            asked(mutation, placement, note)
        }
        "propose_layer" => {
            let args::Layer {
                item,
                slot,
                layer,
                placement,
                note,
            } = args::parse(args)?;
            asked(
                Mutation::AddEditLayer { item, slot, layer },
                placement,
                note,
            )
        }
        _ => {
            let args::RegisterType {
                kind,
                definition,
                placement,
                note,
            } = args::parse(args)?;
            asked(Mutation::RegisterType { kind, definition }, placement, note)
        }
    }
}

/// The file the run wrote at the project path `path`, when it wrote one:
/// it is in its copy of the project, and not as the project has it. A slot
/// is pointed only at a file the run made, never at another of the
/// project's.
fn wrote(run: &Run, path: &str) -> Result<Vec<u8>, PanelError> {
    let at = panel_spec::path::ProjectPath::new(path)
        .map_err(|error| PanelError::new(ErrorCode::SchemaViolation, error.to_string()))?;
    let copy = run
        .desk
        .workspace
        .as_deref()
        .map(|copy| copy.join(at.as_str()))
        .filter(|file| file.symlink_metadata().is_ok_and(|meta| meta.is_file()))
        .and_then(|file| std::fs::read(file).ok());
    let project = run
        .store
        .root()
        .and_then(|root| std::fs::read(root.join(at.as_str())).ok());
    match copy {
        Some(bytes) if project.as_ref() != Some(&bytes) => Ok(bytes),
        _ => Err(PanelError::new(
            ErrorCode::OutOfScope,
            format!("{path} isn't a file this run wrote: point a slot only at a file you made"),
        )),
    }
}
