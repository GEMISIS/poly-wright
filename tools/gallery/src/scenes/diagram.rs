//! Native Mermaid diagrams, as a panel shows them: an architecture across
//! subgraphs, a left-to-right flow, a source with an error, a node
//! selected with its details open, and a Markdown panel whose mermaid
//! block draws as a diagram in the real app.

use eframe::egui::{self, Margin, Ui};
use polywright_ui::diagram_preview;
use polywright_ui::theme::{Tone, space};
use polywright_ui::widgets::{Header, page_header, tag};

use super::common::{self, Startup};
use super::{Kind, Launch, Scene};
use crate::fixtures;
use crate::stage::Stage;

/// The diagram scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene {
            name: "diagram-architecture",
            kind: Kind::Ui(architecture),
        },
        Scene {
            name: "diagram-flow-lr",
            kind: Kind::Ui(flow),
        },
        Scene {
            name: "diagram-error",
            kind: Kind::Ui(error),
        },
        Scene {
            name: "diagram-selected",
            kind: Kind::Ui(selected),
        },
        Scene::app("diagram-markdown", Launch::Project, markdown),
    ]
}

/// A web app's architecture, as an agent would write it in
/// `docs/architecture.md`.
const ARCHITECTURE: &str = r#"flowchart TD
  %% How a request reaches the data, and what runs in the background.
  subgraph clients [Clients]
    web["Web app<br/>react · vite"]
    mobile["Mobile app<br/>swift · kotlin"]
  end
  subgraph edge [Edge]
    cdn["CDN<br/>cloudfront"]
    gateway["API gateway<br/>rate limits · auth"]
  end
  subgraph services [Services]
    api["API server<br/>node · express"]
    auth("Auth<br/>oauth · jwt")
    worker[["Job worker<br/>bullmq"]]
  end
  subgraph data [Data]
    db[("Postgres<br/>primary")]
    cache[("Redis<br/>cache · queue")]
    files[("Object storage<br/>s3")]
  end
  web -->|static assets| cdn
  web -->|REST| gateway
  mobile -->|REST| gateway
  cdn --> files
  gateway --> api
  gateway -.-> auth
  api --> db
  api --> cache
  api -.->|enqueue| worker
  worker --> files
  worker --> db
  click api "src/server/index.ts" "Serves the REST API: routing, validation and the business logic behind every screen."
  click worker "src/jobs/worker.ts" "Runs slow work off the request path: emails, image resizing and exports."
  click db "docs/database.md" "The system of record. Migrations live in db/migrations."
"#;

/// A release pipeline, left to right, with decisions and a loop back.
const FLOW: &str = r#"flowchart LR
  start([Push to main]) --> build["Build<br/>cargo · npm"]
  build --> test{Tests pass?}
  test -->|yes| stage[Deploy to staging]
  test -->|no| fix[Notify the author]
  stage --> check{Smoke checks}
  check -->|healthy| prod[(Production)]
  check -->|failing| rollback[[Roll back]]
  rollback --> fix
  fix -.->|new commit| start
"#;

/// A source whose third line has an unquoted parenthesis in a label.
const BROKEN: &str = r#"flowchart TD
  web[Web app] --> api[API server]
  api --> db[(Postgres (primary))]
  api --> cache[(Redis)]
"#;

/// A panel's frame around `add`: its header with the "editable diagram"
/// tag, then the diagram.
fn panel(ui: &mut Ui, title: &str, subtitle: &str, add: impl FnOnce(&mut Ui)) {
    eframe::egui::Frame::NONE
        .inner_margin(Margin::symmetric(space::S8 as i8, 0))
        .show(ui, |ui| {
            let mut actions = |ui: &mut Ui| {
                tag(ui, "editable diagram", Tone::Neutral);
            };
            page_header(
                ui,
                Header {
                    title,
                    subtitle: Some(subtitle),
                    actions: Some(&mut actions),
                    ..Default::default()
                },
            );
            ui.add_space(space::S20);
            // The panel container scrolls a panel's body, as here.
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, add);
        });
}

fn architecture(ui: &mut Ui) {
    panel(
        ui,
        "System architecture",
        "How requests travel from the clients to the data, and what runs in the background.",
        |ui| diagram_preview(ui, ARCHITECTURE, None),
    );
}

fn flow(ui: &mut Ui) {
    panel(
        ui,
        "Release pipeline",
        "What happens between a push to main and production.",
        |ui| diagram_preview(ui, FLOW, None),
    );
}

fn error(ui: &mut Ui) {
    panel(
        ui,
        "System architecture",
        "How requests travel from the clients to the data.",
        |ui| diagram_preview(ui, BROKEN, None),
    );
}

fn selected(ui: &mut Ui) {
    panel(
        ui,
        "System architecture",
        "How requests travel from the clients to the data, and what runs in the background.",
        |ui| diagram_preview(ui, ARCHITECTURE, Some("api")),
    );
}

/// The architecture document a panel binds, as an agent would write
/// `docs/architecture.md`: prose around a mermaid block.
const DOCUMENT: &str = r#"# How Northstar fits together

Northstar is a desktop app for planning with a team. Every edit lands in a **local store** first, so the app works offline, and the *sync relay* forwards changes between teammates.

```mermaid
flowchart LR
  subgraph desktop [Desktop app]
    ui["Planner UI<br/>tauri · typescript"] -->|edits| store[("Local store<br/>sqlite · crdt")]
  end
  subgraph cloud [Cloud]
    relay["Sync relay<br/>rust · websocket"]
    auth("Accounts<br/>oauth")
  end
  store <-->|changes| relay
  ui -.->|sign in| auth
  click ui "src/App.tsx" "The planning boards, the quick-add bar and settings."
  click store "src-tauri/src/store.rs" "A CRDT log in SQLite. Conflicts resolve per field, newest edit first."
  click relay "relay/src/main.rs" "Forwards changes over a WebSocket. It keeps nothing."
```

## Local store

A CRDT log in SQLite, in `src-tauri/src/store.rs`. Conflicts resolve per field, newest edit first.
"#;

/// Northstar's Architecture panel as a Markdown document with a diagram.
fn markdown(stage: &mut Stage) {
    let mut workspace = fixtures::workspace();
    let document = serde_json::json!({
        "components": [{"id": "root", "component": "Markdown", "text": DOCUMENT}],
        "data": {}
    });
    let at = workspace
        .views
        .iter()
        .position(|view| view.id == "architecture")
        .unwrap_or(0);
    workspace.views[at] = fixtures::view(
        "architecture",
        "Architecture",
        "How the desktop app, its local store and the sync relay fit together.",
        &document.to_string(),
        true,
    );
    common::answer(
        stage,
        Startup {
            workspace,
            ..Startup::default()
        },
    );
    stage.click("Close the Project Agent");
    stage.click("Architecture");
}
