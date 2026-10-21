use eframe::egui_wgpu::RendererOptions;

use super::*;

#[test]
fn a_views_texture_is_registered_repointed_and_freed_in_the_windows_renderer() {
    let gpu = Gpu::headless().expect("a wgpu adapter");
    let renderer = Renderer::new(
        &gpu.device,
        wgpu::TextureFormat::Rgba8Unorm,
        RendererOptions::default(),
    );
    let renderer = Arc::new(RwLock::new(renderer));
    let live = live_gpu(&gpu.device, &gpu.queue, &renderer);
    assert_eq!(live.settings, Settings { dxgi: DXGI });
    let first = pipeui_sys::target_texture(&gpu.device, 4, 2);
    let id = live.textures.register(&first);
    let registered = |id| renderer.read().texture(&TextureId::User(id)).is_some();
    assert!(registered(id));
    let second = pipeui_sys::target_texture(&gpu.device, 8, 4);
    live.textures.update(id, &second);
    assert!(registered(id));
    assert_ne!(live.textures.register(&second), id);
    live.textures.free(id);
    assert!(!registered(id));
    assert_eq!(user_id(TextureId::Managed(3)), 3);
}
