//! Running a `command` item's process: started through
//! [`polywright_core::process`] in a process group of its own (never a
//! shell; stdin closed; the environment inherited plus the command's own
//! variables), its output kept (each stream, and their end together as its
//! log, handed over as it goes at most once per [`PACE`]), and stopped
//! group-wide on a cancel or past its time limit. A `#!` script the command
//! names by its path runs through the interpreter it names
//! ([`through_interpreter`]), executable or not.
//!
//! Whether a run may start at all (the project's autonomy rules and "Always
//! allow") is decided before this, in [`super::runs`].

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use panel_spec::RunStep;
use polywright_core::command::{CommandSpec, Finished, RunOutput, RunStatus, Stream};
use polywright_core::{ActivityOutcome, process, programs, project_file};
use tokio::io::{AsyncRead, AsyncReadExt};

use super::jobs::Jobs;

/// How many bytes one read of a command's output takes at most.
const CHUNK: usize = 8 * 1024;

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Exit {
    /// Its exit code, when it exited (a signal leaves none).
    pub(crate) code: Option<i32>,
    /// Whether it succeeded: exit 0, not stopped.
    pub(crate) success: bool,
    /// Whether the user stopped it.
    pub(crate) cancelled: bool,
    /// Whether it ran past its time limit.
    pub(crate) timed_out: bool,
    /// How long it ran.
    pub(crate) duration_ms: u64,
}

impl Exit {
    /// Where the run stands now that it ended.
    pub(crate) fn status(&self) -> RunStatus {
        if self.success {
            RunStatus::Succeeded
        } else if self.cancelled {
            RunStatus::Cancelled
        } else if self.timed_out {
            RunStatus::TimedOut
        } else {
            RunStatus::Failed
        }
    }
}

/// What a run said ([`Finished`]): the end of each stream, its log (the
/// last of what it handed over while it went) and its error lines.
pub(crate) type Output = Finished;

/// A run's handle: stopping it stops the whole group of the process going
/// now, and starts none after it.
#[derive(Debug)]
pub(crate) struct Stop {
    /// Whether it was cancelled.
    cancelled: AtomicBool,
    /// The process group going now: the step before the command, or the
    /// command.
    pid: AtomicU32,
}

impl Stop {
    /// The process group `pid` is the one going now; stopped already, it
    /// stops at once.
    fn going(&self, pid: u32) {
        self.pid.store(pid, Ordering::SeqCst);
        if self.cancelled.load(Ordering::SeqCst) {
            process::kill_group(pid);
        }
    }

    /// Stop it (once).
    pub(crate) fn cancel(&self) {
        if !self.cancelled.swap(true, Ordering::SeqCst) {
            process::kill_group(self.pid.load(Ordering::SeqCst));
        }
    }
}

/// What a run runs, in order: each step `spec` declares before it (in
/// its folder, with its variables), then `spec` itself.
fn steps(spec: &CommandSpec) -> Vec<CommandSpec> {
    let before = spec.before.iter().map(|argv| CommandSpec {
        argv: argv.clone(),
        before: Vec::new(),
        ..spec.clone()
    });
    before.chain([spec.clone()]).collect()
}

/// What to do once a run ends.
pub(crate) type Done = Box<dyn FnOnce(Exit, Output) + Send>;

/// The most often a run hands over what it printed while it goes: about
/// four times a second.
pub(crate) const PACE: Duration = Duration::from_millis(250);

/// What a run says while it goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Heard {
    /// It started a step of a command with steps before it: one of them,
    /// or the command itself.
    Step(RunStep),
    /// What it has printed so far ([`polywright_core::command::LogTail::text`]).
    Output(String),
}

/// What hears a run while it goes, on the run's own job.
pub(crate) type Hear = Box<dyn FnMut(Heard) + Send>;

/// When a run hands over what it printed: only when it printed more since
/// it last did, and at most once per [`PACE`].
#[derive(Debug, Default)]
pub(crate) struct Pacer {
    /// The log's [`polywright_core::command::LogTail::changes`] when it was last handed over.
    sent: u64,
    /// When it was last handed over.
    at: Option<Instant>,
}

impl Pacer {
    /// Whether a log that changed `changes` times goes out `now`.
    pub(crate) fn due(&self, changes: u64, now: Instant) -> bool {
        self.changed(changes)
            && self
                .at
                .is_none_or(|at| now.saturating_duration_since(at) >= PACE)
    }

