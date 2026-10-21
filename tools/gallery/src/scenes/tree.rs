//! pipeui's `tree` element as a panel shows it: a web app's files under
//! the project's name, its top-level folders open.

use eframe::egui::{self, Margin, Ui};
use polywright_ui::element_preview;
use polywright_ui::theme::{Tone, space};
use polywright_ui::widgets::{Header, page_header, tag};
use serde_json::json;

use super::{Kind, Scene};

/// The tree scenes.
pub fn scenes() -> Vec<Scene> {
    vec![Scene {
        name: "tree-files",
        kind: Kind::Ui(files),
    }]
}

/// A web app's files, as a files source lists them.
const FILES: &[&str] = &[
    ".gitignore",
    "Dockerfile",
    "README.md",
    "package.json",
    "tsconfig.json",
    "docs/architecture.mmd",
    "docs/setup.md",
    "public/favicon.ico",
    "public/logo.svg",
    "src/main.tsx",
    "src/App.tsx",
    "src/styles.css",
    "src/api/client.ts",
    "src/api/types.ts",
    "src/components/Button.tsx",
    "src/components/Card.tsx",
    "src/components/Header.tsx",
    "src/pages/Home.tsx",
    "src/pages/Settings.tsx",
    "tests/app.test.tsx",
];

fn files(ui: &mut Ui) {
    let files: Vec<serde_json::Value> = FILES.iter().map(|path| json!({"path": path})).collect();
    let tree = json!({
        "kind": "tree", "root": "northstar-web", "expand": 2, "height": 560,
        "source": {"files": files}
    });
    eframe::egui::Frame::NONE
        .inner_margin(Margin::symmetric(space::S8 as i8, 0))
        .show(ui, |ui| {
            let mut actions = |ui: &mut Ui| {
                tag(ui, "tree", Tone::Neutral);
            };
            page_header(
                ui,
                Header {
                    title: "Files",
                    subtitle: Some("The project's files, kept current. Double-click one to open it."),
                    actions: Some(&mut actions),
                    ..Default::default()
                },
            );
            ui.add_space(space::S20);
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| element_preview(ui, &tree));
        });
}
