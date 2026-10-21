//! The conformance harness behind `surface-test`: run a client under a
//! test host, drive it through the protocol, and report each check, the
//! first problem with how to fix it, and the last frame.
//!
//! The checks, in order: `launch`, `handshake`, `frames`, `resize`,
//! `hide_show`, `input` (with `echo`, each input must come back on the
//! `echo` out port) and, when asked, `limits`, which resizes to the largest
//! frame. After the first failure the rest are skipped.
//!
//! On a GPU profile ([`run_gpu`]) the view offers that profile's backend,
//! `handshake` also checks the app was welcomed on it, and the last frame
//! is read back from the GPU.

mod report;

use std::io;
use std::time::{Duration, Instant};

pub use report::{Check, Outcome, Report, encode_png};

use crate::event::{Event, FrameReady, Status};
use crate::frames::{Backend, Canvas};
use crate::hub::{Hub, View, ViewConfig};
use crate::model::{MAX_SIDE, PortData, Ports, Size, Timing};
use crate::proto::{Button, Key, KeyKind, Pointer, PointerKind, Wheel, WheelUnit};
use crate::session::Input;

/// A launched app.
pub trait AppProcess: Send {
    /// Stop it.
    fn kill(&mut self);

    /// Its process id, when it is a process of its own: a GPU profile
    /// answers only the launched app and its descendants.
    fn pid(&self) -> Option<u32> {
        None
    }
}

/// A GPU profile under test: the backend the view offers, and how its
/// last frame is read back.
pub struct GpuProfile {
    /// The profile's backend.
    pub backend: Box<dyn Backend>,
    /// The last frame the backend was handed, read back from the GPU.
    pub last_frame: Box<dyn Fn() -> Option<Canvas>>,
}

/// Launches the app with the view's environment.
pub type Spawn<'a> = &'a dyn Fn(&[(String, String)]) -> io::Result<Box<dyn AppProcess>>;

/// The harness's settings.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// The initial size.
    pub size: Size,
    /// How many frames the `frames` check waits for.
    pub frames: u32,
    /// Whether the app echoes input on an `echo` out port.
    pub echo: bool,
    /// Whether to run the `limits` check.
    pub limits: bool,
    /// The size the `limits` check resizes to.
    pub limits_size: Size,
    /// How long the app has to connect and say hello.
    pub connect_timeout: Duration,
    /// How long each later step may take.
    pub step_timeout: Duration,
    /// How often the test host presents a frame, like a display.
    pub present_interval: Duration,
    /// The protocol's timers.
    pub timing: Timing,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            size: Size::new(800, 600, 1.0),
            frames: 120,
            echo: false,
            limits: false,
            limits_size: Size::new(MAX_SIDE, MAX_SIDE, 1.0),
            connect_timeout: Duration::from_secs(20),
            step_timeout: Duration::from_secs(5),
            present_interval: Duration::from_micros(8333),
            timing: Timing::default(),
        }
    }
}

/// A failed step: what happened and how to fix it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Failure {
    /// What happened.
    message: String,
    /// How to fix it.
    hint: String,
}

impl Failure {
    /// A failure.
    fn new(message: impl Into<String>, hint: &str) -> Self {
        Self {
            message: message.into(),
            hint: hint.to_owned(),
        }
    }
}

/// Run the checks against the app `spawn` launches, on `hub`, on the
/// `file` profile.
pub fn run(hub: &Hub, spawn: Spawn<'_>, options: &Options) -> Report {
    run_gpu(hub, spawn, options, None)
}

