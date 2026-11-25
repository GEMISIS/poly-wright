//! Project specialists: agents the agent creator designed for one project,
//! kept in `.polywright/agents/<id>.toml` and committed with its code.
//!
//! A project specialist is dispatched exactly like a built-in one: its
//! [`ProjectSpecialist::graph`] is a Leviath inline graph in the same format.
//!
//! A specialist is a workflow from the project's kinds to its kinds: it
//! [consumes](ProjectSpecialist::consumes) items of some and
//! [produces](ProjectSpecialist::produces) items of others. What its models
//! have to read and write follows from those kinds' parts
//! ([`ProjectSpecialist::content_needs`]), beside any `needs` it names
//! itself.

use crate::clock::Timestamp;
use leviath_core::mime::{MimeRegistry, MimeType};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::capability::{CapabilityStatus, ContentNeed, Direction, ModelRoute};
use crate::kind::{KindCatalog, KindRef};
use crate::saved_agents::{LeviathCopy, Origin};

pub mod stages;

pub use stages::{EDGE_CONDITIONS, Purpose, StageDecl, StageRole};

/// The project specialist file's current format version.
pub const SPECIALIST_SCHEMA: u32 = 1;

/// What a specialist's run does with a region when the run is continued after
/// it finished. Leviath cannot apply it yet (leviath#1035 proposes
/// `on_continue` per region), so it is recorded with the design, not put in
/// the graph, to be applied later.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Continuation {
    /// The region's contents carry into the continued run.
    Keep,
    /// The region starts empty again.
    Clear,
    /// The region's contents carry as a summary.
    Compact,
}

/// One region of a specialist's context: what it is, how big, and why it was
/// chosen that way, the way [`ProjectSpecialist::model_reason`] says why a
/// model was.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegionChoice {
    /// The region's name in the graph's layout.
    pub name: String,
    /// Its kind: `pinned`, `keyed`, `sliding_window`, `temporary`,
    /// `compacting`, `clearable` and so on. Set from the graph by PolyWright.
    #[serde(default)]
    pub kind: String,
    /// Its budget, such as `5%`. Set from the graph by PolyWright.
    #[serde(default)]
    pub budget: String,
    /// One line on why: what it holds and why that kind and size fit.
    #[serde(default)]
    pub reason: String,
    /// What a continued run does with it, when the design says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_continue: Option<Continuation>,
}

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
    /// What its work centres on, in words about the work, never folders:
    /// "the UI, not other parts of the system". It is never a fence: the
    /// agent changes whatever its task needs, and says why in its report.
    /// `None` for an agent saved before focus existed, or one that works
    /// where each task leads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<String>,
    /// The content types it needs a model to handle; a dispatch checks them
    /// again first.
    #[serde(default)]
    pub needs: Vec<ContentNeed>,
    /// The kinds of items it takes in, such as a `character`'s `sheet`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub consumes: Vec<KindRef>,
    /// The kinds of items it hands back, such as a `shot`'s `frame`: the
    /// files its run hands back become items of these kinds.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub produces: Vec<KindRef>,
    /// Its context regions and why each is the kind and size it is,
    /// including what PolyWright's design repair changed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub regions: Vec<RegionChoice>,
    /// The model its stages try first, chosen by the capability check.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<ModelRoute>,
    /// Why a stage runs on models other than PolyWright's role lists, which
    /// every specialist runs on otherwise: the user asked for it, or its
    /// content needs one. Empty when it runs on the role lists alone.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model_reason: String,
    /// Its Leviath run graph, sent inline with the spawn request. Stored as
    /// JSON text, like [`crate::workspace::ViewSpec::doc`], so any JSON value
    /// survives a save.
    #[serde(serialize_with = "json_text", deserialize_with = "from_json_text")]
    pub graph: serde_json::Value,
    /// What each stage of its graph is for, as its design declared it:
    /// what PolyWright routes it and picks its models by. Empty for an
    /// agent saved before stages were declared.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stages: Vec<StageDecl>,
    /// The role each stage's models were chosen for, where its design named
    /// one (`model_role`), and the stage a review stage judges: a dispatch
    /// re-partitions a review's models by what is connected
    /// ([`crate::capability::roles::repartition`]). Empty for an agent saved
    /// before roles, or one whose stages name their own models.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roles: Vec<crate::capability::roles::StageRole>,
    /// When it was accepted.
    pub created_at: Timestamp,
}

