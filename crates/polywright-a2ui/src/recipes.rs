//! Panel recipes: proven, polished layouts a panel designer starts from;
//! see [`crate::recipes`].
//!
//! Each one binds the files that keep it current, so whoever changes the
//! project updates the panel by updating them. A panel's own data lives in
//! `.polywright/panels/<id>/`; prose lives in `docs/`.
//!
//! A project is any kind of work: a weekly video channel, a bakery's social
//! media, a book, or software. The workflow recipes come first and fit any
//! of them; the ones marked [`Recipe::software`] fit only a project that is
//! software.

use crate::Recipe;

/// Every recipe, in the order agents see them: the ones for any project,
/// then the ones for software.
pub(crate) const RECIPES: [Recipe; 12] = [
    Recipe {
        id: "pipeline",
        title: "Pipeline",
        use_when: "the work moves items through stages: episodes from footage to published, \
            posts from draft to posted, chapters from outline to edited, features from idea to \
            shipped",
        guide: "Write .polywright/panels/pipeline/items.json: {\"summary\": \"2 due this week\", \
            \"progress\": share of items finished (0 to 1), \"stages\": [the project's own stage \
            names, in order], \"counts\": [items in each stage], \"items\": [{\"title\", \
            \"stage\", \"owner\", \"due\", \"next\"}]}. Whoever moves an item on updates its \
            stage, the counts and the progress.",
        example: PIPELINE,
        software: false,
    },
    Recipe {
        id: "calendar",
        title: "Calendar",
        use_when: "the work is scheduled by date: uploads, posts, launches, shoots, deadlines",
        guide: "Write .polywright/panels/calendar/schedule.json: {\"next\": \"Episode 12 \
            publishes Fri Oct 24\", \"upcoming\": [{\"date\", \"time\", \"title\", \"where\", \
            \"status\"}], \"done\": [the same, most recent first]}, upcoming in date order, with \
            dates the user reads easily (\"Fri Oct 24\"). Move an item to done once it happens.",
        example: CALENDAR,
        software: false,
    },
    Recipe {
        id: "assets",
        title: "Assets",
        use_when: "the project keeps a library of files worth finding at a glance: footage, \
            images, audio, documents, designs, templates",
        guide: "Write .polywright/panels/assets/assets.json: {\"summary\": \"48 files, 6 to \
            review\", \"types\": [kinds of file], \"counts\": [files of each kind], \"assets\": \
            [{\"name\", \"type\", \"status\", \"where\": the path in the project, \"updated\"}]}, \
            listing the project's own files, never copies. Whoever adds, moves or finishes a \
            file updates its row.",
        example: ASSETS,
        software: false,
    },
    Recipe {
        id: "checklist",
        title: "Checklist",
        use_when: "the work repeats a set of steps worth ticking off: a publishing routine, a \
            launch, a release, an onboarding",
        guide: "Write .polywright/panels/checklist/checklist.json: {\"summary\": \"3 of 6 \
            done\", \"progress\": share done (0 to 1), \"items\": [{\"step\", \"done\": \"Yes\" \
            or \"Not yet\", \"who\", \"notes\"}]}, in the order the steps happen. Whoever does a \
            step marks it done and updates the summary and progress.",
        example: CHECKLIST,
        software: false,
    },
    Recipe {
        id: "metrics",
        title: "Metrics",
        use_when: "the project has numbers worth watching over time: views, followers, sales, \
            sign-ups, word counts",
        guide: "Write .polywright/panels/metrics/metrics.json: {\"summary\": \"Views up 12% this \
            week\", \"periods\": [period labels, oldest first], one array of numbers per metric, \
            one value per period (\"views\": [...], \"subscribers\": [...]), \"latest\": \
            [{\"metric\", \"value\", \"change\"}]}. In the view, name each metric's series (at \
            most 8). Append a period whenever the numbers come in, and keep the last 12.",
        example: METRICS,
        software: false,
    },
    Recipe {
        id: "roadmap",
        title: "Roadmap",
        use_when: "the project has milestones or goals to track toward a release or launch",
        guide: "Write .polywright/panels/roadmap/roadmap.json: {\"status\": \"On track\", \
            \"release\": \"0.4\", \"progress\": 0.4 (from 0 to 1), \"milestones\": [{\"title\", \
            \"due\", \"status\", \"progress\": \"40%\"}]}. Keep milestones in the order they \
            ship; update progress and status as tasks land.",
        example: ROADMAP,
        software: false,
    },
    Recipe {
        id: "decisions",
        title: "Decisions",
        use_when: "the project has made choices a newcomer should know: its tools, formats, \
            approach or style",
        guide: "Write .polywright/panels/decisions/decisions.json: {\"decisions\": [{\"date\", \
            \"decision\", \"why\", \"status\"}]}, newest first, and docs/decisions.md with the \
            longer reasoning, one section per decision.",
        example: DECISIONS,
        software: false,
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
        software: false,
    },
    Recipe {
        id: "architecture",
        title: "Architecture",
        use_when: "the project is software with parts worth seeing at a glance: apps, services, \
            stores, and how they talk",
        guide: "Write docs/architecture.md: a short overview, then a ```mermaid flowchart (LR \
            for a pipeline, TD for layers) with one node per part, a <br/> second line naming \
            its technology, labelled edges for how parts talk, and a click line per node \
            linking the file or folder that implements it. Follow it with a few lines on each \
            part. Anyone who changes the design updates this file in the same task.",
        example: ARCHITECTURE,
        software: true,
    },
    Recipe {
        id: "test-health",
        title: "Test health",
        use_when: "the project is software with a test suite worth watching over time",
        guide: "Write .polywright/panels/test-health/data.json: {\"summary\": \"212 of 220 \
            passing\", \"runs\": [run labels, oldest first], \"pass_rate\": [percent per run], \
            \"failing\": [{\"test\", \"since\", \"why\"}]}. Append a run after each test run and \
            keep the last 20.",
        example: TEST_HEALTH,
        software: true,
    },
    Recipe {
        id: "api-surface",
        title: "API surface",
        use_when: "the project is software that exposes endpoints, commands or a public library \
            API",
        guide: "Write .polywright/panels/api-surface/api.json: {\"endpoints\": [{\"method\", \
            \"path\", \"summary\", \"auth\"}]}, one row per endpoint or command, in the order a \
            reader would learn them. Whoever adds or changes one updates this file.",
        example: API_SURFACE,
        software: true,
    },
    Recipe {
        id: "dependencies",
        title: "Dependencies",
        use_when: "the project is software with internal modules or packages whose dependencies \
            matter",
        guide: "Write .polywright/panels/dependencies/graph.mmd: a mermaid flowchart TD with one \
            node per module and an edge from each module to what it uses, external packages \
            as A[(name)]; and .polywright/panels/dependencies/packages.json: {\"packages\": \
            [{\"name\", \"version\", \"why\"}]}.",
        example: DEPENDENCIES,
        software: true,
    },
];

