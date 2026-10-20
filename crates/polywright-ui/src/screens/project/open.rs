//! What a panel's `open` sink asked for, opened in the project window: a
//! file in the editor (at a line and column), another panel, a task in the
//! drawer, the History, Decisions, Agents or start page, or Settings.
//!
//! The worker's driver reports each request ([`crate::model::pipe::Pipes`]
//! queues them); the window opens them after the frame is drawn. A graph
//! in a Markdown file's preview opens the same way. A task, panel or
//! decision that isn't there gets a quiet toast instead; a file that is gone
//! is the editor's to say, once the worker refuses to read it.

use eframe::egui::Context;
use pipeui_core::open::{FILE, OpenRequest};
use polywright_core::pipe_catalog::{AGENTS, DECISION, HISTORY, PANEL, SETTINGS, START, TASK};
use polywright_core::{DecisionId, TaskId, project_file};

use super::Ctx;
use crate::model::alerts::Alert;
use crate::screens::settings::SettingsSection;
use crate::views::{DrawerTab, Page, editor};

/// What the toast says about something that isn't there.
pub(crate) fn missing(what: &str, id: &str) -> String {
    format!("There's no {what} \u{201c}{id}\u{201d} to open.")
}

/// Open everything panels asked to since the last frame.
pub(crate) fn opens(egui: &Context, ctx: &mut Ctx<'_>) {
    for (_, asked) in ctx.model.pipes.take_opens() {
        request(egui, ctx, &asked);
    }
}

/// Open what `asked` names, or toast why it can't be, drawn next frame.
pub(crate) fn request(egui: &Context, ctx: &mut Ctx<'_>, asked: &OpenRequest) {
    egui.request_repaint();
    if let Err(why) = open(ctx, asked) {
        ctx.model.alert(Alert::CantOpen { why });
    }
}

/// Open what `request` names, or say why it can't be.
fn open(ctx: &mut Ctx<'_>, request: &OpenRequest) -> Result<(), String> {
    let id = request.id.as_deref();
    let ui_state = &mut *ctx.ui_state;
    match request.target.as_str() {
        name if name == FILE.name => {
            let path = request
                .path
                .as_ref()
                .map(|path| path.as_str())
                .unwrap_or("");
            if let Some(why) = project_file::refusal(path) {
                return Err(why);
            }
            match request.line {
                Some(line) => editor::go_to(ui_state, path, line, request.column.unwrap_or(1)),
                None => ui_state.open_file(path),
            }
        }
        name if name == PANEL.name => {
            let id = id.unwrap_or("");
            let known = ctx.model.pipes.get(id).is_some() || ctx.model.workspace.get(id).is_some();
            if !known {
                return Err(missing("panel", id));
            }
            ui_state.page = Page::Panel(id.to_owned());
        }
        name if name == TASK.name => {
            let task = TaskId(id.unwrap_or("").to_owned());
            if ctx.model.tasks.get(&task).is_none() {
                return Err(missing("task", &task.0));
            }
            ui_state.drawer_open = true;
            ui_state.drawer_tab = DrawerTab::Tasks;
            ui_state.chat.task = Some(task);
        }
        name if name == HISTORY.name => match id {
            Some(id) => {
                let task = TaskId(id.to_owned());
                if ctx.model.tasks.get(&task).is_none() {
                    return Err(missing("task", id));
                }
                ui_state.open_history(&task, ctx.outbox);
            }
            None => ui_state.page = Page::History,
        },
        name if name == DECISION.name => {
            if let Some(id) = id {
                let known = ctx
                    .model
                    .ledger
                    .records
                    .iter()
                    .any(|record| record.id.0 == id);
                if !known {
                    return Err(missing("decision", id));
                }
                ui_state.reveal_decision = Some(DecisionId(id.to_owned()));
            }
            ui_state.page = Page::Decisions;
        }
        name if name == AGENTS.name => ui_state.page = Page::Agents,
        name if name == SETTINGS.name => {
            let section = request
                .extra
                .get("section")
                .and_then(|section| section.as_str());
            ui_state.open_settings = Some(
                section
                    .and_then(SettingsSection::from_slug)
                    .unwrap_or_default(),
            );
        }
        name if name == START.name => ui_state.page = Page::ProjectStart,
        other => return Err(format!("PolyWright can't open \u{201c}{other}\u{201d}.")),
    }
    Ok(())
}

#[cfg(test)]
mod tests;