impl ProjectSpecialist {
    /// What its models have to read and write: its own `needs`, then what
    /// reading the kinds it consumes and writing the kinds it produces
    /// takes in `catalog`. A type counts, declared or a slot's, unless
    /// `registry` says it is text, which every model reads and writes, or it
    /// is anything (`*/*`), which names no type ([`needs_a_model`]). Each
    /// need is listed once.
    pub fn content_needs(
        &self,
        catalog: &KindCatalog,
        registry: &MimeRegistry,
    ) -> Vec<ContentNeed> {
        let mut needs: Vec<ContentNeed> = self
            .needs
            .iter()
            .filter(|need| needs_a_model(&need.mime, registry))
            .cloned()
            .collect();
        let sides = [
            (&self.consumes, Direction::Read, "it reads"),
            (&self.produces, Direction::Write, "it makes"),
        ];
        for (kinds, direction, verb) in sides {
            for kind in kinds {
                for slot in kind.slots(catalog) {
                    let why = format!("{verb} a {}'s {}", kind.kind, slot.name);
                    let purpose = slot
                        .purpose
                        .clone()
                        .filter(|_| direction == Direction::Write);
                    for pattern in &slot.accepts {
                        let known = needs
                            .iter_mut()
                            .find(|need| need.mime == *pattern && need.direction == direction);
                        match known {
                            // A need the agent named without a purpose
                            // takes the one its kind's slot says.
                            Some(need) => {
                                need.purpose = need.purpose.take().or_else(|| purpose.clone());
                            }
                            None if needs_a_model(pattern, registry) => {
                                needs.push(ContentNeed {
                                    mime: pattern.clone(),
                                    direction,
                                    why: why.clone(),
                                    purpose: purpose.clone(),
                                });
                            }
                            None => {}
                        }
                    }
                }
            }
        }
        needs
    }
}

/// Whether handling `pattern` takes a model that says it can: it names a
/// type or a family, not anything (`*/*`), and `registry` does not say its
/// bytes are text.
pub fn needs_a_model(pattern: &str, registry: &MimeRegistry) -> bool {
    let typed = match pattern.split_once('/') {
        Some(("*", _)) => return false,
        Some((family, "*")) => format!("{family}/x"),
        _ => pattern.to_owned(),
    };
    MimeType::parse(&typed).is_ok_and(|mime| !registry.info(&mime).text)
}

/// One stage of a run graph and the models it names, each by its bare
/// name ([`crate::capability::resolve::bare_id`]): a task runs it so,
/// whatever provider a saved design still names, and Leviath picks the
/// provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageModels {
    /// The stage's name.
    pub stage: String,
    /// The models its list names, in order.
    pub models: Vec<String>,
}

/// Whether `stage`, a run graph's stage, has its models picked for each
/// task: it lists none (`models = []`) and may not fall back to the user's
/// own model, so it runs only once whoever starts it names them (the media
/// editor's, for the file it changes).
pub fn picked_per_task(stage: &serde_json::Value) -> bool {
    let model = &stage["model"];
    model["models"].as_array().is_some_and(Vec::is_empty) && model["allow_user_default"] == false
}

/// Every stage of `graph` with the models it names, in order.
pub fn stage_models(graph: &serde_json::Value) -> Vec<StageModels> {
    let stages = graph["stages"].as_array().into_iter().flatten();
    stages
        .map(|stage| StageModels {
            stage: stage["name"].as_str().unwrap_or_default().to_string(),
            models: stage["model"]["models"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|entry| {
                    let model = entry["model"].as_str()?;
                    Some(crate::capability::resolve::bare_id(model).to_string())
                })
                .collect(),
        })
        .collect()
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
    /// were not checked. For a project agent, its worst stage's
    /// ([`AgentSummary::blocked`]).
    pub status: Option<CapabilityStatus>,
    /// Each stage that handles content beyond text, with where it stands;
    /// empty when they were not checked.
    pub stages: Vec<StageStatus>,
    /// For an agent installed in Leviath rather than built in or made for
    /// this project, the copy installed there; its id is its name.
    pub installed: Option<LeviathCopy>,
    /// For an agent whose models are picked for each task rather than named
    /// once, how they are picked, in words, said where its model would be.
    pub models_note: Option<String>,
    /// For a project agent saved with a whole graph of its own, what can
    /// bring it to the new kind of agent, a hookup of a block; for one
    /// brought there, that it can go back. `None` for every other agent.
    pub update: Option<AgentUpdate>,
}

