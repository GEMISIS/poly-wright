//! Mermaid flowcharts drawn by pipeui's `graph` element, as a panel shows
//! them: an architecture across groups, a left-to-right flow, and a source
//! with an error.

use eframe::egui::{self, Margin, Ui};
use polywright_ui::graph_preview;
use polywright_ui::theme::{Tone, space};
use polywright_ui::widgets::{Header, page_header, tag};

use super::{Kind, Scene};

/// The graph scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene {
            name: "graph-architecture",
            kind: Kind::Ui(architecture),
        },
        Scene {
            name: "graph-flow-lr",
            kind: Kind::Ui(flow),
        },
        Scene {
            name: "graph-error",
            kind: Kind::Ui(error),
        },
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

/// A panel's frame around `add`: its header with the "graph" tag, then the
/// graph.
fn panel(ui: &mut Ui, title: &str, subtitle: &str, add: impl FnOnce(&mut Ui)) {
    eframe::egui::Frame::NONE
        .inner_margin(Margin::symmetric(space::S8 as i8, 0))
        .show(ui, |ui| {
            let mut actions = |ui: &mut Ui| {
                tag(ui, "graph", Tone::Neutral);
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
        |ui| graph_preview(ui, ARCHITECTURE),
    );
}

fn flow(ui: &mut Ui) {
    panel(
        ui,
        "Release pipeline",
        "What happens between a push to main and production.",
        |ui| graph_preview(ui, FLOW),
    );
}

fn error(ui: &mut Ui) {
    panel(
        ui,
        "System architecture",
        "How requests travel from the clients to the data.",
        |ui| graph_preview(ui, BROKEN),
    );
}
