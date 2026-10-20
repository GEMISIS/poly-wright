//! The editor's pieces on their own: the File page's key, file names and
//! the links that open files, which open files close, and what its actions
//! do when the file they name is not open. The page itself is driven in
//! `app::tests::editor`.

use std::time::SystemTime;

use eframe::egui;
use polywright_core::{ConversationId, Project};

use super::*;
use crate::model::Model;
use crate::model::files::Load;
use crate::prefs::Prefs;
use crate::screens::ShellRequest;
use crate::views::diagram::DiagramAction;

/// Everything a project window's region reads, owned, to lend as a [`Ctx`].
#[derive(Default)]
struct Parts {
    model: Model,
    ui_state: UiState,
    outbox: Vec<Command>,
    pipes: crate::screens::project::pipe::PipeViews,
    prefs: Prefs,
    requests: Vec<ShellRequest>,
}

impl Parts {
    fn ctx<'a>(&'a mut self, project: &'a Project) -> Ctx<'a> {
        Ctx {
            project,
            model: &mut self.model,
            ui_state: &mut self.ui_state,
            outbox: &mut self.outbox,
            pipes: &mut self.pipes,
            prefs: &mut self.prefs,
            requests: &mut self.requests,
            now: 0.0,
            wall: SystemTime::UNIX_EPOCH,
        }
    }
}

fn project() -> Project {
    Project {
        root: "/tmp/northstar".into(),
        name: "northstar".to_owned(),
    }
}

#[test]
fn a_file_page_is_remembered_by_its_path() {
    let page = Page::File("src/App.tsx".to_owned());
    assert_eq!(page.label(), "File");
    assert_eq!(page.key(), "file:src/App.tsx");
    assert_eq!(Page::from_key(&page.key()), page);
}

#[test]
fn a_file_is_named_by_its_last_part() {
    assert_eq!(file_name("src/App.tsx"), "App.tsx");
    assert_eq!(file_name("README.md"), "README.md");
    assert_eq!(updated_by("Add auth"), "Updated by “Add auth”");
}

#[test]
fn only_relative_project_paths_are_file_links() {
    assert_eq!(file_link("src/App.tsx"), Some("src/App.tsx"));
    assert_eq!(file_link("./docs/a.md"), Some("docs/a.md"));
    for not in [
        "https://x.dev",
        "mailto:a@b.c",
        "#top",
        "/etc/hosts",
        "?q",
        "../out.txt",
        ".git/config",
    ] {
        assert_eq!(file_link(not), None, "{not}");
    }
}

#[test]
fn a_file_closes_once_nothing_about_it_waits() {
    let mut files = crate::model::files::Files::default();
    files.opening("a");
    assert!(!closes(files.get("a").unwrap()), "still reading");
    files.opened(
        "a",
        polywright_core::project_file::FileContent::Text("x".to_owned()),
    );
    assert!(closes(files.get("a").unwrap()));
    files.get_mut("a").unwrap().text.push('y');
    assert!(!closes(files.get("a").unwrap()), "unsaved");
    files.saving("a", "xy");
    files.get_mut("a").unwrap().saved = "xy".to_owned();
    assert!(!closes(files.get("a").unwrap()), "saving");
    files.saved("a", "xy".to_owned(), 1.0);
    files.changed(
        "a",
        polywright_core::project_file::FileContent::Missing,
        None,
        1.0,
    );
    assert!(!closes(files.get("a").unwrap()), "a newer version waits");
    files.refused("a", "x".to_owned());
    assert_eq!(files.get("a").unwrap().load, Load::Loaded);
}

#[test]
fn a_diagram_in_the_preview_opens_files_and_panels_and_asks_about_the_file() {
    let project = project();
    let mut parts = Parts::default();
    let mut ctx = parts.ctx(&project);
    act(
        &mut ctx,
        "docs/a.md",
        DiagramAction::OpenFile("src/x.ts".to_owned()),
    );
    assert_eq!(ctx.ui_state.page, Page::File("src/x.ts".to_owned()));
    act(
        &mut ctx,
        "docs/a.md",
        DiagramAction::OpenPanel("roadmap".to_owned()),
    );
    assert_eq!(ctx.ui_state.page, Page::Panel("roadmap".to_owned()));
    act(&mut ctx, "docs/a.md", DiagramAction::Ask("Why?".to_owned()));
    assert_eq!(ctx.ui_state.unsent.len(), 1, "no conversation is open yet");
    assert_eq!(
        ctx.ui_state.unsent[0].file,
        Some(FileContext::whole("docs/a.md"))
    );
    ctx.model.conversation.id = Some(ConversationId("c".to_owned()));
    act(&mut ctx, "docs/a.md", DiagramAction::Ask("And?".to_owned()));
    assert!(matches!(
        ctx.outbox.as_slice(),
        [Command::AskAboutFile { .. }]
    ));
    assert!(ctx.ui_state.drawer_open);
}

#[test]
fn actions_on_a_file_that_is_not_open_do_nothing() {
    let here = project();
    let mut parts = Parts::default();
    let mut ctx = parts.ctx(&here);
    save_file(&mut ctx, "gone.ts");
    menu::discard(&mut ctx, "gone.ts");
    assert!(ctx.outbox.is_empty());
    assert_eq!(context(&ctx, "gone.ts"), FileContext::whole("gone.ts"));
    let mut harness = egui_kittest::Harness::new_ui_state(
        |ui, parts: &mut Parts| {
            let project = project();
            let mut ctx = parts.ctx(&project);
            notes::banner(ui, &mut ctx, "gone.ts");
            let range = egui::text::CCursorRange::one(egui::text::CCursor::new(0));
            menu::clipboard(ui, &mut ctx, "gone.ts", range, true);
        },
        Parts::default(),
    );
    harness.run();
    assert_eq!(harness.state().outbox, []);
    assert!(harness.state().ui_state.editor.selection.is_some());
}
