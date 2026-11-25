//! Every scene, one file per area of the app, so each area's owner adds
//! scenes without touching anyone else's file:
//!
//! | File | Area | Owner |
//! |---|---|---|
//! | `start.rs` | the start page | U1 |
//! | `creator.rs` | how a project starts, is planned and is set up, in the chat | U1 |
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
//! | `components_paint.rs` | the components that show a file, as a kind's own panel draws them: a tile map painted and looked at, a picture edited and looked at, each not made yet | panels |
//! | `panels.rs` | whole panels: Brand Assets master-detail, sprite and level editors, check runner, Inbox, History timeline, a spec with problems, a part out of date | panels |
//! | `catalog.rs` | one scene per catalog view, with the packs it wears | panels |
//! | `states.rs` | empty, error, disabled, refused, stale and pending states | panels |
//! | `buttons.rs` | panels' buttons with their live state: Run, Regenerate, a header row, a header over tabs, a two-button build panel | panels |
//! | `kit.rs` | opening a panel scene over the seeded model | panels |
//! | `setup.rs` | setting up in the background, progress detail, notifications | round 5 |
//! | `editor.rs` | the in-app editor: a file, its menu, a newer version, a preview | editor |
//! | `task_agents.rs` | a task's Agents tree: its runs, their sub-agents, one open | agent trees |
//! | `task_agent_page.rs` | one agent open in a finished task: a failed check, files made, other JSON | agent trees |
//! | `files.rs` | the sidebar's file browser, open and filtered | file browser |
//! | `fit.rs` | panels fitting their window: media over a long form, a list with a note and busy rows, tabs over a form, a sprite editor over its fields, a panel taller than its window | panels |
//! | `media_files.rs` | pictures, sounds and videos opened from the file tree | editor |
//! | `components_code.rs` | code colored by its language, read and written; code with no language, and empty | panels |
//! | `components_diagram.rs` | a diagram written in place: its drawing, its source, a source that is no chart, nothing written; a document drawing the chart in it | panels |
//! | `components_text.rs` | the form as an arrangement tells it to draw: a choice as segments or a dropdown, boxes of text at their heights, a structured value as a tree; filled and empty | panels |
//! | `components_values.rs` | the value components: a date, a color and a web address in a form and a table; empty, wrong and read-only | panels |
//! | `fit_diagram.rs` | a diagram taking its pane's room: a wide chart in groups and a tall one, alone and beside a list | panels |
//! | `components_files.rs` | the components that show a file, each with its empty state: a CSV file as a table and as a chart, a PDF to read | components |
//! | `components_lists.rs` | the components that show many items, each with its empty state: a board, a chart | components |

mod about;
mod agent_editing;
mod agent_page;
mod agents;
mod blueprints;
mod buttons;
mod catalog;
mod common;
mod components;
mod components_code;
mod components_diagram;
mod components_paint;
mod components_text;
mod components_values;
mod components_files;
mod components_lists;
mod creator;
mod drawer;
mod editor;
mod files;
mod fit;
mod fit_diagram;
mod kit;
mod landing;
mod media_files;
mod onboarding;
mod panels;
mod permissions;
mod project;
mod proposal;
mod report;
mod saved_agents;
mod settings;
mod setup;
mod start;
mod states;
mod task_agent_page;
mod task_agents;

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
    /// The real app opened on a project, then scripted by a closure (a
    /// panel scene made from its spec).
    Script(Box<dyn Fn(&mut Stage)>),
}

/// A named state of the app.
pub struct Scene {
    /// The file name stem, such as `drawer-chat`.
    pub name: &'static str,
    /// What it draws.
    pub kind: Kind,
    /// Whether it shows a diagram's chart cut off on purpose (what a
    /// panel's look sends back to its writer): the chart's own cut is
    /// listed, and any other cut still fails it.
    pub shows_cut: bool,
}

impl Scene {
    /// A scene of the app opened on a project and scripted by `run`.
    pub fn script(name: &'static str, run: impl Fn(&mut Stage) + 'static) -> Self {
        Self {
            name,
            kind: Kind::Script(Box::new(run)),
            shows_cut: false,
        }
    }

    /// It, showing a panel that cuts something off on purpose.
    pub fn showing_cut(self) -> Self {
        Self {
            shows_cut: true,
            ..self
        }
    }

    /// A scene of the app opened as `launch` and scripted by `run`.
    pub const fn app(name: &'static str, launch: Launch, run: fn(&mut Stage)) -> Self {
        Self {
            name,
            kind: Kind::App {
                launch,
                prefs: None,
                run,
            },
            shows_cut: false,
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
            shows_cut: false,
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
    scenes.extend(saved_agents::scenes());
    scenes.extend(settings::scenes());
    scenes.extend(blueprints::scenes());
    scenes.extend(about::scenes());
    scenes.extend(report::scenes());
    scenes.extend(onboarding::scenes());
    scenes.extend(permissions::scenes());
    scenes.extend(proposal::scenes());
    scenes.extend(panels::scenes());
    scenes.extend(components::scenes());
    scenes.extend(components_paint::scenes());
    scenes.extend(setup::scenes());
    scenes.extend(editor::scenes());
    scenes.extend(task_agents::scenes());
    scenes.extend(task_agent_page::scenes());
    scenes.extend(files::scenes());
    scenes.extend(media_files::scenes());
    scenes.extend(catalog::scenes());
    scenes.extend(states::scenes());
    scenes.extend(buttons::scenes());
    scenes.extend(fit::scenes());
    scenes.extend(fit_diagram::scenes());
    scenes.extend(components_values::scenes());
    scenes.extend(components_text::scenes());
    scenes.extend(components_code::scenes());
    scenes.extend(components_diagram::scenes());
    scenes.extend(components_lists::scenes());
    scenes.extend(components_files::scenes());
    scenes
}
