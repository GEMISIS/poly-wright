//! Panel recipes: proven, polished layouts a panel designer starts from;
//! see [`crate::recipes`].
//!
//! Each one binds the files that keep it current, so whoever changes the
//! project updates the panel by updating them. A panel's own data lives in
//! `.polywright/panels/<id>/`; prose lives in `docs/`.
//!
//! A project is any kind of work: a weekly video channel, a bakery's social
//! media, a book, or software. Every recipe fits any of them: none presumes
//! code, tests or an API. A project that needs something more particular
//! has an agent compose it from the components.

use crate::Recipe;

/// Every recipe, in the order agents see them.
pub(crate) const RECIPES: [Recipe; 10] = [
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
    },
    Recipe {
        id: "assets",
        title: "Assets",
        use_when: "the project keeps a library of files worth finding at a glance: footage, \
            images, audio, documents, designs, templates",
        guide: "Write .polywright/panels/assets/assets.json: {\"summary\": \"48 files, 6 to \
            review\", \"types\": [kinds of file], \"counts\": [files of each kind], \"images\": \
            [{\"name\", \"where\": the path of a .png, .jpg, .jpeg, .gif or .webp in the \
            project}] (the few worth previewing, at most 12; [] when there are none), \
            \"assets\": [{\"name\", \"type\", \"status\", \"where\": the path in the project, \
            \"updated\"}]}, listing the project's own files, never copies. Whoever adds, moves \
            or finishes a file updates its row.",
        example: ASSETS,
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
    Recipe {
        id: "overview",
        title: "How it fits together",
        use_when: "the project has parts, stages or tools worth seeing at a glance and how they \
            connect: a channel's shoot, edit and publish steps and the apps for each, a shop's \
            suppliers and channels, an app's pieces",
        guide: "Write docs/overview.md: a short overview, then a ```mermaid flowchart (LR for \
            stages that run in order, TD for layers) with one node per part, stage or tool, a \
            <br/> second line saying what it is or uses, and labelled edges for what passes \
            between them. Only when a part is a file or folder in the project, add a click line \
            linking it (click edit \"projects/edit/\"); never link anything else. Follow it with \
            a few lines on each part. Anyone who changes how the work fits together updates \
            this file in the same task.",
        example: OVERVIEW,
    },
    Recipe {
        id: "media-editor",
        title: "Cut",
        use_when: "the project has video files worth reviewing and trimming: footage, rough \
            cuts, clips for posts",
        guide: "Point the Video's file at the project's own video, never a copy. Write \
            .polywright/panels/media-editor/state.json: {\"time\": 0, \"in\": 0, \"out\": the \
            video's length in seconds, \"duration\": the same}; PolyWright keeps time, in and \
            out current as the user plays and trims, and writes them back, so the trim \
            survives a restart. Whoever cuts the video reads in and out from this file.",
        example: MEDIA_EDITOR,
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

/// The assets recipe's view: the library in brief, by kind, a preview of
/// its images, then every file.
const ASSETS: &str = r#"{"components": [
  {"id": "root", "component": "Column", "children": ["summary", "kinds", "previews", "library"]},
  {"id": "previews", "component": "Row", "children": {"file": ".polywright/panels/assets/assets.json", "path": "/images", "componentId": "preview"}},
  {"id": "preview", "component": "Image", "src": {"path": "where"}, "alt": {"path": "name"}, "caption": {"path": "name"}, "fit": "cover", "height": 120},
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

/// The overview recipe's view: what the parts are, and how they connect.
const OVERVIEW: &str = r#"{"components": [
  {"id": "root", "component": "Column", "children": ["kept", "doc"]},
  {"id": "kept", "component": "Badge", "text": "Kept current as the work changes", "tone": "success"},
  {"id": "doc", "component": "Markdown", "text": {"file": "docs/overview.md"}}
 ]}"#;

/// The media editor recipe's view: a video with trim handles, a scrub
/// slider, play and trim buttons, and the trim in numbers, all kept in the
/// panel's own state file.
const MEDIA_EDITOR: &str = r#"{"components": [
  {"id": "root", "component": "Column", "children": ["video", "scrub", "buttons", "numbers"]},
  {"id": "video", "component": "Video", "file": "footage/clip.mp4", "aspect": "16:9", "trim": true,
   "bind": {"time": {"file": ".polywright/panels/media-editor/state.json", "path": "/time"},
            "playing": "/playing",
            "in": {"file": ".polywright/panels/media-editor/state.json", "path": "/in"},
            "out": {"file": ".polywright/panels/media-editor/state.json", "path": "/out"}}},
  {"id": "scrub", "component": "Slider", "label": "Time", "min": 0, "step": 0.1,
   "value": {"file": ".polywright/panels/media-editor/state.json", "path": "/time"},
   "max": {"file": ".polywright/panels/media-editor/state.json", "path": "/duration"}},
  {"id": "buttons", "component": "Row", "children": ["play", "set-in", "set-out", "jump"]},
  {"id": "play", "component": "Button", "label": "Play / Pause", "primary": true, "action": {"toggle": "/playing"}},
  {"id": "set-in", "component": "Button", "label": "Set in",
   "action": {"set": {"path": {"file": ".polywright/panels/media-editor/state.json", "path": "/in"},
                      "from": {"file": ".polywright/panels/media-editor/state.json", "path": "/time"}}}},
  {"id": "set-out", "component": "Button", "label": "Set out",
   "action": {"set": {"path": {"file": ".polywright/panels/media-editor/state.json", "path": "/out"},
                      "from": {"file": ".polywright/panels/media-editor/state.json", "path": "/time"}}}},
  {"id": "jump", "component": "Button", "label": "Jump to in",
   "action": {"set": {"path": {"file": ".polywright/panels/media-editor/state.json", "path": "/time"},
                      "from": {"file": ".polywright/panels/media-editor/state.json", "path": "/in"}}}},
  {"id": "numbers", "component": "Row", "children": ["in", "out", "duration"]},
  {"id": "in", "component": "Badge", "text": {"file": ".polywright/panels/media-editor/state.json", "path": "/in"}},
  {"id": "out", "component": "Badge", "text": {"file": ".polywright/panels/media-editor/state.json", "path": "/out"}},
  {"id": "duration", "component": "Text", "variant": "caption", "text": {"file": ".polywright/panels/media-editor/state.json", "path": "/duration"}}
 ],
 "data": {"playing": false}}"#;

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
         from the components only when none does, saying why. A project can be any kind of \
         work, not only code, and every recipe fits any kind.\n",
    );
    for recipe in &RECIPES {
        brief.push_str(&format!(
            "- {} ({}): when {}. Build: {}\n",
            recipe.id, recipe.title, recipe.use_when, recipe.guide
        ));
    }
    brief
}