/// Run the checks on `gpu`'s profile, which `hub`'s profiles must put
/// first, or on `file` for `None`.
pub fn run_gpu(hub: &Hub, spawn: Spawn<'_>, options: &Options, gpu: Option<GpuProfile>) -> Report {
    let (backends, last_frame) = match gpu {
        Some(gpu) => (vec![gpu.backend], Some(gpu.last_frame)),
        None => (Vec::new(), None),
    };
    let profile = backends
        .first()
        .map_or("file", |backend| backend.profile())
        .to_owned();
    let mut config = ViewConfig::new(options.size);
    config.timing = options.timing;
    if options.echo {
        config.ports = Ports::default().output("echo", "application/json");
    }
    let mut report = Report::default();
    let view = match hub.open(config, backends) {
        Ok(view) => view,
        Err(error) => {
            report.fail(
                "launch",
                Failure::new(
                    format!("the test host could not open a view: {error}"),
                    "check that the temp folder is writable",
                ),
            );
            return report;
        }
    };
    let mut app = match spawn(view.env()) {
        Ok(app) => app,
        Err(error) => {
            report.fail(
                "launch",
                Failure::new(
                    format!("the app could not be started: {error}"),
                    "check the command and that it builds",
                ),
            );
            return report;
        }
    };
    report.pass("launch");
    let mut driver = Driver {
        view,
        options,
        profile,
        present: None,
        generation: 0,
    };
    let steps: [(&'static str, Step<'_>); 5] = [
        ("handshake", Driver::handshake),
        ("frames", Driver::frames),
        ("resize", Driver::resize),
        ("hide_show", Driver::hide_show),
        ("input", Driver::input),
    ];
    for (name, step) in steps {
        report.record(name, &mut || step(&mut driver));
    }
    if options.limits {
        report.record("limits", &mut || driver.limits());
    } else {
        report.skip("limits");
    }
    report.last_frame = match last_frame {
        Some(read) => read(),
        None => driver.last_frame(),
    };
    driver.view.close();
    app.kill();
    report
}

/// One check.
type Step<'a> = fn(&mut Driver<'a>) -> Result<(), Failure>;

/// Drives the view through the checks.
struct Driver<'a> {
    /// The view under test.
    view: View,
    /// The settings.
    options: &'a Options,
    /// The profile the app should be welcomed on.
    profile: String,
    /// The frame to present, and when.
    present: Option<(u64, Instant)>,
    /// The latest generation seen.
    generation: u64,
}

