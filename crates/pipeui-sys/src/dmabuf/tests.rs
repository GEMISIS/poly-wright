use pipeui_surface::model::Size;
use pipeui_surface::proto::Format;
use pipeui_surface::{Hub, HubConfig, Seams, ViewConfig};

use super::*;
use crate::gpu::slot_texture;
use crate::producer::linux::{MemfdAllocator, run};
use crate::tests::{CHILD, WAIT, assert_pattern, first_frame, gpu, launch, sink};

fn layout(width: u32, height: u32) -> Layout {
    Layout::new(PROFILE, Format::Bgra8, Size::new(width, height, 1.0), 3)
}

/// The launched app, when this binary runs as one.
#[test]
fn child_app() {
    if std::env::var_os(CHILD).is_some() {
        run();
    }
}

#[test]
fn a_launched_app_draws_into_the_hosts_buffers_and_its_frame_arrives_pixel_for_pixel() {
    let gpu = gpu();
    let (sink, shown) = sink();
    let backend =
        DmabufBackend::with_allocator(gpu.clone(), sink, Box::new(MemfdAllocator::default()));
    let base = tempfile::tempdir().unwrap();
    let hub = Hub::new(
        HubConfig {
            base_dir: base.path().to_owned(),
            profiles: crate::profiles(crate::Settings::default()),
        },
        Seams::default(),
    );
    let view = hub
        .open(
            ViewConfig::new(Size::new(40, 24, 2.0)),
            vec![Box::new(backend)],
        )
        .unwrap();
    let mut child = launch("dmabuf::tests::child_app", view.env());
    first_frame(&view);
    let (texture, damage) = shown.recv_timeout(WAIT).unwrap();
    assert_eq!(damage, None);
    assert_eq!((texture.width(), texture.height()), (40, 24));
    assert_pattern(&gpu, &texture, 1);
    assert!(child.wait().unwrap().success());
}

#[test]
fn each_generation_announces_its_layout_and_hands_over_its_fds_once() {
    let (sink, _shown) = sink();
    let mut backend =
        DmabufBackend::with_allocator(gpu(), sink, Box::new(MemfdAllocator::default()));
    assert_eq!(backend.profile(), PROFILE);
    let extra = backend.create(1, &layout(10, 4)).unwrap();
    assert_eq!(extra["fourcc"], FOURCC_ARGB8888);
    assert_eq!(extra["modifier"], MODIFIER_LINEAR);
    assert_eq!(extra["strides"], serde_json::json!([40, 40, 40]));
    assert_eq!(extra["offsets"], serde_json::json!([0, 0, 0]));
    assert!(format!("{backend:?}").contains("DmabufBackend"));
    assert_eq!(backend.take_handles().len(), 3);
    assert!(backend.take_handles().is_empty());
    backend.frame(2, None).unwrap();
    assert!(backend.frame(3, None).is_err());
}

/// Slots from a memfd allocator, without its CPU upload.
struct NoUpload(MemfdAllocator);

impl Allocator for NoUpload {
    fn allocate(&mut self, gpu: &Gpu, width: u32, height: u32) -> Result<Dmabuf, String> {
        self.0.allocate(gpu, width, height)
    }
}

#[test]
fn an_allocator_needs_nothing_before_a_frame_by_default() {
    let gpu = gpu();
    let foreign = slot_texture(&gpu.device, 2, 2);
    let mut plain = NoUpload(MemfdAllocator::default());
    assert!(plain.before_frame(&gpu, &foreign).is_ok());
    // A texture the memfd allocator didn't make is left alone.
    let mut memfd = MemfdAllocator::default();
    memfd.allocate(&gpu, 2, 2).unwrap();
    assert!(memfd.before_frame(&gpu, &foreign).is_ok());
}

#[test]
fn vulkan_export_either_exports_or_says_why() {
    let gpu = gpu();
    match export_dmabuf(&gpu.device, 16, 8) {
        Ok(slot) => {
            assert!(slot.stride >= 64, "{slot:?}");
            assert_eq!(slot.modifier, MODIFIER_LINEAR);
        }
        Err(error) => assert!(error.contains("can't export"), "{error}"),
    }
    // The backend's own allocator is the same export, so on a driver that
    // can't, the session falls back to `file`.
    let (sink, _shown) = sink();
    let mut backend = DmabufBackend::new(gpu, sink);
    match backend.create(1, &layout(16, 8)) {
        Ok(extra) => assert_eq!(extra["strides"].as_array().map(Vec::len), Some(3)),
        Err(error) => assert!(error.contains("can't export"), "{error}"),
    }
}
