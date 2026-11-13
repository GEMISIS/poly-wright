//! The nav's room: History, Inbox, Decisions and Agents stay whole and in
//! view however many panels and open files there are and wherever the
//! divider is, and the lists that grow scroll in their own room.

use eframe::egui::{self, Rect, accesskit::Role};
use egui_kittest::kittest::{NodeT, Queryable};
use polywright_core::workspace::WorkspaceManifest;
use polywright_core::{Command, Event};
use polywright_testkit::tracing_guard;

use super::{Rig, Setup};
use crate::screens::project::drawer::CLOSE;
use crate::screens::project::files::{FILTER, PROJECT_FILES, TREE};
use crate::screens::project::nav::RESIZE_FILES;
use crate::screens::project::nav::Renaming;
use crate::screens::project::nav::room::{self, FILES_LEAST, SPLIT_GAP};
use crate::tests::fixtures::{TODO_VIEW, view};
use crate::theme::metrics::shell::WINDOW_MIN;
use crate::theme::{Text, space};
use crate::views::Page;
use crate::widgets::{FILE_ROW, SECTION_HEADER};

/// The four tabs under the panels.
const TABS: [&str; 4] = ["History", "Inbox", "Decisions", "Agents"];

/// `count` panels.
fn panels(count: usize) -> WorkspaceManifest {
    WorkspaceManifest {
        views: (0..count)
            .map(|at| view(&format!("p{at}"), &format!("Panel {at}"), TODO_VIEW, true))
            .collect(),
    }
}

/// A loaded rig `size` big with `count` panels, the Project Agent closed.
fn rig_with(size: egui::Vec2, count: usize) -> Rig {
    let mut rig = Setup {
        size,
        ..Setup::default()
    }
    .build()
    .loaded();
    rig.emit(Event::Workspace(panels(count)));
    rig.harness.run();
    rig.click(CLOSE);
    rig.harness.run();
    rig.commands();
    rig
}

/// A rig at the smallest window the app allows.
fn smallest(count: usize) -> Rig {
    rig_with(egui::vec2(WINDOW_MIN[0], WINDOW_MIN[1]), count)
}

/// The nav row named `label`.
fn tab(rig: &Rig, label: &str) -> Rect {
    rig.harness
        .query_all_by_label(label)
        .find(|node| node.accesskit_node().role() == Role::Tab)
        .unwrap_or_else(|| panic!("no tab {label:?}"))
        .rect()
}

/// The files' header.
fn files(rig: &Rig) -> Rect {
    rig.control(PROJECT_FILES).rect()
}

/// Every nav row, top to bottom, with its rect.
fn rows(rig: &Rig) -> Vec<(String, Rect)> {
    let right = files(rig).right();
    let mut rows: Vec<(String, Rect)> = rig
        .harness
        .query_all_by_role(Role::Tab)
        .filter(|node| node.rect().left() < right)
        .map(|node| {
            let label = node.accesskit_node().label().unwrap_or_default();
            (label, node.rect())
        })
        .collect();
    rows.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
    rows
}

/// The four tabs are whole, in the window, and above the files.
fn tabs_in_view(rig: &Rig) {
    let files = files(rig);
    let window = rig.harness.ctx.content_rect();
    for label in TABS {
        let rect = tab(rig, label);
        assert!(rect.top() >= window.top(), "{label} at {rect:?}");
        assert!(
            rect.bottom() <= files.top(),
            "{label} at {rect:?}, files at {files:?}"
        );
    }
}

/// The file tree keeps room for at least three rows.
fn files_keep_their_least(rig: &Rig) {
    let tree = rig.harness.get_by_role_and_label(Role::Tree, TREE).rect();
    assert!(tree.height() >= 3.0 * FILE_ROW - 0.5, "{tree:?}");
    assert!(!rig.app().prefs.files.folded);
}

/// One pointer click on the tab `label` opens its page on the next frame.
fn one_click_opens(rig: &mut Rig, label: &str, page: Page) {
    rig.harness
        .query_all_by_label(label)
        .find(|node| node.accesskit_node().role() == Role::Tab)
        .expect("the tab")
        .click();
    rig.harness.step();
    assert_eq!(rig.project_screen().ui_state.page, page);
    assert!(!rig.app().prefs.files.folded, "the click left the files");
}

