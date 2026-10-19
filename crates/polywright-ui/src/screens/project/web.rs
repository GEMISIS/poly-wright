//! What a project window does for its web views (contract §16.8): it gives
//! them the project and the user's network decisions before they draw,
//! keeps the decisions they collect, carries out what their native chrome
//! asks, and answers their pages' requests, sending to the project's
//! service the ones that read or write files.

use eframe::egui::Context;
use polywright_core::Command;
use polywright_core::web_panel::WebCall;
use polywright_webview::{PanelCall, PanelReply, PanelRequest};
use serde_json::{Value, json};

use super::{Ctx, ProjectScreen};
use crate::prefs::Prefs;
use crate::screens::ShellRequest;
use crate::views::{DrawerTab, Page, Unsent};
use crate::web::{self, WebAction};

/// What a page is told when the project's service has stopped.
pub(crate) const STOPPED: &str = "The project's service has stopped, so this can't be done now.";

/// The action a 3D model's "Ask about this part" sends the Project Agent.
pub(crate) const ASK_ABOUT_PART: &str = "ask_about_part";

/// Before the window draws: give the web views the project and its
/// network decisions.
pub(crate) fn before(egui: &Context, screen: &ProjectScreen, prefs: &mut Prefs) {
    let root = &screen.project.root;
    let origins = prefs
        .project(&root.display().to_string())
        .web_origins
        .clone();
    web::project(egui, root, origins);
}

/// After the window drew: keep the decisions made, forget the views of
/// panels that are gone, and do what the views' chrome asked.
pub(crate) fn after(egui: &Context, ctx: &mut Ctx<'_>) {
    let (decided, actions) = web::state(egui, |web| {
        (
            std::mem::take(&mut web.decided),
            std::mem::take(&mut web.actions),
        )
    });
    let key = ctx.project_key();
    for (panel, origin, allow) in decided {
        ctx.prefs
            .project(&key)
            .web_origins
            .entry(panel)
            .or_default()
            .insert(origin, allow);
    }
    let workspace = &ctx.model.workspace;
    if !workspace.loading {
        web::retain_panels(egui, &|panel| workspace.get(panel).is_some());
    }
    for action in actions {
        match action {
            WebAction::AskAboutPart {
                panel,
                file,
                part,
                detail,
            } => {
                ctx.outbox.push(Command::ViewAction {
                    view: panel,
                    action: ASK_ABOUT_PART.to_owned(),
                    context: json!({"model": file, "part": part, "detail": detail}),
                });
                open_drawer(ctx.ui_state);
            }
            WebAction::OpenFile(path) => ctx
                .requests
                .push(ShellRequest::Reveal(ctx.project.root.join(path))),
            WebAction::OpenPanel(id) => ctx.ui_state.page = Page::Panel(id),
        }
    }
}

/// Open the drawer on the conversation, leaving the keyboard where it is.
fn open_drawer(ui_state: &mut crate::views::UiState) {
    ui_state.drawer_open = true;
    ui_state.drawer_tab = DrawerTab::Chat;
}

impl ProjectScreen {
    /// Carry out the pages' `requests`: a question goes to the Project
    /// Agent, an open to the file manager or the panel, a selection to the
    /// view's chrome, and a read or write of files to the service, which
    /// answers later. Returns the replies there are now.
    pub(crate) fn web_requests(
        &mut self,
        egui: &Context,
        requests: Vec<PanelRequest>,
        shell: &mut Vec<ShellRequest>,
    ) -> Vec<PanelReply> {
        let mut replies = Vec::new();
        for request in requests {
            let done = Ok(Value::Null);
            let answer = match &request.call {
                PanelCall::ReadFile(path) => {
                    self.send_to_service(&request, WebCall::ReadFile(path.clone()))
                }
                PanelCall::Data => self.send_to_service(&request, WebCall::Data),
                PanelCall::SetData(value) => {
                    self.send_to_service(&request, WebCall::SetData(value.clone()))
                }
                PanelCall::Ask(text) => {
                    self.ask(text, &request.panel);
                    Some(done)
                }
                PanelCall::OpenFile(path) => {
                    shell.push(ShellRequest::Reveal(self.project.root.join(path)));
                    Some(done)
                }
                PanelCall::OpenPanel(id) => Some(match self.model.workspace.get(id) {
                    Some(_) => {
                        self.ui_state.page = Page::Panel(id.clone());
                        done
                    }
                    None => Err(format!("This project has no panel {id:?}")),
                }),
                PanelCall::Select(part) => {
                    let key = request.key.clone();
                    web::state(egui, |web| match part {
                        Some(part) => web.selected.insert(key, part.clone()),
                        None => web.selected.remove(&key),
                    });
                    Some(done)
                }
            };
            if let Some(result) = answer {
                replies.push(request.reply(result));
            }
        }
        replies
    }

    /// Send `call` for `request` to the service, which replies later; or
    /// say why it can't go.
    fn send_to_service(
        &mut self,
        request: &PanelRequest,
        call: WebCall,
    ) -> Option<Result<Value, String>> {
        if self.model.worker_stopped {
            return Some(Err(STOPPED.to_owned()));
        }
        self.outbox.push(Command::WebPanel {
            view: request.panel.clone(),
            instance: request.key.clone(),
            folder: request.folder.clone(),
            request: request.id,
            call,
        });
        None
    }

    /// Ask the Project Agent `text` from the panel `panel`, as its ask bar
    /// does.
    fn ask(&mut self, text: &str, panel: &str) {
        open_drawer(&mut self.ui_state);
        let panel = Some(panel.to_owned());
        let text = text.to_owned();
        match &self.model.conversation.id {
            Some(conversation) => self.outbox.push(Command::SendMessage {
                conversation: conversation.clone(),
                text,
                panel,
            }),
            None => self.ui_state.unsent.push(Unsent { text, panel }),
        }
    }
}