/// What can be done about a project agent saved in the older whole-graph
/// format ([`ProjectSpecialist`]), now that an agent is a hookup of a block
/// PolyWright ships ([`crate::hookup`]). Nothing is done until the user
/// asks: opening or listing a project changes no agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentUpdate {
    /// PolyWright can convert it by itself: into a hookup of the block
    /// installed as `block`, whose file lands on `makes` (`kind.piece`).
    /// Its old file is kept, so the change can be undone.
    Convert {
        /// The block's installed name, such as `polywright-make-image`.
        block: String,
        /// The piece its file lands on.
        makes: String,
    },
    /// What it makes has a block, but no hookup can be worked out of it by
    /// itself (`why`): the Project Agent can set it up again from what it
    /// is for.
    Recreate {
        /// Why it can't be converted, in a sentence.
        why: String,
    },
    /// It was converted, and its old file is kept: going back puts the old
    /// file in its place.
    Undo,
}

impl AgentSummary {
    /// Where it comes from.
    pub fn origin(&self) -> Origin {
        match (self.built_in, &self.installed) {
            (true, _) => Origin::BuiltIn,
            (false, Some(_)) => Origin::Installed,
            (false, None) => Origin::Project,
        }
    }

    /// The stage that stands worst: the first that has nothing known to
    /// run on, else the first that waits for a provider; `None` when every
    /// stage can run now.
    pub fn blocked(&self) -> Option<&StageStatus> {
        let rank = |stage: &&StageStatus| match stage.status {
            CapabilityStatus::Available { .. } => 0,
            CapabilityStatus::NeedsProvider { .. } => 1,
            CapabilityStatus::Unknown => 2,
        };
        let worst = self.stages.iter().map(|stage| rank(&stage)).max()?;
        if worst == 0 {
            return None;
        }
        self.stages.iter().find(|stage| rank(stage) == worst)
    }
}

/// Where one stage of a project agent stands: what it needs its model to
/// handle, whether a model can, and what reaches it as text standing in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageStatus {
    /// The stage's name.
    pub stage: String,
    /// What it needs its model to handle beyond text.
    pub needs: Vec<ContentNeed>,
    /// Whether that can be met now.
    pub status: CapabilityStatus,
    /// The types it reads that its model doesn't take: Leviath hands them
    /// over as text standing in, so the stage still runs.
    pub stand_in_reads: Vec<String>,
}

/// Serialize a JSON value as JSON text, for a TOML file.
pub(crate) fn json_text<S: Serializer>(
    value: &serde_json::Value,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&value.to_string())
}