/// The pipeline recipe's view: how far along the work is, where its items
/// stand by stage, and every item.
const PIPELINE: &str = r#"{"components": [
  {"id": "root", "component": "Column", "children": ["summary", "overall", "stages-card", "items-title", "items"]},
  {"id": "summary", "component": "Badge", "text": {"file": ".polywright/panels/pipeline/items.json", "path": "/summary"}, "tone": "accent"},
  {"id": "overall", "component": "Progress", "label": "Finished",
   "value": {"file": ".polywright/panels/pipeline/items.json", "path": "/progress"}},
  {"id": "stages-card", "component": "Card", "child": "stages-col"},
  {"id": "stages-col", "component": "Column", "children": ["stages-title", "stages"]},
  {"id": "stages-title", "component": "Text", "text": "Items by stage", "variant": "h2"},
  {"id": "stages", "component": "Chart", "kind": "bar",
   "labels": {"file": ".polywright/panels/pipeline/items.json", "path": "/stages"},
   "series": [{"name": "Items", "values": {"file": ".polywright/panels/pipeline/items.json", "path": "/counts"}}]},
  {"id": "items-title", "component": "Text", "text": "Work items", "variant": "h2"},
  {"id": "items", "component": "Table",
   "columns": [{"key": "title", "label": "Item"}, {"key": "stage", "label": "Stage"}, {"key": "owner", "label": "Owner"}, {"key": "due", "label": "Due"}, {"key": "next", "label": "Next step"}],
   "rows": {"file": ".polywright/panels/pipeline/items.json", "path": "/items"}}
 ]}"#;

