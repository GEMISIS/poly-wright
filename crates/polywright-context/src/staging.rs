//! Records written into a task's workspace, not the model.
//!
//! A task works in a copy of the project (`polywright_landing`'s
//! workspaces). What it makes is recorded there as item records the way
//! the project keeps them, checked against the project's kinds by the
//! caller, and reaches the project only when the Lander lands the
//! workspace. Writing there is not a change to the model, so it does not
//! go through [`crate::Store::apply`]: [`stage_record`] is the one way to
//! do it, and it refuses a store that is not a workspace's.
//!
//! Agents' outputs move to staged proposals that placement applies
//! through the store; this path goes with the Lander's record merging.

use crate::backend::{ItemStore, StoreError, WriteToken};
use crate::item::ItemRecord;

/// Write `record` into `workspace`, a task's workspace copy of the
/// project, which the caller says it is by naming the folder it is in:
/// `workspace` must keep its records under `workspace_dir`.
pub fn stage_record(
    workspace: &dyn ItemStore,
    workspace_dir: &std::path::Path,
    record: &ItemRecord,
) -> Result<(), StoreError> {
    match workspace.project_root() {
        Some(root) if root == workspace_dir => workspace.write_item(record, WriteToken::new()),
        _ => Err(StoreError::Invalid {
            path: workspace_dir.to_path_buf(),
            message: "records are staged only in a task's workspace".to_owned(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{FsItems, MemoryItems};
    use crate::ids::ItemId;
    use crate::kind::KindId;

    #[test]
    fn a_record_is_staged_only_in_the_workspace_it_names() {
        let temp = tempfile::tempdir().unwrap();
        let workspace = FsItems::new(temp.path());
        std::fs::create_dir_all(workspace.dir()).unwrap();
        let record = ItemRecord::new(KindId::new("shot").unwrap(), ItemId("a".into()));
        stage_record(&workspace, temp.path(), &record).unwrap();
        assert_eq!(
            workspace.load_item(&record.key()).unwrap(),
            Some(record.clone())
        );
        let elsewhere = temp.path().join("other");
        assert!(stage_record(&workspace, &elsewhere, &record).is_err());
        assert!(stage_record(&MemoryItems::default(), temp.path(), &record).is_err());
    }
}