    /// Whether a log that changed `changes` times says more than the one
    /// last handed over.
    pub(crate) fn changed(&self, changes: u64) -> bool {
        changes != self.sent
    }

    /// The log, changed `changes` times, went out `now`.
    pub(crate) fn sent(&mut self, changes: u64, now: Instant) {
        self.sent = changes;
        self.at = Some(now);
    }
}

/// What a run said so far, bounded however much it says ([`RunOutput`]).
type Said = RunOutput;

/// What `said` keeps, to add to.
fn lock_said(said: &Mutex<Said>) -> std::sync::MutexGuard<'_, Said> {
    said.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Who hears a run while it goes, and when it last told them.
struct Teller {
    /// What hears it.
    hear: Hear,
    /// When its log goes out.
    pacer: Pacer,
}

impl Teller {
    /// Step `at` of `of`, which runs `spec`, starts: said when the command
    /// has steps before it.
    fn step(&mut self, at: usize, of: usize, spec: &CommandSpec) {
        if of > 1 {
            let argv = spec.argv.join(" ");
            (self.hear)(Heard::Step(RunStep { at, of, argv }));
        }
    }

    /// Hand `said`'s log over `now` when the pacer says so.
    fn tick(&mut self, said: &Mutex<Said>, now: Instant) {
        let text = {
            let said = lock_said(said);
            let changes = said.log().changes();
            if !self.pacer.due(changes, now) {
                return;
            }
            self.pacer.sent(changes, now);
            said.log().text()
        };
        (self.hear)(Heard::Output(text));
    }

    /// The run ended: hand `said`'s log over once more, when it says more
    /// than the last that went.
    fn last(&mut self, said: &Mutex<Said>) {
        let text = {
            let said = lock_said(said);
            let changes = said.log().changes();
            if !self.pacer.changed(changes) {
                return;
            }
            self.pacer.sent(changes, Instant::now());
            said.log().text()
        };
        (self.hear)(Heard::Output(text));
    }
}

/// Start `spec`'s process in the project at `root` (its program found as
/// [`resolved`] finds it, in `apps`' install folders too), awaited on `jobs`;
/// `hear` hears which step it is on as each starts and what it has printed
/// so far, at most once per [`PACE`] and once more as it ends, and `done`
/// hears how it ended and what it said. Returns its handle, or why it could
/// not start.
pub(crate) fn start(
    root: &Path,
    apps: &[PathBuf],
    spec: &CommandSpec,
    jobs: &Jobs,
    hear: Hear,
    done: Done,
) -> Result<Arc<Stop>, String> {
    let started = Instant::now();
    let mut steps = steps(spec).into_iter();
    let count = steps.len();
    let first = steps.next().expect("a run has its command");
    let child = spawn(root, apps, &first, jobs.runtime())?;
    let pid = child.id().expect("a child that just started has an id");
    let stop = Arc::new(Stop {
        cancelled: AtomicBool::new(false),
        pid: AtomicU32::new(pid),
    });
    let runtime = jobs.runtime().clone();
    let timeout = spec.timeout_s.map(Duration::from_secs);
    let stopping = Arc::clone(&stop);
    let (root, apps) = (root.to_path_buf(), apps.to_vec());
    let job_runtime = jobs.runtime().clone();
    let fails_on = spec.fails_on.clone();
    jobs.run("running a panel's command", move || {
        let said = Mutex::new(Said::new(&fails_on));
        let mut teller = Teller {
            hear,
            pacer: Pacer::default(),
        };
        let exit = runtime.block_on(async {
            let limit = started + timeout.unwrap_or(Duration::from_secs(u64::from(u32::MAX)));
            let mut child = child;
            let mut step = first;
            let mut at = 1;
            teller.step(at, count, &step);
            loop {
                let exit = waited(&mut child, &said, &mut teller, limit, &stopping, started).await;
                lock_said(&said).step_ended();
                let last = steps.len() == 0;
                if !exit.success || last {
                    // A step before the command that failed says which.
                    if !exit.success && !last && !exit.cancelled {
                        let line = format!(
                            "error: `{}`, run before the command, failed\n",
                            step.argv.join(" ")
                        );
                        lock_said(&said).push(Stream::Err, line.as_bytes());
                    }
                    break exit;
                }
                step = steps.next().expect("a step is left");
                match spawn(&root, &apps, &step, &job_runtime) {
                    Ok(next) => {
                        let pid = next.id().expect("a child that just started has an id");
                        stopping.going(pid);
                        child = next;
                        at += 1;
                        teller.step(at, count, &step);
                    }
                    Err(why) => {
                        let line = format!("error: {why}\n");
                        lock_said(&said).push(Stream::Err, line.as_bytes());
                        break Exit {
                            code: None,
                            success: false,
                            cancelled: false,
                            timed_out: false,
                            duration_ms: started.elapsed().as_millis() as u64,
                        };
                    }
                }
            }
        });
        // What it ended with is what it hands over last.
        let output = lock_said(&said).finish(!exit.success);
        teller.last(&said);
        done(exit, output);
    });
    Ok(stop)
}

