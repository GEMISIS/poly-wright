//! Panel recipes: proven, polished layouts a panel designer starts from;
//! see [`crate::recipes`].
//!
//! Each one binds the files that keep it current, so whoever changes the
//! project updates the panel by updating them. A panel's own data lives in
//! `.polywright/panels/<id>/`; prose lives in `docs/`.

use crate::Recipe;

/// Every recipe, in the order agents see them.
pub(crate) const RECIPES: [Recipe; 7] = [
    Recipe {
        id: "architecture",
        title: "Architecture",
        use_when: "the project has parts worth seeing at a glance: apps, services, stores, \
            and how they talk",
        guide: "Write docs/architecture.md: a short overview, then a ```mermaid flowchart (LR \
            for a pipeline, TD for layers) with one node per part, a <br/> second line naming \
            its technology, labelled edges for how parts talk, and a click line per node \
            linking the file or folder that implements it. Follow it with a few lines on each \
            part. Anyone who changes the design updates this file in the same task.",
        example: ARCHITECTURE,
    },
    Recipe {
        id: "roadmap",
        title: "Roadmap",
        use_when: "the project has milestones or goals to track toward a release",
        guide: "Write .polywright/panels/roadmap/roadmap.json: {\"status\": \"On track\", \
            \"release\": \"0.4\", \"progress\": 0.4 (from 0 to 1), \"milestones\": [{\"title\", \
            \"due\", \"status\", \"progress\": \"40%\"}]}. Keep milestones in the order they \
            ship; update progress and status as tasks land.",
        example: ROADMAP,
    },
    Recipe {
        id: "test-health",
        title: "Test health",
        use_when: "the project has a test suite worth watching over time",
        guide: "Write .polywright/panels/test-health/data.json: {\"summary\": \"212 of 220 \
            passing\", \"runs\": [run labels, oldest first], \"pass_rate\": [percent per run], \
            \"failing\": [{\"test\", \"since\", \"why\"}]}. Append a run after each test run and \
            keep the last 20.",
        example: TEST_HEALTH,
    },
    Recipe {
        id: "api-surface",
        title: "API surface",
        use_when: "the project exposes endpoints, commands or a public library API",
        guide: "Write .polywright/panels/api-surface/api.json: {\"endpoints\": [{\"method\", \
            \"path\", \"summary\", \"auth\"}]}, one row per endpoint or command, in the order a \
            reader would learn them. Whoever adds or changes one updates this file.",
        example: API_SURFACE,
    },
    Recipe {
        id: "dependencies",
        title: "Dependencies",
        use_when: "the project has internal modules or packages whose dependencies matter",
        guide: "Write .polywright/panels/dependencies/graph.mmd: a mermaid flowchart TD with one \
            node per module and an edge from each module to what it uses, external packages \
            as A[(name)]; and .polywright/panels/dependencies/packages.json: {\"packages\": \
            [{\"name\", \"version\", \"why\"}]}.",
        example: DEPENDENCIES,
    },
    Recipe {
        id: "decisions",
        title: "Decisions",
        use_when: "the project has made choices a newcomer should know: stack, data, hosting",
        guide: "Write .polywright/panels/decisions/decisions.json: {\"decisions\": [{\"date\", \
            \"decision\", \"why\", \"status\"}]}, newest first, and docs/decisions.md with the \
            longer reasoning, one section per decision.",
        example: DECISIONS,
    },
    Recipe {
        id: "model-viewer",
        title: "Model",
        use_when: "the project has 3D model files (.glb, .gltf, .obj, .stl) worth looking at",
        guide: "Point the Model3D's file at the project's own model, never a copy, and name its \
            parts in details (mesh name -> text and the file that defines it). Write \
            .polywright/panels/model-viewer/notes.md: what the model is, then a short section \
            per part.",
        example: MODEL_VIEWER,
    },
];

/// The architecture recipe's view.
const ARCHITECTURE: &str = r#"{"components": [
  {"id": "root", "component": "Column", "children": ["kept", "doc"]},
  {"id": "kept", "component": "Badge", "text": "Kept current with the code", "tone": "success"},
  {"id": "doc", "component": "Markdown", "text": {"file": "docs/architecture.md"}}
 ]}"#;

/// The roadmap recipe's view.
const ROADMAP: &str = r#"{"components": [
  {"id": "root", "component": "Column", "children": ["status", "overall", "milestones-title", "milestones"]},
  {"id": "status", "component": "Row", "children": ["state", "release"]},
  {"id": "state", "component": "Badge", "text": {"file": ".polywright/panels/roadmap/roadmap.json", "path": "/status"}},
  {"id": "release", "component": "Badge", "text": {"file": ".polywright/panels/roadmap/roadmap.json", "path": "/release"}, "tone": "accent"},
  {"id": "overall", "component": "Progress", "label": "Toward the release",
   "value": {"file": ".polywright/panels/roadmap/roadmap.json", "path": "/progress"}},
  {"id": "milestones-title", "component": "Text", "text": "Milestones", "variant": "h2"},
  {"id": "milestones", "component": "Table",
   "columns": [{"key": "title", "label": "Milestone"}, {"key": "due", "label": "Due"}, {"key": "status", "label": "Status"}, {"key": "progress", "label": "Done"}],
   "rows": {"file": ".polywright/panels/roadmap/roadmap.json", "path": "/milestones"}}
 ]}"#;

