//! `polywright surface-test [--size WxH] [--frames N] [--echo] [--limits]
//! [--profile NAME] [--png FILE] -- <argv>`: run an app under a test host
//! and check its app view client against the protocol (pipeui-surface's
//! conformance harness).
//!
//! It prints the report: each check, the first problem and how to fix it.
//! With `--png` it saves the last frame. It succeeds only when every check
//! passes, which is what an agent that wrote the client looks for. The app
//! is started through [`polywright_core::process`], in a process group of
//! its own that is stopped when the checks end.
//!
//! `--profile` picks how frames travel: `file` (the default, and what
//! every client must do), or this platform's GPU profile (`iosurface`,
//! `dmabuf` or `dxgi`), which the test host offers on a GPU of its own and
//! the app must be welcomed on; its last frame is read back from the GPU.

use std::ffi::OsStr;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::Child;
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::Context;
use pipeui_surface::conformance::{self, AppProcess, GpuProfile, Options};
use pipeui_surface::proto::Rect;
use pipeui_surface::{Hub, HubConfig, Seams, Size};
use pipeui_sys::{Gpu, GpuSink, Launched, Settings, wgpu};
use polywright_core::process;

/// The profiles `--profile` takes.
pub const PROFILES: [&str; 4] = ["file", "iosurface", "dmabuf", "dxgi"];

/// Starts the app: its program and arguments, and the variables the test
/// host adds. The binary passes [`spawn_app`]; tests pass a fake app.
pub type SpawnApp = dyn Fn(&[String], &[(String, String)]) -> io::Result<Box<dyn AppProcess>>;

/// The size `--size` takes: `WxH` in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ViewSize {
    /// Across.
    pub width: u32,
    /// Down.
    pub height: u32,
}

impl ViewSize {
    /// Parse `WxH`, such as `800x600`.
    pub fn parse(text: &str) -> Result<Self, String> {
        let bad = || format!("{text:?} is not a size; write it as WxH, such as 800x600");
        let (width, height) = text.split_once('x').ok_or_else(bad)?;
        let side = |side: &str| side.parse::<u32>().ok().filter(|n| *n > 0).ok_or_else(bad);
        Ok(Self {
            width: side(width)?,
            height: side(height)?,
        })
    }
}

/// What `surface-test` was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// The initial size.
    pub size: ViewSize,
    /// How many frames to wait for.
    pub frames: u32,
    /// Whether the app echoes input on an `echo` out port.
    pub echo: bool,
    /// Whether to check the largest frame too.
    pub limits: bool,
    /// How frames travel: `file`, or this platform's GPU profile.
    pub profile: String,
    /// Where to save the last frame.
    pub png: Option<PathBuf>,
    /// The app's program and arguments.
    pub argv: Vec<String>,
}

/// Keeps the newest texture a GPU profile was handed.
struct Newest(Arc<Mutex<Option<wgpu::Texture>>>);

impl GpuSink for Newest {
    fn frame(&mut self, texture: &wgpu::Texture, _damage: Option<&[Rect]>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(texture.clone());
    }
}

/// A GPU profile under test, and the app it answers.
struct UnderTest {
    /// The profile.
    gpu: GpuProfile,
    /// The app, once launched.
    app: Arc<Launched>,
}