/// Where `spec` runs in the project at `root`, and the argv it runs
/// there ([`through_interpreter`]): a program named bare that isn't on
/// its `PATH` but is installed in one of `apps` runs from there
/// ([`programs::installed`]); or why it can't.
fn resolved(
    root: &Path,
    apps: &[PathBuf],
    spec: &CommandSpec,
) -> Result<(PathBuf, Vec<String>), String> {
    let cwd = match &spec.cwd {
        Some(cwd) => project_file::contained(root, cwd)?,
        None => root.to_path_buf(),
    };
    let mut argv = through_interpreter(&cwd, &spec.argv);
    let Some(program) = argv.first_mut() else {
        return Err(format!("the command {:?} names no program", spec.label()));
    };
    let found = match program.contains('/') || on_path(spec, program) {
        true => None,
        false => programs::installed(program, apps),
    };
    if let Some(found) = found {
        *program = found.display().to_string();
    }
    Ok((cwd, argv))
}

/// Whether `program` is on `spec`'s `PATH`: the command's own, else
/// PolyWright's.
fn on_path(spec: &CommandSpec, program: &str) -> bool {
    let path = spec
        .env
        .get("PATH")
        .map(OsString::from)
        .or_else(|| std::env::var_os("PATH"))
        .unwrap_or_default();
    let path: Vec<PathBuf> = std::env::split_paths(&path).collect();
    programs::on_path(program, &path).is_some()
}

/// Why `spec` can't start in the project at `root`, looked at without
/// running anything: the program it names isn't installed (not on its
/// `PATH`, nor installed in one of `apps`), or isn't there (named by its
/// path, from the folder it runs in: [`NOT_THERE_YET`], as a build may
/// make it), or it names none; `None` when it is there.
pub(crate) fn unavailable(root: &Path, apps: &[PathBuf], spec: &CommandSpec) -> Option<String> {
    let (cwd, argv) = match resolved(root, apps, spec) {
        Ok(found) => found,
        Err(why) => return Some(why),
    };
    let program = &argv[0];
    if program.contains('/') {
        let there = programs::runnable(&cwd.join(program));
        return (!there).then(|| format!("{program} {NOT_THERE_YET}"));
    }
    (!on_path(spec, program)).then(|| format!("{program} isn't installed"))
}

/// What is said of a program named by its path that isn't in the project:
/// one a build makes (`./build/game`) is there once the build ran.
pub(crate) const NOT_THERE_YET: &str = "isn't there yet";

/// `why` a command can't start ([`unavailable`]), with the command that
/// builds the project (`build`, its title) when its program isn't there
/// yet: the build may be what makes it. Never said as a fact: only the
/// project knows what its build makes.
pub(crate) fn with_build(why: String, build: Option<String>) -> String {
    match build {
        Some(title) if why.ends_with(NOT_THERE_YET) => {
            format!("{why}; if “{title}” makes it, press that first")
        }
        _ => why,
    }
}

/// Start `spec`'s process in the project at `root`.
fn spawn(
    root: &Path,
    apps: &[PathBuf],
    spec: &CommandSpec,
    runtime: &tokio::runtime::Handle,
) -> Result<tokio::process::Child, String> {
    let (cwd, argv) = resolved(root, apps, spec)?;
    let (program, args) = argv
        .split_first()
        .expect("a resolved command names a program");
    let mut std_command = process::command(OsStr::new(program));
    std_command
        .args(args)
        .current_dir(cwd)
        .envs(&spec.env)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    process::group(&mut std_command);
    let _entered = runtime.enter();
    tokio::process::Command::from(std_command)
        .spawn()
        .map_err(|error| format!("{program} couldn't start: {error}"))
}

