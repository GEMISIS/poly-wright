//! The project manifest, `.polywright/project.toml`.

use serde::{Deserialize, Serialize};

use crate::decision::Preferences;

/// The manifest's current format version.
pub const MANIFEST_SCHEMA: u32 = 1;

/// What PolyWright knows about the product being built.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectManifest {
    /// The manifest's format version, [`MANIFEST_SCHEMA`].
    pub schema: u32,
    /// The product's name.
    pub name: String,
    /// What the product is, in a sentence or two.
    #[serde(default)]
    pub description: String,
    /// What kind of product it is, such as "static web app" or "native game".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The technology it is built with, such as `["html", "javascript"]`.
    #[serde(default)]
    pub stack: Vec<String>,
    /// The project's decision preferences, overriding the user's defaults.
    #[serde(default)]
    pub preferences: Preferences,
}

impl ProjectManifest {
    /// A manifest for a product called `name`, with nothing else known yet.
    pub fn named(name: &str) -> Self {
        Self {
            schema: MANIFEST_SCHEMA,
            name: name.to_string(),
            description: String::new(),
            kind: None,
            stack: Vec::new(),
            preferences: Preferences::default(),
        }
    }
}
