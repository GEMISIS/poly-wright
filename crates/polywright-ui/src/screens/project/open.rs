//! What the user asked to open, opened in the project window: a file in
//! the editor (at a line and column), another panel, a task in the drawer,
//! the History, Decisions, Agents or start page, or Settings.
//!
//! A graph in a Markdown file's preview opens a node's linked file this
//! way, after the frame is drawn. A task, panel or decision that isn't
//! there gets a quiet toast instead; a file that is gone is the editor's
//! to say, once the worker refuses to read it.

use eframe::egui::Context;
use panel_spec::open::{FILE, OpenRequest};
use polywright_core::open_targets::{AGENTS, DECISION, HISTORY, PANEL, SETTINGS, START, TASK};
use polywright_core::{DecisionId, TaskId, project_file};

use super::Ctx;
use crate::model::alerts::Alert;
use crate::screens::settings::SettingsSection;
use crate::views::{DrawerTab, Page, editor};

/// What the toast says about something that isn't there.
pub(crate) fn missing(what: &str, id: &str) -> String {
    format!("There's no {what} \u{201c}{id}\u{201d} to open.")
}

/// Open what `asked` names, or toast why it can't be, drawn next frame.
pub(crate) fn request(egui: &Context, ctx: &mut Ctx<'_>, asked: &OpenRequest) {
    egui.request_repaint();
    if let Err(why) = open(ctx, asked) {
        ctx.model.alert(Alert::CantOpen { why });
    }
}

/// What clicking the item `key` in a panel opens, where PolyWright keeps
/// it: a task in the drawer, a decision on the Decisions page, a panel, a
/// file in the editor, an agent on the Agents page; `None` for an item it
/// has no place for (live run 11's Build Progress tasks did nothing
/// clicked).
pub(crate) fn item_request(key: &str) -> Option<OpenRequest> {
    let (kind, id) = key.split_once('/')?;
    let target = match kind {
        "file" => {
            return panel_spec::path::ProjectPath::new(id)
                .ok()
                .map(OpenRequest::file);
        }
        "task" => TASK,
        "decision" => DECISION,
        "panel" => PANEL,
        "agent" => AGENTS,
        _ => return None,
    };
    Some(OpenRequest {
        target: target.to_owned(),
        id: (target != AGENTS).then(|| id.to_owned()),
        path: None,
        line: None,
        column: None,
        extra: Default::default(),
    })
}

/// Open what `request` names, or say why it can't be.
fn open(ctx: &mut Ctx<'_>, request: &OpenRequest) -> Result<(), String> {
    let id = request.id.as_deref();
    let ui_state = &mut *ctx.ui_state;
    match request.target.as_str() {
        FILE => {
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
        PANEL => {
            let id = id.unwrap_or("");
            let known = ctx.model.panels.get(id).is_some() || ctx.model.workspace.get(id).is_some();
            if !known {
                return Err(missing("panel", id));
            }
            ui_state.page = Page::Panel(id.to_owned());
        }
        TASK => {
            let task = TaskId(id.unwrap_or("").to_owned());
            if ctx.model.tasks.get(&task).is_none() {
                return Err(missing("task", &task.0));
            }
            ui_state.drawer_open = true;
            ui_state.drawer_tab = DrawerTab::Tasks;
            ui_state.chat.task = Some(task);
        }
        HISTORY => match id {
            Some(id) => {
                let task = TaskId(id.to_owned());
                if ctx.model.tasks.get(&task).is_none() {
                    return Err(missing("task", id));
                }
                ui_state.open_history(&task, ctx.outbox);
            }
            None => ui_state.page = Page::History,
        },
        DECISION => {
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
        AGENTS => ui_state.page = Page::Agents,
        SETTINGS => {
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
        START => ui_state.page = Page::ProjectStart,
        other => return Err(format!("PolyWright can't open \u{201c}{other}\u{201d}.")),
    }
    Ok(())
}

#[cfg(test)]
mod tests;
