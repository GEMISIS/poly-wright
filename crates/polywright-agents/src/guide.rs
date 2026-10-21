//! The panel format, as every panel author is told it: the pipeui catalog's
//! guide (PolyWright's catalog: the baseline, opening PolyWright's files,
//! panels, tasks, pages and settings), then what PolyWright adds: where panels and their assets are kept, how commands
//! are approved, that controls never route through chat, when a live app
//! view fits and what its client costs, the web surfaces' guide, and the
//! recipes to start from.

use polywright_core::pipe_catalog;

/// What PolyWright adds after the catalog's guide.
const APPENDIX: &str = r#"# Panels in PolyWright

## Where a panel is kept
- A committed panel is `.polywright/panels/<id>.json`, kept with the project; a local one is `.polywright/local/panels/<id>.json`, on this machine only. The id names the file: 1-64 lowercase letters, digits and dashes.
- Its assets live in its own folder beside the file, `.polywright/panels/<id>/` (or `.polywright/local/panels/<id>/`): JS transforms in `transforms/`, web pages and their scripts and styles in `web/`, JSON Schemas in `schemas/`. A document names them relative to that folder, such as `transforms/summarize.js`.
- Never write under `.polywright/pipeui/` or `.polywright/local/`: that is the panels' stored state, which PolyWright keeps.

## How commands are approved
A command's `category` decides, under the user's autonomy:
- testing, build, code and lint are two-way doors. Under Autonomous they run silently. Under Balanced and Guide me every run asks first, and the user may choose "Always allow in this panel"; any edit to the command asks again.
- external, spending and destructive are one-way doors: every run always asks, whatever the autonomy, and can never be always allowed. Deploying, publishing, pushing or sending anything off the machine is external; spending money is spending; deleting or overwriting work is destructive.
Declare each command's real category: never a milder one to skip a question.

## Controls do real work
Buttons and other controls run declared commands or transforms, or write declared files and state, through pipes. Never route an action through chat: the `agent` sink is the one explicit exception, for a message the user means to send to the Project Agent.

## Live app views
- Choose an app_view only when all three hold: the project builds a runnable app that renders itself, and its files show it (a game engine such as Bevy, Godot, Unity or Unreal; a GPU or immediate-mode canvas such as wgpu, winit, SDL, raylib, OpenGL, Metal or Vulkan; a native UI toolkit such as Qt Quick, egui, Slint or GTK); the user wants to see or drive it live (a game preview, a level or scene editor, a simulation or 3D viewport, a shader playground, a live render of a UI being designed); and the picture changes all the time or answers input, so a still image would not do.
- Otherwise: image for a picture or rendered file that changes now and then, model3d for a model file, video for a clip, table, chart, graph, tree or log for data, a webview with serve for a web app or web game, and the app-mock recipe for a picture of an app's UI that need not run. A project with no such app, or whose user declined the client, gets no live view.
- The app needs a client: a little code in its own language, written from PolyWright's app view protocol, that does nothing unless `PIPEUI_VIEW` is set, so normal runs are unchanged. PolyWright ships no library, plugin or adapter for it. Adding it changes the user's project: you may propose a live view, but ask the user before the client is added, every time. A panel author never writes it: a coder task does, and checks it with `polywright surface-test`.
- Start from the game-preview recipe (Run and Stop, the view and a log) or level-editor (the app's data ports wired to a tree and a form). The command that runs the app is category build, with on_busy restart.

## Opening things
An `open` sink takes the user to what a panel shows: a file at a line, another panel, a task in the drawer, a History entry, a decision, the Agents page, a Settings section or the project's start page (the open targets above). Pipe a markdown `link`, a table's `select`, a graph's or a tree's `open` or a button's `click` (through a transform that builds the request) to it. It opens only when the user clicked, and never asks for approval.
"#;

/// The panel format and PolyWright's rules for it, for every agent that
/// writes panels.
pub(crate) fn panel_guide() -> String {
    format!(
        "{}\n\n{APPENDIX}\n{}\n\n# Recipes\nComplete, checked panels to start from and adapt:\n{}",
        pipe_catalog::catalog().guide().trim_end(),
        pipeui_web::WEBVIEW_GUIDE.trim_end(),
        pipeui_core::recipes::recipe_brief().trim_end(),
    )
}
