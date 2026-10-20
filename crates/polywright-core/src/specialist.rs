//! Project specialists: agents the agent creator designed for one project,
//! kept in `.polywright/agents/<id>.toml` and committed with its code.
//!
//! A project specialist is dispatched exactly like a built-in one: its
//! [`ProjectSpecialist::graph`] is a Leviath inline graph in the same format.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::capability::{CapabilityStatus, ContentNeed, ModelRoute};

/// The project specialist file's current format version.
pub const SPECIALIST_SCHEMA: u32 = 1;

/// A specialist designed for this project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectSpecialist {
    /// The file's format version, [`SPECIALIST_SCHEMA`].
    pub schema: u32,
    /// A stable id, unique among the project's specialists and the built-in
    /// ones, such as `mesh-checker`. It names the file, so it is ASCII
    /// letters, digits, `-` and `_`.
    pub id: String,
    /// The display name.
    pub name: String,
    /// What it is for, shown to the Project Agent so it can choose.
    #[serde(default)]
    pub description: String,
    /// Whether it only reads rather than changing files.
    #[serde(default)]
    pub read_only: bool,
    /// The content types it needs a model to handle; a dispatch checks them
    /// again first.
    #[serde(default)]
    pub needs: Vec<ContentNeed>,
    /// The model its stages try first, chosen by the capability check.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<ModelRoute>,
    /// Why a stage runs on a model other than Meta's Muse Spark, the model
    /// every specialist runs on otherwise: the user asked for it, or its
    /// content needs one. Empty when it runs on Muse alone.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model_reason: String,
    /// Its Leviath run graph, sent inline with the spawn request. Stored as
    /// JSON text, like [`crate::workspace::ViewSpec::a2ui`], so any JSON value
    /// survives a save.
    #[serde(
        serialize_with = "crate::workspace::json_text",
        deserialize_with = "crate::workspace::from_json_text"
    )]
    pub graph: serde_json::Value,
    /// When it was accepted.
    pub created_at: DateTime<Utc>,
}

/// One agent the Agents page lists: a built-in specialist or a project one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentSummary {
    /// Its id, which `dispatch_specialist` takes.
    pub id: String,
    /// The display name.
    pub name: String,
    /// What it is for.
    pub description: String,
    /// Whether it ships with PolyWright rather than being designed for this
    /// project.
    pub built_in: bool,
    /// Whether it only reads.
    pub read_only: bool,
    /// The content types it needs a model to handle.
    pub needs: Vec<ContentNeed>,
    /// The model it routes to first, when it names one.
    pub route: Option<ModelRoute>,
    /// Whether its needs can be met now; `None` when it has none, or they
    /// were not checked.
    pub status: Option<CapabilityStatus>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capability::Direction;

    fn specialist() -> ProjectSpecialist {
        ProjectSpecialist {
            schema: SPECIALIST_SCHEMA,
            id: "mesh-checker".to_string(),
            name: "Mesh checker".to_string(),
            description: "Checks 3D models for holes".to_string(),
            read_only: true,
            needs: vec![ContentNeed {
                mime: "model/obj".to_string(),
                direction: Direction::Read,
                why: "it reads the meshes".to_string(),
            }],
            model_reason: String::new(),
            route: Some(ModelRoute {
                provider: "acme".to_string(),
                model: "mesh-1".to_string(),
            }),
            graph: serde_json::json!({
                "entry": "check",
                "stages": [{"name": "check", "tools": ["read_file"]}],
                "ratio": 0.5,
            }),
            created_at: DateTime::from_timestamp(1_700_000_000, 0).unwrap(),
        }
    }

    #[test]
    fn a_specialist_round_trips_through_toml_and_json() {
        let specialist = specialist();
        let text = toml::to_string_pretty(&specialist).unwrap();
        assert!(text.contains("graph = "), "{text}");
        assert!(text.contains("[[needs]]"), "{text}");
        let back: ProjectSpecialist = toml::from_str(&text).unwrap();
        assert_eq!(back, specialist);
        let json: ProjectSpecialist =
            serde_json::from_str(&serde_json::to_string(&specialist).unwrap()).unwrap();
        assert_eq!(json, specialist);
    }

    #[test]
    fn a_minimal_specialist_takes_its_defaults() {
        let text = "schema = 1\nid = \"x\"\nname = \"X\"\ngraph = \"null\"\n\
                    created_at = \"2026-10-18T09:00:00Z\"\n";
        let specialist: ProjectSpecialist = toml::from_str(text).unwrap();
        assert_eq!(specialist.description, "");
        assert!(!specialist.read_only);
        assert_eq!(specialist.needs, vec![]);
        assert_eq!(specialist.route, None);
        assert_eq!(specialist.graph, serde_json::Value::Null);
        let out = toml::to_string(&specialist).unwrap();
        assert!(!out.contains("route"), "{out}");
    }

    #[test]
    fn the_graph_must_be_json_text() {
        let base = "schema = 1\nid = \"x\"\nname = \"X\"\ncreated_at = \"2026-10-18T09:00:00Z\"\n";
        assert!(
            toml::from_str::<ProjectSpecialist>(&format!("{base}graph = \"{{nope\"\n")).is_err()
        );
        assert!(toml::from_str::<ProjectSpecialist>(&format!("{base}graph = 3\n")).is_err());
    }

    #[test]
    fn a_summary_carries_what_the_agents_page_shows() {
        let specialist = specialist();
        let summary = AgentSummary {
            id: specialist.id.clone(),
            name: specialist.name.clone(),
            description: specialist.description.clone(),
            built_in: false,
            read_only: specialist.read_only,
            needs: specialist.needs.clone(),
            route: specialist.route.clone(),
            status: Some(CapabilityStatus::Unknown),
        };
        assert_eq!(summary.clone(), summary);
        assert!(format!("{summary:?}").contains("mesh-checker"));
    }
}