/// `profile`'s backend on a GPU of the test host's own, when it is this
/// platform's.
fn gpu_profile(profile: &str, gpu: Option<Gpu>) -> anyhow::Result<UnderTest> {
    // An explicit `--profile dxgi` is the setting that turns it on.
    let settings = Settings { dxgi: true };
    let platform = pipeui_sys::profiles(settings);
    if !platform.iter().any(|offered| offered == profile) {
        let here = platform.join(" or ");
        anyhow::bail!("the {profile} profile isn't on this platform: test {here}");
    }
    let gpu = gpu.with_context(|| {
        format!("this machine has no GPU adapter to test the {profile} profile on; test file")
    })?;
    let newest = Arc::new(Mutex::new(None));
    let app = Arc::new(Launched::default());
    let sink = Box::new(Newest(Arc::clone(&newest)));
    let made = pipeui_sys::platform_backend(settings, gpu.clone(), sink, Arc::clone(&app));
    let last_frame = Box::new(move || {
        let texture = newest
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        texture.and_then(|texture| pipeui_sys::read_rgba(&gpu, &texture).ok())
    });
    let unable = format!("this GPU can't do the {profile} profile; test file");
    made.map_err(anyhow::Error::msg)
        .and_then(|backend| backend.context(unable))
        .map(|backend| UnderTest {
            gpu: GpuProfile {
                backend,
                last_frame,
            },
            app,
        })
}

/// Run the checks against the app `spawn` starts, print the report to
/// `out`, save the last frame when asked, and fail unless every check
/// passed.
pub fn run(request: &Request, spawn: &SpawnApp, out: &mut dyn Write) -> anyhow::Result<()> {
    run_on(request, spawn, out, &Gpu::headless)
}

/// [`run`], a GPU profile on the GPU `gpu` gives.
pub fn run_on(
    request: &Request,
    spawn: &SpawnApp,
    out: &mut dyn Write,
    gpu: &dyn Fn() -> Option<Gpu>,
) -> anyhow::Result<()> {
    let profile = request.profile.as_str();
    let under = match profile {
        "file" => None,
        gpu_name => Some(gpu_profile(gpu_name, gpu())?),
    };
    let mut profiles = vec![profile.to_owned(), "file".to_owned()];
    profiles.dedup();
    let config = HubConfig {
        profiles,
        ..HubConfig::default()
    };
    let hub = Hub::new(config, Seams::default());
    let size = request.size;
    let options = Options {
        size: Size::new(size.width, size.height, 1.0),
        frames: request.frames,
        echo: request.echo,
        limits: request.limits,
        ..Options::default()
    };
    let (gpu, app) = under.map(|under| (under.gpu, under.app)).unzip();
    let launch = |env: &[(String, String)]| {
        let launched = spawn(&request.argv, env)?;
        let pid = launched.pid();
        app.iter().zip(pid).for_each(|(app, pid)| app.started(pid));
        Ok(launched)
    };
    let report = conformance::run_gpu(&hub, &launch, &options, gpu);
    write!(out, "{}", report.text())?;
    if let Some(path) = &request.png {
        match report.png() {
            Some(bytes) => {
                std::fs::write(path, bytes)?;
                writeln!(out, "The last frame is in {}.", path.display())?;
            }
            None => writeln!(out, "No frame arrived, so there is nothing to save.")?,
        }
    }
    if report.passed() {
        Ok(())
    } else {
        let program = request.argv.first().map_or("the app", String::as_str);
        anyhow::bail!("{program} failed the app view conformance test")
    }
}

/// Start `argv` with `env` added, in a process group of its own, its
/// output going where PolyWright's does.
pub fn spawn_app(argv: &[String], env: &[(String, String)]) -> io::Result<Box<dyn AppProcess>> {
    let Some((program, args)) = argv.split_first() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "no command to run",
        ));
    };
    let mut command = process::command(OsStr::new(program));
    command
        .args(args)
        .envs(env.iter().map(|(name, value)| (name, value)));
    process::group(&mut command);
    let child = command.spawn()?;
    Ok(Box::new(App(child)))
}

/// A running app.
struct App(Child);

impl AppProcess for App {
    /// Stop its group, and wait for it to go.
    fn kill(&mut self) {
        process::kill_group(self.0.id());
        let _ = self.0.wait();
    }

    fn pid(&self) -> Option<u32> {
        Some(self.0.id())
    }
}

#[cfg(test)]
#[path = "surface_test_tests.rs"]
pub(crate) mod tests;
