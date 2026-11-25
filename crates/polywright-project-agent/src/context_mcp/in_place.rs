//! A run that changes panels in place may not rework one.
//!
//! The Project Agent may have the panel designer change a panel that
//! exists (redraw a mock, rewrite a web view's page), and such a run's desk
//! says its panels are changed in place
//! ([`polywright_context::stage::RunDesk::panels_in_place`]). A rework is
//! agreed with the user as a proposal first, so a write that reworks the
//! panel as the project has it is refused here, where no prompt can talk
//! past it.

use panel_spec::error::{ErrorCode, PanelError};
use polywright_core::panel::{self, PanelFile, PanelStorage};

use super::Run;

/// Why `run` may not write `file`: it changes panels in place, and `file`
/// reworks the panel as the project has it. `None` when it may: for
/// another run, a panel the project lacks or can't read (the fence and the
/// check speak for those), and a small change.
pub(super) fn reworked(run: &Run, file: &PanelFile) -> Option<PanelError> {
    if !run.desk.panels_in_place {
        return None;
    }
    let root = run.store.root().unwrap_or_default();
    let kept = [PanelStorage::Committed, PanelStorage::Local]
        .into_iter()
        .find_map(|storage| {
            std::fs::read_to_string(panel::panel_path(&root, storage, &file.id)).ok()
        })?;
    let before = panel::from_text(&kept).ok()?;
    let why = crate::designer_route::reworked(&before.doc, &file.doc)?;
    let message = format!(
        "this run changes the panel {} in place, and this write reworks it: {why}",
        file.id
    );
    Some(PanelError::new(ErrorCode::OutOfScope, message).expected(
        "the panel's parts, what each shows and the kind each is bound to, kept as they \
             are: a rework is agreed with the user as a proposal first, so say in your summary \
             what was asked that this run could not do",
    ))
}