#[test]
fn at_the_smallest_window_one_click_on_a_tab_opens_its_page_however_many_panels() {
    let _trace = tracing_guard();
    for count in [3, 12] {
        let mut rig = smallest(count);
        tabs_in_view(&rig);
        files_keep_their_least(&rig);
        one_click_opens(&mut rig, "Agents", Page::Agents);
        assert!(rig.commands().contains(&Command::LoadAgents));
        rig.harness.run();
        one_click_opens(&mut rig, "Decisions", Page::Decisions);
    }
}

#[test]
fn panels_just_added_leave_the_tabs_in_view_on_the_very_next_frame() {
    let _trace = tracing_guard();
    let mut rig = smallest(3);
    rig.emit(Event::Workspace(panels(12)));
    rig.harness.step();
    assert!(rig.has_label("Panel 11"), "drawn this frame");
    tabs_in_view(&rig);
}

#[test]
fn the_divider_moves_with_the_pointer_and_never_hides_a_tab() {
    let _trace = tracing_guard();
    let mut rig = smallest(12);
    let start = files(&rig).top();
    let divider = rig.control(RESIZE_FILES).rect();
    rig.harness.hover_at(divider.center());
    rig.harness.step();
    rig.harness.drag_at(divider.center());
    rig.harness.step();
    // From the first move the files follow the pointer, no leap.
    rig.harness
        .hover_at(divider.center() - egui::vec2(0.0, 10.0));
    rig.harness.step();
    rig.harness.step();
    let moved = files(&rig).top();
    assert!((start - moved - 10.0).abs() < 0.5, "{start} -> {moved}");
    // As far up as it goes: the tabs stay whole.
    rig.harness
        .hover_at(divider.center() - egui::vec2(0.0, 1000.0));
    rig.harness.step();
    rig.harness
        .drop_at(divider.center() - egui::vec2(0.0, 1000.0));
    rig.harness.run();
    tabs_in_view(&rig);
    // As far down as it goes: the files keep their least.
    let divider = rig.control(RESIZE_FILES).rect();
    rig.harness.hover_at(divider.center());
    rig.harness.step();
    rig.harness.drag_at(divider.center());
    rig.harness.step();
    rig.harness
        .hover_at(divider.center() + egui::vec2(0.0, 1000.0));
    rig.harness.step();
    rig.harness
        .drop_at(divider.center() + egui::vec2(0.0, 1000.0));
    rig.harness.run();
    tabs_in_view(&rig);
    files_keep_their_least(&rig);
    let nav_foot = rig.control(TREE).rect().bottom();
    assert!(nav_foot - files(&rig).top() >= FILES_LEAST - 0.5);
}

/// Mark `count` files as open with unsaved edits.
fn unsaved(rig: &mut Rig, count: usize) -> Vec<String> {
    let paths: Vec<String> = (0..count).map(|at| format!("src/file{at}.ts")).collect();
    let files = &mut rig.project_screen_mut().model.files;
    for path in &paths {
        files.opening(path);
        files.get_mut(path).expect("open").text = "changed".to_owned();
    }
    paths
}

#[test]
fn many_open_files_scroll_in_their_own_room_under_the_tabs() {
    let _trace = tracing_guard();
    let mut rig = smallest(3);
    let paths = unsaved(&mut rig, 10);
    rig.harness.run();
    tabs_in_view(&rig);
    let top = files(&rig).top();
    let first = tab(&rig, "file0.ts");
    assert!(first.bottom() <= top, "the first shows: {first:?}");
    let last = tab(&rig, "file9.ts");
    assert!(last.top() >= top, "the rest scroll: {last:?}");
    // Showing the last scrolls it into view.
    let last_path = paths.last().expect("ten").clone();
    rig.project_screen_mut().ui_state.page = Page::File(last_path);
    rig.harness.run();
    let last = tab(&rig, "file9.ts");
    assert!(last.bottom() <= files(&rig).top(), "{last:?}");
    tabs_in_view(&rig);
}

