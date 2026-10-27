use std::path::PathBuf;

use polywright_core::profile::BaseDirs;

use super::*;

fn sandbox() -> Profile {
    let dirs = BaseDirs {
        data: Some(PathBuf::from("/data")),
        ..BaseDirs::default()
    };
    Profile::sandbox(dirs).unwrap()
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
        "todo-web — PolyWright — Sandbox"
    );
    assert_eq!(window_title(None, &sandbox()), "PolyWright — Sandbox");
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
            "/data/dev.polywright.app/profiles/sandbox/storage/app.ron"
        ))
    );
    assert_eq!(
        options.viewport.title.as_deref(),
        Some("todo-web — PolyWright — Sandbox")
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

#[test]
fn the_window_renders_on_hardware_and_the_backend_live_views_share() {
    use wgpu::{Backend, DeviceType};
    let platform = VIEWS_BACKEND.unwrap_or(Backend::Dx12);
    let other = Backend::Gl;
    let rank = adapter_rank;
    assert!(rank(other, DeviceType::IntegratedGpu) > rank(platform, DeviceType::Cpu));
    assert!(rank(platform, DeviceType::VirtualGpu) < rank(other, DeviceType::DiscreteGpu));
    assert_eq!(
        rank(platform, DeviceType::Other),
        rank(platform, DeviceType::Cpu)
    );
    assert_eq!(
        rank(platform, DeviceType::IntegratedGpu) > rank(other, DeviceType::DiscreteGpu),
        VIEWS_BACKEND.is_some()
    );
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapters = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()));
    let chosen = select_adapter(&adapters, None).expect("an adapter");
    assert!(adapters.contains(&chosen));
    assert!(select_adapter(&[], None).is_err());
    assert!(pick_adapter(&adapters, Some(&()), |_, ()| true).is_ok());
    let none = pick_adapter(&adapters, Some(&()), |_, ()| false).unwrap_err();
    assert_eq!(none, "no GPU adapter can draw this window");
    let options = native_options(&config(None));
    let WgpuSetup::CreateNew(setup) = &options.wgpu_options.wgpu_setup else {
        unreachable!("eframe makes its own device")
    };
    let select = setup.native_adapter_selector.as_ref().expect("ours");
    assert!(select(&adapters, None).is_ok());
    // The device takes pictures as large as the adapter can.
    let asked = (setup.device_descriptor)(&chosen);
    let most = chosen.limits().max_texture_dimension_2d;
    assert_eq!(
        asked.required_limits.max_texture_dimension_2d,
        most.max(8192)
    );
}

#[test]
fn a_device_takes_the_largest_pictures_its_adapter_can() {
    let asked = |side| wgpu::DeviceDescriptor {
        required_limits: wgpu::Limits {
            max_texture_dimension_2d: side,
            ..wgpu::Limits::default()
        },
        ..Default::default()
    };
    let limits = |side| wgpu::Limits {
        max_texture_dimension_2d: side,
        ..wgpu::Limits::default()
    };
    let got = full_textures(asked(8192), &limits(16384));
    assert_eq!(got.required_limits.max_texture_dimension_2d, 16384);
    // Never less than eframe asked for.
    let got = full_textures(asked(8192), &limits(4096));
    assert_eq!(got.required_limits.max_texture_dimension_2d, 8192);
}
