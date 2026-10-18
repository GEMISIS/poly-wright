use std::path::PathBuf;

use super::*;

fn config(exit_after_frames: Option<u64>) -> LaunchConfig {
    LaunchConfig {
        project: Some(Project {
            root: PathBuf::from("/work/todo-web"),
            name: "todo-web".to_string(),
        }),
        debug_ui: false,
        exit_after_frames,
        launched_at: Instant::now(),
        creator: false,
    }
}

#[test]
fn the_title_names_the_project_with_an_ascii_hyphen() {
    let config = config(None);
    let project = config.project.as_ref().unwrap();
    assert_eq!(window_title(project), "PolyWright - todo-web");
}

#[test]
fn native_options_open_a_centered_wgpu_window_that_remembers_its_place() {
    let options = native_options(&config(None));
    let viewport = &options.viewport;
    assert_eq!(viewport.title.as_deref(), Some("PolyWright - todo-web"));
    assert_eq!(viewport.app_id.as_deref(), Some(APP_ID));
    assert_eq!(viewport.inner_size, Some(egui::vec2(1280.0, 800.0)));
    assert_eq!(viewport.min_inner_size, Some(egui::vec2(720.0, 480.0)));
    assert_eq!(options.renderer, eframe::Renderer::Wgpu);
    assert!(options.centered);
    assert!(options.persist_window);
}

#[test]
fn the_start_page_window_is_titled_with_the_app_name() {
    let options = native_options(&LaunchConfig {
        project: None,
        ..config(None)
    });
    assert_eq!(options.viewport.title.as_deref(), Some("PolyWright"));
}

#[test]
fn without_a_budget_the_window_stays_open() {
    let mut budget = FrameBudget::new(None);
    assert_eq!(budget.step(1), BudgetStep::Unlimited);
    assert_eq!(budget.step(1_000_000), BudgetStep::Unlimited);
}

#[test]
fn a_budget_keeps_frames_coming_then_closes_exactly_once() {
    let mut budget = FrameBudget::new(Some(3));
    assert_eq!(budget.step(1), BudgetStep::KeepGoing);
    assert_eq!(budget.step(2), BudgetStep::KeepGoing);
    assert_eq!(budget.step(3), BudgetStep::Close);
    assert_eq!(budget.step(3), BudgetStep::Closed);
    assert_eq!(budget.step(4), BudgetStep::Closed);
}

#[test]
fn a_second_pass_in_one_frame_gets_the_same_answer() {
    let mut budget = FrameBudget::new(Some(3));
    assert_eq!(budget.step(2), BudgetStep::KeepGoing);
    assert_eq!(budget.step(2), BudgetStep::KeepGoing);
}

#[test]
fn a_zero_budget_closes_on_the_first_frame() {
    let mut budget = FrameBudget::new(Some(0));
    assert_eq!(budget.step(1), BudgetStep::Close);
    assert_eq!(budget.step(2), BudgetStep::Closed);
}
