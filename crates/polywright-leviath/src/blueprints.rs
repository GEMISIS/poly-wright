//! The blueprints installed in Leviath: listing them, installing one, and
//! replacing one at the revision the user saw.
//!
//! Leviath keeps these on the window's own sidecar: installing and
//! replacing a blueprint are ordinary mutations, not admin ones.
//! `createBlueprint` refuses a name already installed (`CONFLICT`), and
//! `updateBlueprint` is pinned to a digest, so a copy changed since it was
//! read is refused rather than overwritten. Leviath keeps a manifest byte
//! for byte and its digest is the SHA-256 of that text, which is how
//! PolyWright tells its own copy from an edited one.

use std::time::Duration;

use polywright_backend::{BackendError, InstalledBlueprint};
use serde::Deserialize;
use serde_json::json;

use crate::gql::{Client, backend_error, decode};

/// One page of the blueprints installed under any of `$names`.
pub const BLUEPRINTS: &str = "query PolywrightBlueprints($names: [String!]!, $after: Cursor) {
  blueprints(filter: { name: { in: $names } }, first: 100, after: $after) {
    cursor
    results { name digest version }
  }
}";

/// Install a blueprint; a name already installed is refused.
pub const CREATE_BLUEPRINT: &str =
    "mutation PolywrightCreateBlueprint($request: CreateBlueprintRequest!) {
  createBlueprint(request: $request) { blueprint { name digest version } }
}";

/// Replace an installed blueprint, pinned to the revision it replaces.
pub const UPDATE_BLUEPRINT: &str =
    "mutation PolywrightUpdateBlueprint($request: UpdateBlueprintRequest!) {
  updateBlueprint(request: $request) { blueprint { name digest version } }
}";

/// The most pages read: one blueprint a name, so a page of 100 holds every
/// one PolyWright ships, and the bound only stops a server that never says
/// it is done.
pub const MAX_BLUEPRINT_PAGES: usize = 20;

/// A blueprint as these documents read it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Blueprint {
    /// Its name.
    pub name: String,
    /// Its revision's digest.
    pub digest: String,
    /// Its `[blueprint] version`.
    pub version: String,
}

impl From<Blueprint> for InstalledBlueprint {
    fn from(blueprint: Blueprint) -> Self {
        Self {
            name: blueprint.name,
            digest: blueprint.digest,
            version: blueprint.version,
        }
    }
}

/// A page of blueprints.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Page {
    /// Where the next page starts; `None` on the last.
    pub cursor: Option<String>,
    /// The blueprints.
    pub results: Vec<Blueprint>,
}

/// `{ blueprints }` from [`BLUEPRINTS`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct BlueprintsData {
    /// The page.
    pub blueprints: Page,
}

/// The blueprint a write answers with.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Written {
    /// It, as it now stands.
    pub blueprint: Blueprint,
}

/// `{ createBlueprint }` from [`CREATE_BLUEPRINT`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateData {
    /// What was installed.
    pub create_blueprint: Written,
}

/// `{ updateBlueprint }` from [`UPDATE_BLUEPRINT`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateData {
    /// What it now is.
    pub update_blueprint: Written,
}

/// The blueprints installed under any of `names`, page by page.
pub async fn list(
    client: &Client,
    names: &[String],
    timeout: Duration,
) -> Result<Vec<InstalledBlueprint>, BackendError> {
    let mut found = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..MAX_BLUEPRINT_PAGES {
        let variables = json!({ "names": names, "after": after });
        let page: BlueprintsData = client
            .request(BLUEPRINTS, variables, timeout)
            .await
            .and_then(decode)
            .map_err(backend_error)?;
        found.extend(page.blueprints.results.into_iter().map(Into::into));
        after = page.blueprints.cursor;
        if after.is_none() {
            break;
        }
    }
    Ok(found)
}

/// Install `manifest` as `name`.
pub async fn create(
    client: &Client,
    name: &str,
    manifest: &str,
    timeout: Duration,
) -> Result<InstalledBlueprint, BackendError> {
    let variables = json!({ "request": { "name": name, "manifest": manifest } });
    let data: CreateData = client
        .request(CREATE_BLUEPRINT, variables, timeout)
        .await
        .and_then(decode)
        .map_err(backend_error)?;
    Ok(data.create_blueprint.blueprint.into())
}

/// Replace `name`, at revision `digest`, with `manifest`.
pub async fn update(
    client: &Client,
    name: &str,
    digest: &str,
    manifest: &str,
    timeout: Duration,
) -> Result<InstalledBlueprint, BackendError> {
    let variables = json!({ "request": {
        "blueprint": { "name": name, "digest": digest },
        "manifest": manifest,
    } });
    let data: UpdateData = client
        .request(UPDATE_BLUEPRINT, variables, timeout)
        .await
        .and_then(decode)
        .map_err(backend_error)?;
    Ok(data.update_blueprint.blueprint.into())
}

#[cfg(test)]
#[path = "blueprints_tests.rs"]
mod tests;
