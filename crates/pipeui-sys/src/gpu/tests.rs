#![forbid(unsafe_code)]

use super::*;
use crate::tests::{gpu, sink};

/// A `width × height` BGRA8 slot whose pixel `(x, y)` is
/// `[x, y, 0x40, 0xff]` in B, G, R, A order.
fn gradient(gpu: &Gpu, width: u32, height: u32) -> wgpu::Texture {
    let texture = slot_texture(&gpu.device, width, height);
    let bytes: Vec<u8> = (0..height)
        .flat_map(|y| (0..width).flat_map(move |x| [x as u8, y as u8, 0x40, 0xff]))
        .collect();
    write_texture(gpu, &texture, &bytes, width * 4);
    texture
}

#[test]
fn the_blit_swizzles_bgra_into_rgba_and_reads_back() {
    let gpu = gpu();
    // An odd width, so readback rows are padded.
    let (width, height) = (37, 5);
    let source = gradient(&gpu, width, height);
    let target = target_texture(&gpu.device, width, height);
    Blit::new(&gpu.device).run(&gpu, &source, &target).unwrap();
    let canvas = read_rgba(&gpu, &target).unwrap();
    assert_eq!((canvas.width, canvas.height), (width, height));
    assert_eq!(canvas.pixel(0, 0), Some([0x40, 0, 0, 0xff]));
    assert_eq!(canvas.pixel(36, 4), Some([0x40, 4, 36, 0xff]));
}

#[test]
fn the_compositor_hands_the_sink_its_target_after_each_blit() {
    let gpu = gpu();
    let (sink, shown) = sink();
    let mut compositor = Compositor::new(gpu.clone(), sink);
    assert!(format!("{compositor:?}").contains("GpuSink"));
    let error = compositor.frame(0, None).unwrap_err();
    assert!(error.contains("slot 0"), "{error}");

    let slots = vec![gradient(&gpu, 4, 2), gradient(&gpu, 4, 2)];
    compositor.set(slots, 4, 2);
    #[cfg(target_os = "linux")]
    compositor.prime();
    let damage = [Rect::new(0, 0, 1, 1)];
    compositor.frame(1, Some(&damage)).unwrap();
    let (texture, got) = shown.try_recv().unwrap();
    assert_eq!(got, Some(damage.to_vec()));
    assert_eq!(texture.format(), TARGET_FORMAT);
    let canvas = read_rgba(&gpu, &texture).unwrap();
    assert_eq!(canvas.pixel(3, 1), Some([0x40, 1, 3, 0xff]));
    assert!(compositor.frame(2, None).is_err());
}

#[test]
fn a_headless_gpu_comes_from_the_default_adapter() {
    let gpu = Gpu::headless().unwrap();
    let again = Gpu::new(gpu.device.clone(), gpu.queue.clone());
    assert!(format!("{again:?}").contains("Gpu"));
    // It takes pictures as large as its adapter can, never wgpu's 2048
    // floor.
    assert!(gpu.max_texture_side() >= 8192, "{}", gpu.max_texture_side());
}
