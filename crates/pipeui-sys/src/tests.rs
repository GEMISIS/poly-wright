//! The crate's shared test helpers, and [`profiles`]' tests.

#![forbid(unsafe_code)]

use std::sync::mpsc::{Receiver, Sender, channel};

use pipeui_surface::proto::Rect;

use super::*;

#[cfg(feature = "test-support")]
pub(crate) use round_trip::{CHILD, WAIT, assert_pattern, first_frame, launch};

/// A frame a [`ChannelSink`] was handed.
pub(crate) type Shown = (wgpu::Texture, Option<Vec<Rect>>);

/// A sink that passes each frame's texture to a channel.
pub(crate) struct ChannelSink(pub(crate) Sender<Shown>);

impl GpuSink for ChannelSink {
    fn frame(&mut self, texture: &wgpu::Texture, damage: Option<&[Rect]>) {
        let _ = self.0.send((texture.clone(), damage.map(<[Rect]>::to_vec)));
    }
}

/// The test GPU: Metal, Vulkan (lavapipe in the Linux container) or DX12.
pub(crate) fn gpu() -> Gpu {
    Gpu::headless().expect("a wgpu adapter")
}

/// A sink and what it receives.
pub(crate) fn sink() -> (Box<dyn GpuSink>, Receiver<Shown>) {
    let (tx, rx) = channel();
    (Box::new(ChannelSink(tx)), rx)
}

/// Round trips with a launched producer.
#[cfg(feature = "test-support")]
mod round_trip {
    use std::process::{Child, Command};
    use std::time::{Duration, Instant};

    use pipeui_surface::{Event, View};

    use crate::{Gpu, read_rgba};

    /// The variable that makes a test binary run a producer instead.
    pub(crate) const CHILD: &str = "PIPEUI_SYS_CHILD";

    /// How long a round trip may take.
    pub(crate) const WAIT: Duration = Duration::from_secs(20);

    /// Run this test binary's `test` as a launched app with `env`.
    pub(crate) fn launch(test: &str, env: &[(String, String)]) -> Child {
        Command::new(std::env::current_exe().unwrap())
            .args([test, "--exact", "--nocapture", "--test-threads=1"])
            .envs(env.iter().cloned())
            .env(CHILD, "1")
            .spawn()
            .unwrap()
    }

    /// Wait for the view's first frame.
    pub(crate) fn first_frame(view: &View) {
        let deadline = Instant::now() + WAIT;
        while Instant::now() < deadline {
            if let Some(Event::FrameReady(_)) = view.wait_event(Duration::from_millis(50)) {
                return;
            }
        }
        panic!("no frame within {WAIT:?}");
    }

    /// Check `texture` holds frame `seq`'s pattern, every pixel.
    pub(crate) fn assert_pattern(gpu: &Gpu, texture: &wgpu::Texture, seq: u64) {
        let canvas = read_rgba(gpu, texture).unwrap();
        assert_eq!(pipeui_surface::fake::decode_seq(&canvas), Some(seq));
        for y in 0..canvas.height {
            for x in 0..canvas.width {
                let want = pipeui_surface::fake::expected_pixel(x, y, seq);
                assert_eq!(canvas.pixel(x, y), Some(want), "pixel {x},{y}");
            }
        }
    }
}

#[test]
fn profiles_put_this_platforms_gpu_profile_first_and_gate_dxgi() {
    let on = Settings { dxgi: true };
    #[cfg(target_os = "macos")]
    let want = (vec!["iosurface", "file"], vec!["iosurface", "file"]);
    #[cfg(target_os = "linux")]
    let want = (vec!["dmabuf", "file"], vec!["dmabuf", "file"]);
    #[cfg(windows)]
    let want = (vec!["file"], vec!["dxgi", "file"]);
    assert_eq!(profiles(Settings::default()), want.0);
    assert_eq!(profiles(on), want.1);
}
