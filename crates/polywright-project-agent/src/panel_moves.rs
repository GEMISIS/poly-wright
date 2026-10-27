//! Where panels' files are kept: committed with the project, or on this
//! machine only ([`Service::move_panel`]), and where new ones go
//! ([`Service::panel_storage`]).

use polywright_core::panel::PanelStorage;
use polywright_core::panel_versions::ChangedBy;

use crate::service::{Service, no_such_view};

/// Why a panel whose file is broken does not move.
pub(crate) const BROKEN_PANEL: &str =
    "This panel's file has an error. Fix it, or ask the Project Agent to, before moving the panel.";

impl Service {
    /// MovePanel: keep the panel `id`'s file in `storage`.
    pub(crate) fn move_panel(&self, id: &str, storage: PanelStorage) {
        let ids = [id.to_string()];
        let _changing = self.panel_change();
        self.before_panel_change(&ids);
        let saved = self.change_view(id, &mut |workspace| {
            let view = workspace
                .views
                .iter_mut()
                .find(|view| view.id == id)
                .ok_or_else(|| no_such_view(id))?;
            if view.error.is_some() {
                return Err(BROKEN_PANEL.to_string());
            }
            view.storage = storage;
            Ok(())
        });
        if saved {
            let summary = match storage {
                PanelStorage::Committed => "Moved into the project",
                PanelStorage::Local => "Moved to this machine only",
            };
            self.after_panel_change(&ids, ChangedBy::You, summary);
        }
    }

    /// Where new panels' files go: the project's choice, else the user's.
    pub(crate) fn panel_storage(&self) -> PanelStorage {
        self.manifest()
            .and_then(|manifest| manifest.panel_storage)
            .unwrap_or_else(|| self.user_settings().panel_storage)
    }
}
