//! The project manifest, `.polywright/project.toml`.

use serde::{Deserialize, Serialize};

use crate::decision::Preferences;
use crate::panel::PanelStorage;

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
    /// What the project is, in the user's own words: "a weekly YouTube
    /// channel", "social media for a bakery", "static web app".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The tools its workflow uses: apps, services and languages, such as
    /// `["DaVinci Resolve", "ffmpeg"]` or `["html", "javascript"]`. Older
    /// manifests call it `stack`, which reads the same.
    #[serde(default, alias = "stack")]
    pub tools: Vec<String>,
    /// The project's decision preferences, overriding the user's defaults.
    #[serde(default)]
    pub preferences: Preferences,
    /// Where this project keeps new panels' files, overriding the user's
    /// default (`panel_storage = "local"` keeps them on this machine).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel_storage: Option<PanelStorage>,
    /// What the project's code writes before a path from the project's
    /// root, such as `asset://` (`root_prefix = "asset://"`): its tools
    /// say, never PolyWright. Set from the evidence of the code, or by the
    /// user when the code names files from the root in more than one way;
    /// with none, only relative paths are read as the project's files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_prefix: Option<String>,
    /// What the name of each blueprint of this project's own agents starts
    /// with in Leviath, such as `polywright-movie-demo-3fa9c1-`: Leviath
    /// keeps one blueprint per name for the whole machine, so two projects
    /// with an agent of the same id install it under two names. Set the
    /// first time one of its agents is saved with stages of its own, and
    /// kept with the project, so a second machine installs the same names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_prefix: Option<String>,
}

impl ProjectManifest {
    /// A manifest for a product called `name`, with nothing else known yet.
    pub fn named(name: &str) -> Self {
        Self {
            schema: MANIFEST_SCHEMA,
            name: name.to_string(),
            description: String::new(),
            kind: None,
            tools: Vec::new(),
            preferences: Preferences::default(),
            panel_storage: None,
            root_prefix: None,
            agent_prefix: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decision::{AutonomyLevel, CategoryRule, DecisionCategory};

    #[test]
    fn a_named_manifest_knows_only_its_name() {
        let manifest = ProjectManifest::named("todo-web");
        assert_eq!(manifest.schema, MANIFEST_SCHEMA);
        assert_eq!(manifest.name, "todo-web");
        assert_eq!(manifest.description, "");
        assert_eq!(manifest.kind, None);
        assert_eq!(manifest.tools, Vec::<String>::new());
        assert_eq!(manifest.preferences, Preferences::default());
        assert_eq!(manifest.panel_storage, None);
    }

    #[test]
    fn a_manifest_round_trips_through_toml() {
        let manifest = ProjectManifest {
            schema: MANIFEST_SCHEMA,
            name: "todo-web".to_string(),
            description: "A todo list".to_string(),
            kind: Some("static web app".to_string()),
            tools: vec!["html".to_string(), "css".to_string()],
            preferences: Preferences {
                autonomy: Some(AutonomyLevel::Balanced),
                categories: [(DecisionCategory::Design, CategoryRule::AlwaysAsk)].into(),
            },
            panel_storage: Some(PanelStorage::Local),
            root_prefix: Some("asset://".to_string()),
            agent_prefix: Some("polywright-todo-web-3fa9c1-".to_string()),
        };
        let text = toml::to_string_pretty(&manifest).unwrap();
        assert!(text.contains("kind = \"static web app\""), "{text}");
        assert!(text.contains("panel_storage = \"local\""), "{text}");
        assert!(text.contains("root_prefix = \"asset://\""), "{text}");
        let back: ProjectManifest = toml::from_str(&text).unwrap();
        assert_eq!(back, manifest);
        let json: ProjectManifest =
            serde_json::from_str(&serde_json::to_string(&manifest).unwrap()).unwrap();
        assert_eq!(json, manifest);
    }

    #[test]
    fn an_older_manifest_s_stack_reads_as_its_tools_and_any_kind_is_words() {
        let old: ProjectManifest = toml::from_str(
            "schema = 1\nname = \"todo-web\"\nkind = \"static web app\"\nstack = [\"html\", \
             \"javascript\"]\n",
        )
        .unwrap();
        assert_eq!(old.tools, ["html", "javascript"], "nothing is lost");
        let text = toml::to_string(&old).unwrap();
        assert!(
            text.contains("tools = [\"html\", \"javascript\"]"),
            "{text}"
        );
        assert!(!text.contains("stack"), "{text}");
        let channel: ProjectManifest = toml::from_str(
            "schema = 1\nname = \"Cooking with Sam\"\nkind = \"a weekly YouTube channel\"\ntools \
             = [\"DaVinci Resolve\", \"YouTube Studio\"]\n",
        )
        .unwrap();
        assert_eq!(channel.kind.as_deref(), Some("a weekly YouTube channel"));
        assert_eq!(channel.tools, ["DaVinci Resolve", "YouTube Studio"]);
    }

    #[test]
    fn a_minimal_manifest_takes_its_defaults() {
        let manifest: ProjectManifest = toml::from_str("schema = 1\nname = \"x\"\n").unwrap();
        assert_eq!(manifest, ProjectManifest::named("x"));
        let text = toml::to_string(&ProjectManifest::named("x")).unwrap();
        assert!(!text.contains("kind"), "{text}");
        assert!(!text.contains("panel_storage"), "{text}");
    }
}
