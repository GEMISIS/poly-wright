#![forbid(unsafe_code)]

use std::os::fd::AsRawFd;

use pipeui_surface::model::Size;
use pipeui_surface::proto::Format;
use pipeui_surface::{Hub, HubConfig, Seams, ViewConfig};
use rustix::io::fcntl_dupfd_cloexec;
use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};

use super::*;
use crate::producer::linux::run;
use crate::tests::{CHILD, WAIT, assert_pattern, first_frame, gpu, launch, sink};

/// What a failed export says first.
const CANT: &str = "the Vulkan driver can't export a 16x8 linear B8G8R8A8 image as a DMA-BUF";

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
fn a_launched_app_draws_into_the_hosts_dmabufs_and_its_frame_arrives_pixel_for_pixel() {
    let gpu = gpu();
    let (sink, shown) = sink();
    let backend = DmabufBackend::new(gpu.clone(), sink);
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
    // The app maps the fd and brackets its writes with DMA_BUF_IOCTL_SYNC,
    // which only a real DMA-BUF accepts.
    let mut child = launch("dmabuf::tests::child_app", view.env());
    first_frame(&view);
    let (texture, damage) = shown.recv_timeout(WAIT).unwrap();
    assert_eq!(damage, None);
    assert_eq!((texture.width(), texture.height()), (40, 24));
    assert_pattern(&gpu, &texture, 1);
    assert!(child.wait().unwrap().success());
}

#[test]
fn the_driver_exports_a_linear_bgra_image_and_reports_its_layout() {
    let gpu = gpu();
    let slot = export_dmabuf(&gpu.device, 16, 8)
        .expect("the Vulkan driver exports a DMA-BUF (lavapipe needs /dev/udmabuf)");
    assert!(slot.stride >= 16 * 4, "{slot:?}");
    assert_eq!(slot.offset, 0);
    assert_eq!(slot.modifier, MODIFIER_LINEAR);
    assert_eq!(
        (slot.texture.width(), slot.texture.height()),
        (16, 8),
        "{slot:?}"
    );
    assert_eq!(slot.texture.format(), SLOT_FORMAT);
}

#[test]
fn each_generation_announces_its_layout_and_hands_over_its_fds_once() {
    let (sink, _shown) = sink();
    let mut backend = DmabufBackend::new(gpu(), sink);
    assert_eq!(backend.profile(), PROFILE);
    let extra = backend.create(1, &layout(10, 4)).unwrap();
    assert_eq!(extra["fourcc"], FOURCC_ARGB8888);
    assert_eq!(extra["modifier"], MODIFIER_LINEAR);
    let strides = extra["strides"].as_array().unwrap();
    assert_eq!(strides.len(), 3);
    assert!(
        strides.iter().all(|stride| stride == &strides[0]),
        "{extra:?}"
    );
    assert!(strides[0].as_u64().unwrap() >= 40, "{extra:?}");
    assert_eq!(extra["offsets"], serde_json::json!([0, 0, 0]));
    assert!(format!("{backend:?}").contains("DmabufBackend"));
    assert_eq!(backend.take_handles().len(), 3);
    assert!(backend.take_handles().is_empty());
    backend.frame(2, None).unwrap();
    assert!(backend.frame(3, None).is_err());
}

/// Export, and a backend's slots, with every fd number taken: any driver
/// needs a new fd to hand out a DMA-BUF, so both fail and say why. Run in
/// a launched child, since the limit is the whole process's.
#[test]
fn child_without_fds() {
    if std::env::var_os(CHILD).is_some() {
        let gpu = gpu();
        let (sink, _shown) = sink();
        let mut backend = DmabufBackend::new(gpu.clone(), sink);
        let limit = getrlimit(Resource::Nofile);
        // Every fd below the lowest free one is open, so a soft limit there
        // leaves none.
        let free = fcntl_dupfd_cloexec(std::io::stdin(), 0).unwrap();
        let none = Rlimit {
            current: u64::try_from(free.as_raw_fd()).ok(),
            maximum: limit.maximum,
        };
        drop(free);
        setrlimit(Resource::Nofile, none).unwrap();
        let exported = export_dmabuf(&gpu.device, 16, 8);
        let created = backend.create(1, &layout(16, 8));
        // Restored before anything else opens a file, coverage's included.
        setrlimit(Resource::Nofile, limit).unwrap();
        let error = exported.unwrap_err();
        assert!(error.starts_with(CANT), "{error}");
        assert!(
            error.contains("external DMA-BUF memory enabled: true"),
            "{error}"
        );
        assert!(created.unwrap_err().contains("can't export"));
        assert!(backend.take_handles().is_empty());
    }
}

#[test]
fn without_a_free_fd_export_fails_and_says_why() {
    let mut child = launch("dmabuf::tests::child_without_fds", &[]);
    assert!(child.wait().unwrap().success());
}
