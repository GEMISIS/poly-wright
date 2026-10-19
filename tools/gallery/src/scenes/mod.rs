//! Every scene, one file per area of the app, so each area's owner adds
//! scenes without touching anyone else's file:
//!
//! | File | Area | Owner |
//! |---|---|---|
//! | `start.rs` | the start page | U1 |
//! | `creator.rs` | the new project and set-up flows | U1 |
//! | `project.rs` | the project window: toolbar, nav, pages, status bar | U2 |
//! | `drawer.rs` | the Project Agent drawer | U3 |
//! | `landing.rs` | task cards once changes land, the conflict sheet, error banners | landing |
//! | `agents.rs` | the Agents page, specialist proposals, model requests | agents UI |
//! | `settings.rs` | Settings, the setup checklist | U4 |
//! | `about.rs` | About and the menus | U4 |
//! | `report.rs` | Report a problem and the crash prompt | bug reports |
//! | `onboarding.rs` | first-run setup and the start-up check | onboarding |
//! | `permissions.rs` | the permission dialog, single-line rows | permissions |
//! | `components.rs` | the widgets library on its own | foundation |
//! | `diagram.rs` | native Mermaid diagrams | diagrams |
//! | `panels.rs` | panels as files: pending tasks, broken files | panel files |
//! | `viz.rs` | a generated panel's charts, tables, documents and tabs | components |
//! | `web.rs` | a panel's web views and 3D models, as placeholders | web views |
//! | `setup.rs` | setting up in the background, progress detail, notifications | round 5 |
//! | `editor.rs` | the in-app editor: a file, its menu, a newer version, a preview | editor |
//! | `pipeline.rs` | panels arriving as they're built | panels pipeline |

mod about;
mod agents;
mod common;
mod components;
mod creator;
mod diagram;
mod drawer;
mod editor;
mod landing;
mod onboarding;
mod panels;
mod permissions;
mod pipeline;
mod project;
mod report;
mod settings;
mod setup;
mod start;
mod viz;
mod web;

use eframe::egui;

use crate::stage::Stage;

/// How a scene's window is opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Launch {
    /// On the start page, with no project.
    Start,
    /// On a project.
    Project,
    /// On a new project's Project Creator.
    Creator,
    /// On the start page, for a brand-new user: first-run setup first.
    FirstRun,
    /// On the start page, with the user's setup left for the scene to
    /// say, for the start-up check.
    Returning,
}

/// What a scene draws.
pub enum Kind {
    /// The real app, opened as `launch`, then scripted by `run`.
    App {
        /// How the window opens.
        launch: Launch,
        /// The preferences the window starts with, as eframe keeps them
        /// (RON), when not the defaults.
        prefs: Option<&'static str>,
        /// Script the fake service and the user until the app shows the
        /// state.
        run: fn(&mut Stage),
    },
    /// A bare `Ui` styled like the app, for showing widgets on their own.
    Ui(fn(&mut egui::Ui)),
}

/// A named state of the app.
pub struct Scene {
    /// The file name stem, such as `drawer-chat`.
    pub name: &'static str,
    /// What it draws.
    pub kind: Kind,
}

impl Scene {
    /// A scene of the app opened as `launch` and scripted by `run`.
    pub const fn app(name: &'static str, launch: Launch, run: fn(&mut Stage)) -> Self {
        Self {
            name,
            kind: Kind::App {
                launch,
                prefs: None,
                run,
            },
        }
    }

    /// A scene of the app opened as `launch` with the preferences `prefs`
    /// (RON, as eframe keeps them), and scripted by `run`.
    pub const fn app_with(
        name: &'static str,
        launch: Launch,
        prefs: &'static str,
        run: fn(&mut Stage),
    ) -> Self {
        Self {
            name,
            kind: Kind::App {
                launch,
                prefs: Some(prefs),
                run,
            },
        }
    }
}

/// Every scene, area by area.
pub fn all() -> Vec<Scene> {
    let mut scenes = Vec::new();
    scenes.extend(start::scenes());
    scenes.extend(creator::scenes());
    scenes.extend(project::scenes());
    scenes.extend(drawer::scenes());
    scenes.extend(landing::scenes());
    scenes.extend(agents::scenes());
    scenes.extend(settings::scenes());
    scenes.extend(about::scenes());
    scenes.extend(report::scenes());
    scenes.extend(onboarding::scenes());
    scenes.extend(permissions::scenes());
    scenes.extend(panels::scenes());
    scenes.extend(components::scenes());
    scenes.extend(diagram::scenes());
    scenes.extend(viz::scenes());
    scenes.extend(web::scenes());
    scenes.extend(setup::scenes());
    scenes.extend(editor::scenes());
    scenes.extend(pipeline::scenes());
    scenes
}