impl Driver<'_> {
    /// The app connects and is welcomed, on the profile under test.
    fn handshake(&mut self) -> Result<(), Failure> {
        let timeout = self.options.connect_timeout;
        let live =
            |event: &Event| matches!(event, Event::Descriptor(d) if d.status == Status::Live);
        let welcomed = self.wait(timeout, &live)?.ok_or_else(|| {
            Failure::new(
                format!("the app didn't connect and say hello within {timeout:?}"),
                "read PIPEUI_VIEW, connect to it and send hello as the first line",
            )
        })?;
        let want = &self.profile;
        match welcomed {
            Event::Descriptor(descriptor) if &descriptor.profile != want => Err(Failure::new(
                format!(
                    "the app was welcomed on the {} profile, not {want}",
                    descriptor.profile
                ),
                &format!(
                    "offer \"{want}\" in hello's profiles, and implement it as §4 says; \
                     or test the file profile with --profile file"
                ),
            )),
            _ => Ok(()),
        }
    }

    /// The app sends frames, one per `shown`.
    fn frames(&mut self) -> Result<(), Failure> {
        for count in 0..self.options.frames {
            let failure = Failure::new(
                format!("only {count} of {} frames arrived", self.options.frames),
                "render one frame per {\"t\":\"shown\"}: draw into a slot you own and send frame",
            );
            self.frame(&|_| true, failure)?;
        }
        Ok(())
    }

    /// The app follows a resize to a new generation.
    fn resize(&mut self) -> Result<(), Failure> {
        let size = self.options.size;
        let next = Size::new(
            (size.width * 3 / 4).max(1),
            (size.height * 3 / 4).max(1),
            size.scale,
        );
        self.resized(next, "after a resize")
    }

    /// The app sends a frame of `size`'s new generation.
    fn resized(&mut self, size: Size, when: &str) -> Result<(), Failure> {
        let old = self.generation;
        self.view.post_resize(size);
        self.frame(
            &|ready| {
                ready.generation > old
                    && ready.layout.width == size.width
                    && ready.layout.height == size.height
            },
            Failure::new(
                format!("no {}x{} frame arrived {when}", size.width, size.height),
                "on resize, map the new file and send frames tagged with the new generation",
            ),
        )
    }

    /// The app idles while hidden and resumes when shown.
    fn hide_show(&mut self) -> Result<(), Failure> {
        self.view.post_visible(false);
        self.quiet().and_then(|()| {
            self.view.post_visible(true);
            self.frame(
                &|_| true,
                Failure::new(
                    "no frame arrived after the view was shown again",
                    "keep waiting for release and shown while hidden, then carry on",
                ),
            )
        })
    }

    /// The app takes input, and echoes it when asked.
    fn input(&mut self) -> Result<(), Failure> {
        let pointer = |kind, button| {
            Input::Pointer(Pointer {
                kind,
                x: 10.5,
                y: 20.0,
                button,
                buttons: Vec::new(),
                mods: Vec::new(),
            })
        };
        let key = |kind| {
            Input::Key(Key {
                kind,
                code: "KeyA".to_owned(),
                repeat: false,
                mods: Vec::new(),
            })
        };
        let script = [
            Input::Focus(true),
            pointer(PointerKind::Move, None),
            pointer(PointerKind::Down, Some(Button::Left)),
            pointer(PointerKind::Up, Some(Button::Left)),
            Input::Wheel(Wheel {
                dx: 0.0,
                dy: -3.0,
                unit: WheelUnit::Lines,
                x: 10.5,
                y: 20.0,
                mods: Vec::new(),
            }),
            key(KeyKind::Down),
            key(KeyKind::Up),
            Input::Text("hé".to_owned()),
        ];
        script
            .into_iter()
            .try_for_each(|input| self.send_input(input))
            .and_then(|()| self.quiet())
    }

    /// Send one input, and with `echo` wait for it to come back.
    fn send_input(&mut self, input: Input) -> Result<(), Failure> {
        let expected = serde_json::to_value(input.clone().message()).unwrap_or_default();
        self.view.post_input(vec![input]);
        if !self.options.echo {
            return Ok(());
        }
        let kind = expected["t"].as_str().unwrap_or_default().to_owned();
        let echoed = |event: &Event| {
            matches!(event, Event::Emit { port, data: PortData::Json(data), .. }
                if port == "echo" && data == &expected)
        };
        self.wait(self.options.step_timeout, &echoed).and_then(|found| {
            found.map(drop).ok_or_else(|| {
                Failure::new(
                    format!("the {kind} input didn't come back on the echo port"),
                    "emit each input on the echo out port: {\"t\":\"emit\",\"name\":\"echo\",\"mime\":\"application/json\",\"data\":<the input message>}",
                )
            })
        })
    }

    /// The app handles the largest frame.
    fn limits(&mut self) -> Result<(), Failure> {
        let size = self.options.limits_size;
        self.resized(size, "at the largest size")
    }

    /// Wait for a frame `accept` takes, failing with `failure` on timeout.
    fn frame(
        &mut self,
        accept: &dyn Fn(&FrameReady) -> bool,
        failure: Failure,
    ) -> Result<(), Failure> {
        let timeout = self.options.step_timeout;
        let wanted = |event: &Event| matches!(event, Event::FrameReady(ready) if accept(ready));
        self.wait(timeout, &wanted)?.map(drop).ok_or(failure)
    }

    /// Run for a few presentation intervals, failing on any problem.
    fn quiet(&mut self) -> Result<(), Failure> {
        let period = self.options.present_interval * 3;
        self.wait(period, &|_| false).map(drop)
    }

    /// Wait up to `timeout` for an event `want` takes, presenting frames on
    /// the way: `None` on timeout. A problem or the end of the connection
    /// fails the wait.
    fn wait(
        &mut self,
        timeout: Duration,
        want: &dyn Fn(&Event) -> bool,
    ) -> Result<Option<Event>, Failure> {
        let deadline = Instant::now() + timeout;
        loop {
            let now = Instant::now();
            if let Some((seq, _)) = self.present.filter(|(_, at)| *at <= now) {
                self.view.post_presented(seq);
                self.present = None;
            }
            if now >= deadline {
                return Ok(None);
            }
            let until = self.present.map_or(deadline, |(_, at)| at.min(deadline));
            let Some(event) = self.view.wait_event(until.saturating_duration_since(now)) else {
                continue;
            };
            match &event {
                Event::FrameReady(ready) => {
                    self.generation = self.generation.max(ready.generation);
                    self.present = Some((ready.seq, now + self.options.present_interval));
                }
                Event::Error(problem) => {
                    return Err(Failure {
                        message: problem.message.clone(),
                        hint: problem.hint.clone(),
                    });
                }
                Event::Ended(reason) => {
                    return Err(Failure::new(
                        format!("the connection ended ({reason:?})"),
                        "keep the connection open until the host sends bye",
                    ));
                }
                _ => {}
            }
            if want(&event) {
                return Ok(Some(event));
            }
        }
    }

    /// The last frame the host copied.
    fn last_frame(&self) -> Option<crate::frames::Canvas> {
        let canvas = self.view.board().lock().clone();
        (canvas.width > 0).then_some(canvas)
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests;