/// `argv` as it runs in `cwd`: a script named by its path (it has a `/`)
/// that starts with `#!` runs through the interpreter that line names, as
/// the system would run it if it were marked executable. An agent writes a
/// script with no way to mark it so, and a command that names one would
/// otherwise fail with "permission denied". Anything else runs as it is.
pub(crate) fn through_interpreter(cwd: &Path, argv: &[String]) -> Vec<String> {
    let Some(program) = argv.first().filter(|program| program.contains('/')) else {
        return argv.to_vec();
    };
    let mut head = [0; 256];
    let read = std::fs::File::open(cwd.join(program))
        .and_then(|mut file| std::io::Read::read(&mut file, &mut head))
        .unwrap_or(0);
    let line = String::from_utf8_lossy(&head[..read]);
    let Some(shebang) = line.lines().next().and_then(|line| line.strip_prefix("#!")) else {
        return argv.to_vec();
    };
    let interpreter: Vec<String> = shebang.split_whitespace().map(str::to_owned).collect();
    match interpreter.is_empty() {
        true => argv.to_vec(),
        false => interpreter
            .into_iter()
            .chain(argv.iter().cloned())
            .collect(),
    }
}

/// How `child`, one step of a run that `started` then, ended: what it
/// says kept in `said` and handed to `teller` as it goes ([`Teller::tick`],
/// every [`PACE`] while it runs), stopped group-wide past `limit` (timed
/// out) or when `stop` was cancelled.
async fn waited(
    child: &mut tokio::process::Child,
    said: &Mutex<Said>,
    teller: &mut Teller,
    limit: Instant,
    stop: &Stop,
    started: Instant,
) -> Exit {
    let stdout = child.stdout.take().expect("stdout is piped");
    let stderr = child.stderr.take().expect("stderr is piped");
    let waiting = async {
        let (_, _, status) = tokio::join!(
            forward(stdout, Stream::Out, said),
            forward(stderr, Stream::Err, said),
            child.wait()
        );
        status.ok()
    };
    let mut waiting = std::pin::pin!(waiting);
    let mut ticks = tokio::time::interval(PACE);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let deadline = tokio::time::sleep(limit.saturating_duration_since(Instant::now()));
    let mut deadline = std::pin::pin!(deadline);
    let mut timed_out = false;
    // Handed over at its pace until its streams close: past its limit too,
    // while its group (or a process outside it holding them) drains.
    let status = loop {
        tokio::select! {
            status = waiting.as_mut() => break status,
            at = ticks.tick() => teller.tick(said, at.into_std()),
            () = deadline.as_mut(), if !timed_out => {
                timed_out = true;
                process::kill_group(stop.pid.load(Ordering::SeqCst));
            }
        }
    };
    let cancelled = stop.cancelled.load(Ordering::SeqCst);
    Exit {
        code: status.and_then(|status| status.code()),
        success: status.is_some_and(|status| status.success()) && !cancelled && !timed_out,
        cancelled,
        timed_out,
        duration_ms: started.elapsed().as_millis() as u64,
    }
}

/// Keep everything `reader`, the run's `stream`, gives in `into`, until it
/// ends.
async fn forward(mut reader: impl AsyncRead + Unpin, stream: Stream, into: &Mutex<Said>) {
    let mut buffer = vec![0; CHUNK];
    while let Ok(read @ 1..) = reader.read(&mut buffer).await {
        lock_said(into).push(stream, &buffer[..read]);
    }
}

/// How a run's activity ended.
pub(crate) fn outcome(exit: &Exit) -> ActivityOutcome {
    if exit.success {
        ActivityOutcome::Succeeded
    } else if exit.cancelled {
        ActivityOutcome::Cancelled
    } else if exit.timed_out {
        ActivityOutcome::Failed {
            message: "it ran past its time limit".to_owned(),
        }
    } else {
        let message = match exit.code {
            Some(code) => format!("it exited with code {code}"),
            None => "a signal ended it".to_owned(),
        };
        ActivityOutcome::Failed { message }
    }
}

#[cfg(test)]
mod tests;