#[test]
fn a_panel_shown_scrolls_its_row_into_view() {
    let _trace = tracing_guard();
    let mut rig = smallest(12);
    let history = tab(&rig, "History");
    assert!(tab(&rig, "Panel 11").top() >= history.top(), "out of view");
    rig.project_screen_mut().ui_state.page = Page::Panel("p11".to_owned());
    rig.harness.run();
    let row = tab(&rig, "Panel 11");
    assert!(row.bottom() <= history.top(), "{row:?} over {history:?}");
}

#[test]
fn a_file_revealed_with_the_filter_open_and_the_files_at_their_least_shows() {
    let _trace = tracing_guard();
    let mut rig = smallest(12);
    let names: Vec<String> = (0..20).map(|at| format!("note{at}.md")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    rig.emit(super::files::listed("", &["src"], &names));
    rig.harness.run();
    rig.click(FILTER);
    rig.harness.run();
    rig.project_screen_mut().ui_state.page = Page::File("note19.md".to_owned());
    rig.harness.run();
    let row = rig
        .harness
        .get_by_role_and_label(Role::TreeItem, "note19.md")
        .rect();
    let tree = rig.control(TREE).rect();
    assert!(
        row.top() >= tree.top() - 0.5 && row.top() < tree.bottom(),
        "{row:?} in {tree:?}"
    );
}

#[test]
fn when_everything_fits_the_nav_is_drawn_as_one_list() {
    let _trace = tracing_guard();
    let mut rig = rig_with(egui::vec2(1280.0, 800.0), 3);
    // Where one scrolling list draws them, pinned from before the nav was
    // split.
    let tops = |rig: &Rig| -> Vec<(String, f32)> {
        rows(rig)
            .into_iter()
            .map(|(label, rect)| (label, rect.top()))
            .collect()
    };
    let expected = [
        ("Project start", 124.0),
        ("Panel 0", 160.0),
        ("Panel 1", 196.0),
        ("Panel 2", 232.0),
        ("New panel", 268.0),
        ("History", 331.0),
        ("Inbox", 367.0),
        ("Decisions", 403.0),
        ("Agents", 439.0),
    ];
    let pinned: Vec<(String, f32)> = expected
        .iter()
        .map(|(label, top)| ((*label).to_owned(), *top))
        .collect();
    assert_eq!(tops(&rig), pinned);
    assert_eq!(files(&rig).top(), 485.0);
    unsaved(&mut rig, 1);
    rig.project_screen_mut().ui_state.page = Page::File("src/shown.ts".to_owned());
    rig.harness.run();
    let mut pinned = pinned;
    pinned.push(("file0.ts".to_owned(), 511.0));
    pinned.push(("shown.ts".to_owned(), 547.0));
    assert_eq!(tops(&rig), pinned);
    assert_eq!(files(&rig).top(), 593.0);
}

/// Where the nav's room starts: above Project start by the label, the
/// space over it and the space under it, in a list scrolled to its top.
fn nav_top(rig: &Rig) -> f32 {
    tab(rig, "Project start").top()
        - (space::S4 + Text::Label.line_height() + room::GAP + space::S8)
}

/// Where the nav's room ends: the foot of the file tree.
fn nav_foot(rig: &Rig) -> f32 {
    rig.control(TREE).rect().bottom()
}

#[test]
fn at_every_nav_height_that_holds_them_the_tabs_are_whole_and_take_one_click() {
    let _trace = tracing_guard();
    let holds = room::TABS + SECTION_HEADER + 2.0 * SPLIT_GAP;
    for open in [0, 6] {
        let mut rig = smallest(12);
        let top = nav_top(&rig);
        unsaved(&mut rig, open);
        let (mut held, mut under) = (0, 0);
        let mut height = WINDOW_MIN[1];
        // From the smallest window down to a nav with room for the files'
        // header alone.
        while nav_foot(&rig) - top >= SECTION_HEADER + 2.0 * SPLIT_GAP {
            rig.harness.set_size(egui::vec2(WINDOW_MIN[0], height));
            rig.harness.run();
            rig.project_screen_mut().ui_state.page = Page::ProjectStart;
            rig.harness.run();
            let files = files(&rig);
            let window = rig.harness.ctx.content_rect();
            assert!(
                files.top() >= top - 0.5 && files.bottom() <= window.bottom(),
                "{height}: files {files:?} in {top}..{window:?}"
            );
            if nav_foot(&rig) - top >= holds {
                held += 1;
                tabs_in_view(&rig);
                one_click_opens(&mut rig, "Agents", Page::Agents);
            } else {
                under += 1;
            }
            height -= FILE_ROW;
        }
        assert!(
            held > 4 && under > 2,
            "{held} heights held the tabs, {under} not"
        );
    }
}

#[test]
fn zoomed_in_at_the_smallest_window_the_tabs_still_take_one_click() {
    let _trace = tracing_guard();
    // Keyboard zoom at 125% leaves the smallest window this many points.
    let zoom = 1.25;
    let mut rig = rig_with(egui::vec2(WINDOW_MIN[0] / zoom, WINDOW_MIN[1] / zoom), 12);
    tabs_in_view(&rig);
    one_click_opens(&mut rig, "Agents", Page::Agents);
}

#[test]
fn a_panel_shown_while_the_nav_is_compact_comes_into_view_when_it_opens() {
    let _trace = tracing_guard();
    let mut rig = smallest(12);
    rig.project_screen_mut().ui_state.nav_compact = true;
    rig.harness.run();
    rig.project_screen_mut().ui_state.page = Page::Panel("p11".to_owned());
    rig.harness.run();
    rig.project_screen_mut().ui_state.nav_compact = false;
    rig.harness.run();
    let row = tab(&rig, "Panel 11");
    assert!(row.bottom() <= tab(&rig, "History").top(), "{row:?}");
}

#[test]
fn a_panel_shown_before_it_arrives_comes_into_view_once_drawn() {
    let _trace = tracing_guard();
    let mut rig = smallest(3);
    rig.project_screen_mut().ui_state.page = Page::Panel("p11".to_owned());
    rig.harness.run();
    rig.emit(Event::Workspace(panels(12)));
    rig.harness.run();
    let row = tab(&rig, "Panel 11");
    assert!(row.bottom() <= tab(&rig, "History").top(), "{row:?}");
    // Once: scrolled back up, it stays where the user put it.
    rig.harness.hover_at(row.center());
    rig.harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, 1000.0),
        modifiers: egui::Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
    });
    rig.harness.run();
    assert!(tab(&rig, "Panel 11").top() >= tab(&rig, "History").top());
}

