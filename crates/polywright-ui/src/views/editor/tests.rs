//! The editor's pieces on their own: the File page's key, file names and
//! the links that open files, which open files close, and what its actions
//! do when the file they name is not open. The page itself is driven in
//! `app::tests::editor`.

use eframe::egui;
use polywright_core::Project;

use super::*;
use crate::model::files::Load;
use crate::tests::fixtures::Parts;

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
fn a_line_and_column_name_a_character() {
    let text = "ab\ncdé\n\nf";
    assert_eq!(char_at(text, 1, 1), 0);
    assert_eq!(char_at(text, 2, 3), 5, "counted in characters");
    assert_eq!(char_at(text, 2, 40), 6, "the end of a short line");
    assert_eq!(char_at(text, 0, 0), 0, "from 1");
    assert_eq!(char_at(text, 9, 1), text.chars().count(), "past the end");
}

#[test]
fn going_to_a_line_shows_the_file_s_code_and_forgets_it_elsewhere() {
    let here = project();
    let mut parts = Parts::default();
    let mut ctx = parts.ctx(&here);
    ctx.ui_state.editor.preview.insert("docs/a.md".to_owned());
    go_to(ctx.ui_state, "docs/a.md", 3, 2);
    assert_eq!(ctx.ui_state.page, Page::File("docs/a.md".to_owned()));
    assert!(
        ctx.ui_state.editor.preview.is_empty(),
        "the code, not the preview"
    );
    let egui = egui::Context::default();
    after_frame(&egui, &mut ctx);
    assert!(
        ctx.ui_state.editor.go_to.is_some(),
        "kept while the file shows"
    );
    ctx.ui_state.page = Page::Agents;
    after_frame(&egui, &mut ctx);
    assert_eq!(ctx.ui_state.editor.go_to, None);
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
