//! The blueprints a [`FakeBackend`](super::FakeBackend) keeps: installed in
//! memory, refused as Leviath refuses them.

use std::collections::BTreeMap;

use polywright_core::blueprints::digest;

use crate::{BackendError, InstalledBlueprint};

/// What a fake backend has installed, and whether it keeps blueprints.
#[derive(Debug, Default)]
pub(super) struct Store {
    /// Whether it keeps blueprints at all.
    pub(super) keeps: bool,
    /// What is installed, by name.
    pub(super) installed: BTreeMap<String, InstalledBlueprint>,
}

impl Store {
    /// Install `manifest` as `name`, refusing a name already installed.
    pub(super) fn install(
        &mut self,
        name: String,
        manifest: &str,
    ) -> Result<InstalledBlueprint, BackendError> {
        if self.installed.contains_key(&name) {
            return Err(BackendError::Rejected(format!(
                "Blueprint '{name}' already exists; edit it instead of creating it again"
            )));
        }
        Ok(self.put(name, manifest))
    }

    /// Replace `name`, refusing one not installed or at another revision
    /// than `pin`.
    pub(super) fn update(
        &mut self,
        name: String,
        pin: &str,
        manifest: &str,
    ) -> Result<InstalledBlueprint, BackendError> {
        match self.installed.get(&name) {
            None => Err(BackendError::NotFound(format!(
                "Blueprint '{name}' not found"
            ))),
            Some(installed) if installed.digest != pin => Err(BackendError::Rejected(format!(
                "Blueprint '{name}' changed since revision {pin}"
            ))),
            Some(_) => Ok(self.put(name, manifest)),
        }
    }

    /// Install `manifest` as `name`, whatever was there.
    pub(super) fn put(&mut self, name: String, manifest: &str) -> InstalledBlueprint {
        let installed = InstalledBlueprint {
            name: name.clone(),
            digest: digest(manifest),
            version: version_of(manifest),
        };
        self.installed.insert(name, installed.clone());
        installed
    }
}

/// The first `version = "..."` of `manifest`: its `[blueprint]` table's,
/// in a manifest PolyWright writes; empty when it has none.
fn version_of(manifest: &str) -> String {
    manifest
        .lines()
        .find_map(|line| line.trim().strip_prefix("version = \""))
        .and_then(|rest| rest.split('"').next())
        .unwrap_or_default()
        .to_string()
}
