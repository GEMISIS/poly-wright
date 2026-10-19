use std::path::PathBuf;

use polywright_core::profile::{BaseDirs, ProfileName};

use super::*;

fn sandbox() -> Profile {
    let dirs = BaseDirs {
        data: Some(PathBuf::from("/data")),
        ..BaseDirs::default()
    };
    Profile::sandbox(ProfileName::parse("try").unwrap(), false, dirs).unwrap()
}

fn project() -> Project {
    Project {
        root: PathBuf::from("/work/todo-web"),
        name: "todo-web".to_string(),
    }
}

fn config(exit_after_frames: Option<u64>) -> LaunchConfig {
    LaunchConfig {
        project: Some(project()),
        debug_ui: false,
        exit_after_frames,
        launched_at: Instant::now(),
        creator: false,
        dev_build: true,
        profile: Profile::real(BaseDirs::default()),
    }
}

#[test]
fn the_title_names_the_project_first() {
    let real = Profile::real(BaseDirs::default());
    assert_eq!(
        window_title(Some(&project()), &real),
        "todo-web — PolyWright"
    );
    assert_eq!(window_title(None, &real), "PolyWright");
}

#[test]
fn a_sandbox_s_title_says_so() {
    assert_eq!(
        window_title(Some(&project()), &sandbox()),
        "todo-web — PolyWright — Sandbox · try"
    );
    assert_eq!(window_title(None, &sandbox()), "PolyWright — Sandbox · try");
}

#[test]
fn a_sandbox_keeps_its_window_state_in_its_own_storage() {
    let options = native_options(&LaunchConfig {
        profile: sandbox(),
        ..config(None)
    });
    assert_eq!(
        options.persistence_path,
        Some(PathBuf::from(
            "/data/dev.polywright.app/profiles/try/storage/app.ron"
        ))
    );
    assert_eq!(
        options.viewport.title.as_deref(),
        Some("todo-web — PolyWright — Sandbox · try")
    );
    assert_eq!(native_options(&config(None)).persistence_path, None);
}

#[test]
fn native_options_open_a_centered_wgpu_window_that_remembers_its_place() {
    let options = native_options(&config(None));
    let viewport = &options.viewport;
    assert_eq!(viewport.title.as_deref(), Some("todo-web — PolyWright"));
    assert_eq!(viewport.app_id.as_deref(), Some(APP_ID));
    assert_eq!(viewport.inner_size, Some(egui::vec2(1280.0, 800.0)));
    assert_eq!(viewport.min_inner_size, Some(egui::vec2(900.0, 580.0)));
    assert_eq!(options.renderer, eframe::Renderer::Wgpu);
    assert!(options.centered);
    assert!(options.persist_window);
    let icon = viewport.icon.as_deref().expect("the app icon");
    assert_eq!((icon.width, icon.height), (512, 512));
    assert_eq!(icon.rgba.len(), 512 * 512 * 4);
}

#[test]
fn only_a_png_makes_a_window_icon() {
    assert!(window_icon(ICON_PNG).is_some());
    assert!(window_icon(b"not a png").is_none());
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
