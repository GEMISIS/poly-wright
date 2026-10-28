#![forbid(unsafe_code)]

use std::sync::{Arc, Mutex};

use pipeui_surface::model::Size;
use pipeui_surface::proto::Format;

use super::*;
use crate::tests::{gpu, sink};

/// What the fake was asked, and whether it fails.
#[derive(Debug, Default)]
struct Log {
    /// Each `create`'s size and names.
    created: Vec<(u32, u32, Vec<String>)>,
    /// Each slot read.
    read: Vec<u32>,
    /// Whether `create` fails.
    fail_create: bool,
    /// Whether `read` fails.
    fail_read: bool,
}

/// Shared textures in memory: each read returns a gradient, B = x, G = y.
#[derive(Debug, Default, Clone)]
struct FakeShared(Arc<Mutex<Log>>);

impl Shared for FakeShared {
    fn create(&mut self, width: u32, height: u32, names: &[String]) -> Result<(), String> {
        let mut log = self.0.lock().unwrap();
        log.created.push((width, height, names.to_vec()));
        if log.fail_create {
            return Err("the fake device was told to fail".to_owned());
        }
        Ok(())
    }

    fn read(&mut self, slot: u32, out: &mut Vec<u8>) -> Result<u32, String> {
        let mut log = self.0.lock().unwrap();
        log.read.push(slot);
        if log.fail_read {
            return Err("slot 0's keyed mutex wasn't released with key 1".to_owned());
        }
        let (width, height, _) = log.created.last().cloned().unwrap();
        // Rows padded to 256 bytes, as D3D11 staging maps often are.
        let pitch = 256;
        out.clear();
        for y in 0..height {
            let row: Vec<u8> = (0..width)
                .flat_map(|x| [x as u8, y as u8, slot as u8, 0xff])
                .collect();
            out.extend(&row);
            out.resize(out.len() + pitch - row.len(), 0);
        }
        Ok(pitch as u32)
    }
}

fn layout() -> Layout {
    Layout::new(DXGI, Format::Bgra8, Size::new(5, 3, 1.0), 2)
}

#[test]
fn each_generation_names_its_textures_and_frames_are_copied_out_and_blitted() {
    let gpu = gpu();
    let (sink, shown) = sink();
    let shared = FakeShared::default();
    let mut backend = DxgiBackend::with_shared(gpu.clone(), sink, Box::new(shared.clone()));
    assert_eq!(backend.profile(), DXGI);
    assert!(format!("{backend:?}").contains("DxgiBackend"));
    let extra = backend.create(1, &layout()).unwrap();
    let names: Vec<String> = serde_json::from_value(extra["names"].clone()).unwrap();
    assert_eq!(names.len(), 2);
    assert!(
        names[0].starts_with("pipeui-") && names[0].ends_with("-0"),
        "{names:?}"
    );
    assert_ne!(names[0], names[1]);

    backend.frame(1, None).unwrap();
    let (texture, _) = shown.try_recv().unwrap();
    let canvas = crate::read_rgba(&gpu, &texture).unwrap();
    assert_eq!(canvas.pixel(4, 2), Some([1, 2, 4, 0xff]));
    // A slot the generation doesn't have is the compositor's error.
    assert!(backend.frame(5, None).is_err());

    let log = Arc::clone(&shared.0);
    log.lock().unwrap().fail_read = true;
    let error = backend.frame(0, None).unwrap_err();
    assert!(error.contains("key 1"), "{error}");
    log.lock().unwrap().fail_create = true;
    assert!(backend.create(2, &layout()).is_err());
    assert_eq!(log.lock().unwrap().read, vec![1, 5, 0]);
}

/// The real D3D11 round trip. Untested: it has never run on Windows.
#[cfg(all(windows, feature = "test-support"))]
mod windows {
    use pipeui_surface::{Hub, HubConfig, Seams, ViewConfig};

    use super::*;
    use crate::tests::{CHILD, WAIT, assert_pattern, first_frame, launch};

    /// The launched app, when this binary runs as one.
    #[test]
    fn child_app() {
        if std::env::var_os(CHILD).is_some() {
            crate::producer::windows::run();
        }
    }

    #[test]
    #[ignore = "untested on real Windows: run with --ignored on a Windows machine"]
    fn a_launched_app_writes_the_named_textures_and_its_frame_arrives_pixel_for_pixel() {
        let gpu = gpu();
        let (sink, shown) = sink();
        let backend = DxgiBackend::new(gpu.clone(), sink).unwrap();
        let base = tempfile::tempdir().unwrap();
        let hub = Hub::new(
            HubConfig {
                base_dir: base.path().to_owned(),
                profiles: crate::profiles(crate::Settings { dxgi: true }),
            },
            Seams::default(),
        );
        let view = hub
            .open(
                ViewConfig::new(Size::new(40, 24, 2.0)),
                vec![Box::new(backend)],
            )
            .unwrap();
        let mut child = launch("dxgi::tests::windows::child_app", view.env());
        first_frame(&view);
        let (texture, _) = shown.recv_timeout(WAIT).unwrap();
        assert_pattern(&gpu, &texture, 1);
        assert!(child.wait().unwrap().success());
    }
}