#[test]
fn a_project_name_that_wraps_leaves_new_panel_in_view() {
    let _trace = tracing_guard();
    let mut rig = rig_with(egui::vec2(1280.0, 800.0), 3);
    rig.project_screen_mut().project.name = "customer-onboarding-service".to_owned();
    rig.harness.run();
    let label = rig
        .harness
        .get_by_label("CUSTOMER-ONBOARDING-SERVICE PANELS")
        .rect();
    assert!(
        label.height() > Text::Label.line_height(),
        "it wraps: {label:?}"
    );
    let new_panel = tab(&rig, "New panel");
    let history = tab(&rig, "History");
    assert!(new_panel.bottom() <= history.top(), "{new_panel:?}");
    // The list is as tall as it shows: no room for a row more under it.
    assert!(history.top() - new_panel.bottom() < room::TABS);
}

#[test]
fn a_panel_being_renamed_leaves_every_other_row_where_it_was() {
    let _trace = tracing_guard();
    let mut rig = rig_with(egui::vec2(1280.0, 800.0), 3);
    let before: Vec<(String, Rect)> = rows(&rig)
        .into_iter()
        .filter(|(label, _)| label != "Panel 1")
        .collect();
    let files_before = files(&rig);
    rig.project_screen_mut().ui_state.renaming = Some(Renaming::of("p1", "Panel 1"));
    rig.harness.run();
    assert!(rig.has_label("Rename Panel 1"));
    assert_eq!(rows(&rig), before);
    assert_eq!(files(&rig), files_before);
}
