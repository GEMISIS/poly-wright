//! `polywright surface-test [--size WxH] [--frames N] [--echo] [--limits]
//! [--png FILE] -- <argv>`: run an app under a test host and check its app
//! view client against the protocol (pipeui-surface's conformance harness).
//!
//! It prints the report: each check, the first problem and how to fix it.
//! With `--png` it saves the last frame. It succeeds only when every check
//! passes, which is what an agent that wrote the client looks for. The app
//! is started through [`polywright_core::process`], in a process group of
//! its own that is stopped when the checks end.

use std::ffi::OsStr;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::Child;

use pipeui_surface::conformance::{self, AppProcess, Options};
use pipeui_surface::{Hub, HubConfig, Seams, Size};
use polywright_core::process;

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
    /// Where to save the last frame.
    pub png: Option<PathBuf>,
    /// The app's program and arguments.
    pub argv: Vec<String>,
}

/// Run the checks against the app `spawn` starts, print the report to
/// `out`, save the last frame when asked, and fail unless every check
/// passed.
pub fn run(request: &Request, spawn: &SpawnApp, out: &mut dyn Write) -> anyhow::Result<()> {
    let hub = Hub::new(HubConfig::default(), Seams::default());
    let size = request.size;
    let options = Options {
        size: Size::new(size.width, size.height, 1.0),
        frames: request.frames,
        echo: request.echo,
        limits: request.limits,
        ..Options::default()
    };
    let launch = |env: &[(String, String)]| spawn(&request.argv, env);
    let report = conformance::run(&hub, &launch, &options);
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
}

#[cfg(test)]
#[path = "surface_test_tests.rs"]
pub(crate) mod tests;