/// Read a JSON value stored as JSON text by [`json_text`].
pub(crate) fn from_json_text<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<serde_json::Value, D::Error> {
    let text = String::deserialize(deserializer)?;
    serde_json::from_str(&text).map_err(serde::de::Error::custom)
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
            focus: None,
            needs: vec![ContentNeed {
                purpose: None,
                mime: "model/obj".to_string(),
                direction: Direction::Read,
                why: "it reads the meshes".to_string(),
            }],
            consumes: Vec::new(),
            produces: Vec::new(),
            regions: Vec::new(),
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
            stages: Vec::new(),
            roles: Vec::new(),
            created_at: Timestamp::from_unix(1_700_000_000, 0).unwrap(),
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
    fn a_stage_has_its_models_picked_for_each_task_when_it_names_none_and_has_no_fallback() {
        let stage = |model: serde_json::Value| serde_json::json!({"name": "edit", "model": model});
        let picked = serde_json::json!({"models": [], "allow_user_default": false});
        assert!(picked_per_task(&stage(picked)));
        // The user's own model to fall back on, or a model named: not so.
        assert!(!picked_per_task(&stage(serde_json::json!({"models": []}))));
        let named = serde_json::json!({"models": [{"model": "m"}], "allow_user_default": false});
        assert!(!picked_per_task(&stage(named)));
        assert!(!picked_per_task(&serde_json::json!({"name": "bare"})));
    }

    #[test]
    fn each_stage_lists_the_models_it_names() {
        let graph = serde_json::json!({"stages": [
            {"name": "plan", "model": {"models": [{"model": "muse-spark-1.3"}]}},
            {"name": "render", "model": {"models": [
                {"provider": "meta", "model": "muse-image-1.0"}, {"provider": "x"}
            ]}},
            {}
        ]});
        let listed = stage_models(&graph);
        let names: Vec<(&str, Vec<&str>)> = listed
            .iter()
            .map(|stage| {
                let models = stage.models.iter().map(String::as_str).collect();
                (stage.stage.as_str(), models)
            })
            .collect();
        assert_eq!(
            names,
            vec![
                ("plan", vec!["muse-spark-1.3"]),
                ("render", vec!["muse-image-1.0"]),
                ("", vec![]),
            ]
        );
        assert_eq!(stage_models(&serde_json::Value::Null), vec![]);
    }

    #[test]
    fn a_minimal_specialist_takes_its_defaults() {
        let text = "schema = 1\nid = \"x\"\nname = \"X\"\ngraph = \"null\"\n\
                    created_at = \"2026-10-18T09:00:00Z\"\n";
        let specialist: ProjectSpecialist = toml::from_str(text).unwrap();
        assert_eq!(specialist.description, "");
        assert!(!specialist.read_only);
        assert_eq!(specialist.needs, vec![]);
        assert_eq!(specialist.consumes, vec![]);
        assert_eq!(specialist.produces, vec![]);
        assert_eq!(specialist.route, None);
        assert_eq!(specialist.graph, serde_json::Value::Null);
        let out = toml::to_string(&specialist).unwrap();
        assert!(!out.contains("route"), "{out}");
        assert!(!out.contains("consumes"), "{out}");
        assert!(!out.contains("produces"), "{out}");
    }

    /// A story project's kinds: characters with a sheet picture, scenes in
    /// Markdown, shots with a frame and a clip, and notes of any type.
    fn story() -> KindCatalog {
        let kinds = [
            r#"
id = "character"
name = "Character"
[[parts]]
name = "sheet"
accepts = ["image/*"]
"#,
            r#"
id = "scene"
name = "Scene"
[[parts]]
name = "script"
accepts = ["text/markdown"]
"#,
            r#"
id = "shot"
name = "Shot"
[[parts]]
name = "frame"
accepts = ["image/png", "image/*"]
[[parts]]
name = "clip"
accepts = ["video/mp4"]
"#,
            r#"
id = "note"
name = "Note"
[[parts]]
name = "any"
accepts = ["*/*", "text/*"]
"#,
        ];
        let kinds = kinds
            .iter()
            .map(|text| toml::from_str(text).unwrap())
            .collect();
        let (catalog, problems) = KindCatalog::with_project(kinds);
        assert_eq!(problems, vec![]);
        catalog
    }

    fn kind_ref(text: &str) -> KindRef {
        let (kind, slot) = match text.split_once('.') {
            Some((kind, slot)) => (kind, Some(slot.to_string())),
            None => (text, None),
        };
        KindRef {
            kind: crate::kind::KindId::new(kind).unwrap(),
            slot,
        }
    }

    #[test]
    fn its_needs_follow_from_the_kinds_it_consumes_and_produces() {
        let mut agent = specialist();
        agent.consumes = ["character", "scene", "note"].map(kind_ref).to_vec();
        agent.produces = ["shot.frame", "shot", "nope"].map(kind_ref).to_vec();
        // OBJ meshes are text, which every model reads; STL ones are not.
        agent.needs[0].mime = "model/stl".to_string();
        let registry = MimeRegistry::builtin();
        let listed: Vec<(String, Direction, String)> = agent
            .content_needs(&story(), &registry)
            .into_iter()
            .map(|need| (need.mime, need.direction, need.why))
            .collect();
        let row = |mime: &str, direction, why: &str| (mime.to_string(), direction, why.to_string());
        assert_eq!(
            listed,
            vec![
                row("model/stl", Direction::Read, "it reads the meshes"),
                row("image/*", Direction::Read, "it reads a character's sheet"),
                row("image/png", Direction::Write, "it makes a shot's frame"),
                row("image/*", Direction::Write, "it makes a shot's frame"),
                row("video/mp4", Direction::Write, "it makes a shot's clip"),
            ]
        );
        agent.needs.clear();
        agent.consumes.clear();
        agent.produces = vec![kind_ref("scene")];
        assert_eq!(agent.content_needs(&story(), &registry), vec![]);
        assert!(!needs_a_model("not a type", &registry));
    }

    #[test]
    fn a_declared_text_need_takes_no_model() {
        let registry = MimeRegistry::builtin();
        let need = |mime: &str, direction| ContentNeed {
            mime: mime.to_string(),
            direction,
            why: "it reads its settings".to_string(),
            purpose: None,
        };
        let mut agent = specialist();
        agent.name = "Game Coder".to_string();
        agent.consumes.clear();
        agent.produces.clear();
        agent.needs = vec![
            need("application/toml", Direction::Read),
            need("application/vnd.foo+json", Direction::Read),
            need("text/markdown", Direction::Write),
            need("*/*", Direction::Read),
        ];
        assert_eq!(agent.content_needs(&story(), &registry), vec![]);
        agent.needs.push(need("audio/wav", Direction::Read));
        assert_eq!(
            agent.content_needs(&story(), &registry),
            vec![need("audio/wav", Direction::Read)]
        );
    }

    #[test]
    fn a_slots_purpose_goes_to_the_need_that_makes_it() {
        let track = r#"
id = "track"
name = "Track"
[[parts]]
name = "clip"
accepts = ["audio/*"]
purpose = "music"
"#;
        let (catalog, problems) = KindCatalog::with_project(vec![toml::from_str(track).unwrap()]);
        assert_eq!(problems, vec![]);
        let registry = MimeRegistry::builtin();
        let purposes = |agent: &ProjectSpecialist| -> Vec<Option<String>> {
            agent
                .content_needs(&catalog, &registry)
                .into_iter()
                .map(|need| need.purpose)
                .collect()
        };
        let mut agent = specialist();
        agent.needs.clear();
        agent.produces = vec![kind_ref("track")];
        assert_eq!(purposes(&agent), [Some("music".to_string())]);
        // A reading agent's need has none: a purpose is for making.
        agent.produces.clear();
        agent.consumes = vec![kind_ref("track")];
        assert_eq!(purposes(&agent), [None]);
        // A need the agent named without one takes the slot's.
        agent.consumes.clear();
        agent.produces = vec![kind_ref("track")];
        agent.needs = vec![ContentNeed {
            mime: "audio/*".to_string(),
            direction: Direction::Write,
            why: "it makes sound".to_string(),
            purpose: None,
        }];
        assert_eq!(purposes(&agent), [Some("music".to_string())]);
        // And one that named its own keeps it.
        agent.needs[0].purpose = Some("speech".to_string());
        assert_eq!(purposes(&agent), [Some("speech".to_string())]);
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
            models_note: None,
            id: specialist.id.clone(),
            name: specialist.name.clone(),
            description: specialist.description.clone(),
            built_in: false,
            read_only: specialist.read_only,
            needs: specialist.needs.clone(),
            route: specialist.route.clone(),
            status: Some(CapabilityStatus::Unknown),
            stages: Vec::new(),
            installed: None,
            update: None,
        };
        assert_eq!(summary.clone(), summary);
        assert!(format!("{summary:?}").contains("mesh-checker"));
        assert_eq!(summary.origin(), Origin::Project);
        let built_in = AgentSummary {
            models_note: None,
            built_in: true,
            ..summary.clone()
        };
        assert_eq!(built_in.origin(), Origin::BuiltIn);
        let installed = AgentSummary {
            models_note: None,
            installed: Some(LeviathCopy {
                name: "mesh-checker".to_string(),
                digest: "d".to_string(),
                version: "1".to_string(),
                saved: false,
                preset: false,
            }),
            ..summary
        };
        assert_eq!(installed.origin(), Origin::Installed);
    }

    #[test]
    fn the_blocked_stage_is_the_worst_one() {
        let route = ModelRoute {
            provider: "acme".to_string(),
            model: "mesh-1".to_string(),
        };
        let offer = crate::capability::ProviderOffer {
            provider: crate::capability::ProviderInfo {
                id: "acme".to_string(),
                name: "Acme".to_string(),
                auth: crate::capability::ProviderAuth::ApiKey,
                configured: false,
            },
            models: Vec::new(),
            how: crate::capability::ConnectHow::SignIn {
                provider: "acme".to_string(),
            },
        };
        let stage = |name: &str, status: CapabilityStatus| StageStatus {
            stage: name.to_string(),
            needs: Vec::new(),
            status,
            stand_in_reads: Vec::new(),
        };
        let mut summary = AgentSummary {
            models_note: None,
            id: "a".to_string(),
            name: "A".to_string(),
            description: String::new(),
            built_in: false,
            read_only: true,
            needs: Vec::new(),
            route: None,
            status: None,
            stages: Vec::new(),
            installed: None,
            update: None,
        };
        assert_eq!(summary.blocked(), None);
        summary.stages = vec![stage("plan", CapabilityStatus::Available { route })];
        assert_eq!(summary.blocked(), None);
        summary
            .stages
            .push(stage("connect", CapabilityStatus::NeedsProvider { offer }));
        assert_eq!(summary.blocked().unwrap().stage, "connect");
        summary
            .stages
            .push(stage("make", CapabilityStatus::Unknown));
        summary
            .stages
            .push(stage("again", CapabilityStatus::Unknown));
        assert_eq!(summary.blocked().unwrap().stage, "make");
    }
}
