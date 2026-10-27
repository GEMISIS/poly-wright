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
//! | `agent_editing.rs` | changing an agent: fields, models picked from those that fit, a refused change, versions | agent editing |
//! | `agent_page.rs` | an agent's own page: overview, flow, a stage, runs; built in, loading, missing | agent pages |
//! | `agents.rs` | the Agents page, specialist proposals, model requests | agents UI |
//! | `settings.rs` | Settings, the setup checklist | U4 |
//! | `about.rs` | About and the menus | U4 |
//! | `report.rs` | Report a problem and the crash prompt | bug reports |
//! | `onboarding.rs` | first-run setup and the start-up check | onboarding |
//! | `permissions.rs` | the permission dialog, single-line rows | permissions |
//! | `components.rs` | the widgets library on its own | foundation |
//! | `graph.rs` | Mermaid flowcharts drawn as graphs | graphs |
//! | `panels.rs` | panels as files: pending tasks, broken files | panel files |
//! | `setup.rs` | setting up in the background, progress detail, notifications | round 5 |
//! | `editor.rs` | the in-app editor: a file, its menu, a newer version, a preview | editor |
//! | `pipeline.rs` | panels arriving as they're built | panels pipeline |
//! | `tree.rs` | project files drawn by the tree element | trees |
//! | `live_view.rs` | a live view's frame, one waiting to connect, and a fake app's real frame | live views |
//! | `narrow.rs` | a panel built to run off the side, kept to a narrow width | panel bounds |
//! | `task_agents.rs` | a task's Agents tree: its runs, their sub-agents, one open | agent trees |
//! | `files.rs` | the sidebar's file browser, open and filtered | file browser |
//! | `editors.rs` | pipeui's editor recipes: a sprite, a level, a cut | editing primitives |
//! | `animation.rs` | the animation editor: a slime's states, and a blank one | animations |
//! | `item_editors.rs` | the item editors: an item's sprite, map and cut, with items and without | item editors |
//! | `levels.rs` | a levels panel: cards in a split, a tool row, a map, empty and open | panel layout |

mod about;
mod agent_editing;
mod agent_page;
mod agents;
mod animation;
mod common;
mod components;
mod creator;
mod drawer;
mod editor;
mod editors;
mod files;
mod graph;
mod item_editors;
mod levels;
mod landing;
mod live_view;
mod narrow;
mod onboarding;
mod panels;
mod permissions;
mod pipeline;
mod project;
mod report;
mod settings;
mod setup;
mod start;
mod task_agents;
mod tree;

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
    scenes.extend(agent_page::scenes());
    scenes.extend(agent_editing::scenes());
    scenes.extend(settings::scenes());
    scenes.extend(about::scenes());
    scenes.extend(report::scenes());
    scenes.extend(onboarding::scenes());
    scenes.extend(permissions::scenes());
    scenes.extend(panels::scenes());
    scenes.extend(components::scenes());
    scenes.extend(graph::scenes());
    scenes.extend(setup::scenes());
    scenes.extend(editor::scenes());
    scenes.extend(pipeline::scenes());
    scenes.extend(tree::scenes());
    scenes.extend(live_view::scenes());
    scenes.extend(narrow::scenes());
    scenes.extend(task_agents::scenes());
    scenes.extend(files::scenes());
    scenes.extend(editors::scenes());
    scenes.extend(animation::scenes());
    scenes.extend(item_editors::scenes());
    scenes.extend(levels::scenes());
    scenes
}