/// The test-health recipe's view.
const TEST_HEALTH: &str = r#"{"components": [
  {"id": "root", "component": "Column", "children": ["summary", "trend-card", "failing-title", "failing"]},
  {"id": "summary", "component": "Badge", "text": {"file": ".polywright/panels/test-health/data.json", "path": "/summary"}},
  {"id": "trend-card", "component": "Card", "child": "trend-col"},
  {"id": "trend-col", "component": "Column", "children": ["trend-title", "trend"]},
  {"id": "trend-title", "component": "Text", "text": "Pass rate by run", "variant": "h2"},
  {"id": "trend", "component": "Chart", "kind": "line",
   "labels": {"file": ".polywright/panels/test-health/data.json", "path": "/runs"},
   "series": [{"name": "Pass rate (%)", "values": {"file": ".polywright/panels/test-health/data.json", "path": "/pass_rate"}}]},
  {"id": "failing-title", "component": "Text", "text": "Failing tests", "variant": "h2"},
  {"id": "failing", "component": "Table",
   "columns": [{"key": "test", "label": "Test"}, {"key": "since", "label": "Failing since"}, {"key": "why", "label": "Why"}],
   "rows": {"file": ".polywright/panels/test-health/data.json", "path": "/failing"}}
 ]}"#;

/// The api-surface recipe's view.
const API_SURFACE: &str = r#"{"components": [
  {"id": "root", "component": "Column", "children": ["intro", "endpoints"]},
  {"id": "intro", "component": "Text", "text": "Every endpoint the project serves, in the order to learn them.", "variant": "caption"},
  {"id": "endpoints", "component": "Table",
   "columns": [{"key": "method", "label": "Method"}, {"key": "path", "label": "Path"}, {"key": "summary", "label": "What it does"}, {"key": "auth", "label": "Auth"}],
   "rows": {"file": ".polywright/panels/api-surface/api.json", "path": "/endpoints"}}
 ]}"#;

/// The dependencies recipe's view.
const DEPENDENCIES: &str = r#"{"components": [
  {"id": "root", "component": "Column", "children": ["graph", "packages-title", "packages"]},
  {"id": "graph", "component": "Diagram", "source": {"file": ".polywright/panels/dependencies/graph.mmd"}},
  {"id": "packages-title", "component": "Text", "text": "Packages", "variant": "h2"},
  {"id": "packages", "component": "Table",
   "columns": [{"key": "name", "label": "Package"}, {"key": "version", "label": "Version"}, {"key": "why", "label": "Why it is here"}],
   "rows": {"file": ".polywright/panels/dependencies/packages.json", "path": "/packages"}}
 ]}"#;

/// The decisions recipe's view.
const DECISIONS: &str = r#"{"components": [
  {"id": "root", "component": "Tabs", "tabs": [
    {"label": "Decisions", "child": "list"},
    {"label": "Reasoning", "child": "doc"}
  ]},
  {"id": "list", "component": "Table",
   "columns": [{"key": "date", "label": "Date"}, {"key": "decision", "label": "Decision"}, {"key": "why", "label": "Why"}, {"key": "status", "label": "Status"}],
   "rows": {"file": ".polywright/panels/decisions/decisions.json", "path": "/decisions"}},
  {"id": "doc", "component": "Markdown", "text": {"file": "docs/decisions.md"}}
 ]}"#;

/// The model-viewer recipe's view: the model, drawn by PolyWright's own 3D
/// viewer, above notes on its parts.
const MODEL_VIEWER: &str = r#"{"components": [
  {"id": "root", "component": "Column", "children": ["model", "notes"]},
  {"id": "model", "component": "Model3D", "file": "models/model.glb", "aspect": "16:9",
   "details": {"base": {"text": "The base", "file": "cad/base.step"}}},
  {"id": "notes", "component": "Markdown", "text": {"file": ".polywright/panels/model-viewer/notes.md"}}
 ]}"#;

/// The recipes as a compact list for an agent; see [`crate::recipe_brief`].
pub(crate) fn brief() -> String {
    let mut brief = String::from(
        "Panel recipes: start from the one that fits, and compose freely only when none \
         does, saying why.\n",
    );
    for recipe in &RECIPES {
        brief.push_str(&format!(
            "- {} ({}): when {}. Build: {}\n",
            recipe.id, recipe.title, recipe.use_when, recipe.guide
        ));
    }
    brief
}