/// The calendar recipe's view: what comes next, then what is scheduled and
/// what has happened.
const CALENDAR: &str = r#"{"components": [
  {"id": "root", "component": "Column", "children": ["next", "when"]},
  {"id": "next", "component": "Badge", "text": {"file": ".polywright/panels/calendar/schedule.json", "path": "/next"}, "tone": "accent"},
  {"id": "when", "component": "Tabs", "tabs": [
    {"label": "Coming up", "child": "upcoming"},
    {"label": "Done", "child": "done"}
  ]},
  {"id": "upcoming", "component": "Table",
   "columns": [{"key": "date", "label": "Date"}, {"key": "time", "label": "Time"}, {"key": "title", "label": "What"}, {"key": "where", "label": "Where"}, {"key": "status", "label": "Status"}],
   "rows": {"file": ".polywright/panels/calendar/schedule.json", "path": "/upcoming"}},
  {"id": "done", "component": "Table",
   "columns": [{"key": "date", "label": "Date"}, {"key": "title", "label": "What"}, {"key": "where", "label": "Where"}, {"key": "status", "label": "Status"}],
   "rows": {"file": ".polywright/panels/calendar/schedule.json", "path": "/done"}}
 ]}"#;

/// The assets recipe's view: the library in brief, by kind, then every
/// file.
const ASSETS: &str = r#"{"components": [
  {"id": "root", "component": "Column", "children": ["summary", "kinds", "library"]},
  {"id": "summary", "component": "Badge", "text": {"file": ".polywright/panels/assets/assets.json", "path": "/summary"}},
  {"id": "kinds", "component": "Chart", "kind": "bar",
   "labels": {"file": ".polywright/panels/assets/assets.json", "path": "/types"},
   "series": [{"name": "Files", "values": {"file": ".polywright/panels/assets/assets.json", "path": "/counts"}}]},
  {"id": "library", "component": "Table",
   "columns": [{"key": "name", "label": "File"}, {"key": "type", "label": "Kind"}, {"key": "status", "label": "Status"}, {"key": "where", "label": "Where"}, {"key": "updated", "label": "Updated"}],
   "rows": {"file": ".polywright/panels/assets/assets.json", "path": "/assets"}}
 ]}"#;

/// The checklist recipe's view: how far along, then each step.
const CHECKLIST: &str = r#"{"components": [
  {"id": "root", "component": "Column", "children": ["summary", "progress", "steps"]},
  {"id": "summary", "component": "Badge", "text": {"file": ".polywright/panels/checklist/checklist.json", "path": "/summary"}, "tone": "success"},
  {"id": "progress", "component": "Progress", "label": "Done",
   "value": {"file": ".polywright/panels/checklist/checklist.json", "path": "/progress"}},
  {"id": "steps", "component": "Table",
   "columns": [{"key": "step", "label": "Step"}, {"key": "done", "label": "Done"}, {"key": "who", "label": "Who"}, {"key": "notes", "label": "Notes"}],
   "rows": {"file": ".polywright/panels/checklist/checklist.json", "path": "/items"}}
 ]}"#;

/// The metrics recipe's view: the trend, then the latest numbers.
const METRICS: &str = r#"{"components": [
  {"id": "root", "component": "Column", "children": ["summary", "trend-card", "latest-title", "latest"]},
  {"id": "summary", "component": "Badge", "text": {"file": ".polywright/panels/metrics/metrics.json", "path": "/summary"}, "tone": "accent"},
  {"id": "trend-card", "component": "Card", "child": "trend-col"},
  {"id": "trend-col", "component": "Column", "children": ["trend-title", "trend"]},
  {"id": "trend-title", "component": "Text", "text": "Over time", "variant": "h2"},
  {"id": "trend", "component": "Chart", "kind": "line",
   "labels": {"file": ".polywright/panels/metrics/metrics.json", "path": "/periods"},
   "series": [
     {"name": "Views", "values": {"file": ".polywright/panels/metrics/metrics.json", "path": "/views"}},
     {"name": "Subscribers", "values": {"file": ".polywright/panels/metrics/metrics.json", "path": "/subscribers"}}
   ]},
  {"id": "latest-title", "component": "Text", "text": "Latest", "variant": "h2"},
  {"id": "latest", "component": "Table",
   "columns": [{"key": "metric", "label": "Metric"}, {"key": "value", "label": "Now"}, {"key": "change", "label": "Change"}],
   "rows": {"file": ".polywright/panels/metrics/metrics.json", "path": "/latest"}}
 ]}"#;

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
        "Panel recipes: start from the one that fits what this project is, and compose freely \
         only when none does, saying why. A project can be any kind of work, not only code. \
         Recipes marked \"software only\" fit only a project that is software; never use them \
         for any other kind.\n",
    );
    for recipe in &RECIPES {
        let only = match recipe.software {
            true => ", software only",
            false => "",
        };
        brief.push_str(&format!(
            "- {} ({}{only}): when {}. Build: {}\n",
            recipe.id, recipe.title, recipe.use_when, recipe.guide
        ));
    }
    brief
}
