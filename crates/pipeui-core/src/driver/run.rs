//! The driver's thread: its inboxes, its engines, and the effects it
//! carries out through the ports.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::{Receiver, Select, Sender, TryRecvError};

use super::present::Coalescer;
use super::{Control, DATA_CAPACITY, DriverEvent, DriverSink, PRESENT_INTERVAL_MS, Ports};
use crate::builtins;
use crate::diag::{Code, Diagnostic, Report};
use crate::doc::TransformEngine;
use crate::engine::{Effect, Engine, EngineMode, Input, RunId, RunIds};
use crate::host::{
    Approval, ApprovalAnswer, ApprovalRequest, CancelToken, ChangeSink, HostCall, HostOutput,
    Named, PortError, ResolvedCommand, RunHandle, StreamEvent, StreamSink, Subscription,
    SurfaceEvent, SurfaceRequest, SurfaceSink, Transform, TransformError, TransformErrorKind,
};

/// How many data entries one turn of the loop handles before it looks at
/// the control inbox again.
const DATA_BATCH: usize = 256;

/// What a user's denial says.
pub(super) const DENIED: &str = "denied by the user";

/// A result coming back to the driver's thread.
pub(super) enum Data {
    /// An input for a panel's engine.
    Input(String, Input),
    /// A transform was prepared, or couldn't be: panel, node, result.
    Prepared(String, String, Result<Box<dyn Transform>, TransformError>),
    /// A transform call finished: panel, node, run, the transform back, and
    /// what it returned.
    Ran(
        String,
        String,
        RunId,
        Option<Box<dyn Transform>>,
        Result<Vec<Named>, TransformError>,
    ),
    /// A command's process started, or didn't.
    Spawned(String, RunId, Result<Box<dyn RunHandle>, PortError>),
    /// A port failed where no input reports it: panel, message.
    Problem(String, String),
}

/// A job for the spawner: what it sends back, if anything.
type Job = Box<dyn FnOnce() -> Option<Data> + Send>;

/// What an approved request does.
#[derive(Debug, Clone)]
enum Approved {
    /// Spawn the command, opening its live view first when it has one.
    Spawn(Option<SurfaceRequest>),
    /// Hand the value to the host sink.
    Host(HostCall, Named),
}

/// One open panel.
struct Panel {
    /// Its engine.
    engine: Engine,
    /// When its engine next wants a tick.
    timer: Option<u64>,
    /// Updates waiting to be presented.
    present: Coalescer,
    /// When its updates were last presented.
    flushed: Option<u64>,
    /// Diagnostics waiting to be reported.
    report: Report,
}

/// The driver's thread.
pub(super) struct Loop {
    /// The host's ports.
    ports: Ports,
    /// Where events go.
    sink: DriverSink,
    /// The control inbox.
    control: Receiver<Control>,
    /// The data inbox.
    data: Receiver<Data>,
    /// The data inbox's sending end, for jobs and callbacks.
    tx: Sender<Data>,
    /// Run ids for every engine.
    run_ids: RunIds,
    /// The open panels.
    panels: BTreeMap<String, Panel>,
    /// Running processes.
    runs: BTreeMap<RunId, Box<dyn RunHandle>>,
    /// Runs cancelled before their process was known to have started.
    cancelled: BTreeSet<RunId>,
    /// Runs that ended before their process was known to have started.
    exited: BTreeSet<RunId>,
    /// Runs waiting for the user, with their panel and what an approval
    /// does.
    approvals: BTreeMap<RunId, (String, ApprovalRequest, Approved)>,
    /// Live watches and host sources' subscriptions, by panel and node.
    watches: BTreeMap<(String, String), Box<dyn Subscription>>,
    /// Prepared transforms by panel and node; `None` while one runs.
    slots: BTreeMap<(String, String), Option<Box<dyn Transform>>>,
    /// Cancel tokens of running transform calls.
    tokens: BTreeMap<RunId, CancelToken>,
}

impl Loop {
    /// A loop over `control`, with its own data inbox.
    pub(super) fn new(ports: Ports, sink: DriverSink, control: Receiver<Control>) -> Self {
        let (tx, data) = crossbeam_channel::bounded(DATA_CAPACITY);
        Self {
            ports,
            sink,
            control,
            data,
            tx,
            run_ids: RunIds::new(),
            panels: BTreeMap::new(),
            runs: BTreeMap::new(),
            cancelled: BTreeSet::new(),
            exited: BTreeSet::new(),
            approvals: BTreeMap::new(),
            watches: BTreeMap::new(),
            slots: BTreeMap::new(),
            tokens: BTreeMap::new(),
        }
    }

    /// Run until shut down (or the [`super::Driver`] is dropped).
    pub(super) fn run(mut self) {
        loop {
            self.wait();
            if !self.drain_control() {
                break;
            }
            for _ in 0..DATA_BATCH {
                match self.data.try_recv() {
                    Ok(data) => self.on_data(data),
                    Err(_) => break,
                }
            }
            self.wake();
        }
        self.stop();
    }

    /// Sleep until an inbox has something or the next deadline.
    fn wait(&self) {
        let mut select = Select::new();
        select.recv(&self.control);
        select.recv(&self.data);
        match self.deadline() {
            Some(at) => {
                let ms = at.saturating_sub(self.ports.clock.now_ms());
                let _ = select.ready_timeout(Duration::from_millis(ms));
            }
            None => {
                select.ready();
            }
        }
    }

    /// Handle every control message waiting; `false` to stop.
    fn drain_control(&mut self) -> bool {
        loop {
            match self.control.try_recv() {
                Ok(Control::Shutdown) | Err(TryRecvError::Disconnected) => return false,
                Ok(control) => self.on_control(control),
                Err(TryRecvError::Empty) => return true,
            }
        }
    }

    /// Close every panel and stop every process.
    fn stop(&mut self) {
        let panels: Vec<String> = self.panels.keys().cloned().collect();
        for panel in panels {
            self.close_panel(&panel);
        }
        for handle in self.runs.values() {
            handle.cancel();
        }
    }

    /// The earliest timer or presentation due.
    fn deadline(&self) -> Option<u64> {
        self.panels
            .values()
            .flat_map(|panel| {
                let waiting = !panel.present.is_empty() || !panel.report.errors.is_empty();
                let flush = waiting.then(|| {
                    panel
                        .flushed
                        .map_or(0, |at| at.saturating_add(PRESENT_INTERVAL_MS))
                });
                [panel.timer, flush]
            })
            .flatten()
            .min()
    }

    /// Tick the engines whose timers are due, then present.
    fn wake(&mut self) {
        let now = self.ports.clock.now_ms();
        let mut due = Vec::new();
        for (id, panel) in &mut self.panels {
            if panel.timer.take_if(|at| *at <= now).is_some() {
                due.push(id.clone());
            }
        }
        for id in due {
            self.feed(&id, Input::Tick { now_ms: now });
        }
        self.present(now);
    }

    /// Send each panel's coalesced updates and diagnostics, at most every
    /// [`PRESENT_INTERVAL_MS`].
    fn present(&mut self, now: u64) {
        let mut events = Vec::new();
        for (id, panel) in &mut self.panels {
            let due = panel
                .flushed
                .is_none_or(|at| now >= at.saturating_add(PRESENT_INTERVAL_MS));
            if !due {
                continue;
            }
            if !panel.present.is_empty() {
                let updates = panel.present.take();
                panel.flushed = Some(now);
                events.push(DriverEvent::Updates {
                    panel: id.clone(),
                    updates,
                });
            }
            if !panel.report.errors.is_empty() {
                let report = std::mem::take(&mut panel.report);
                events.push(DriverEvent::Diagnostics {
                    panel: id.clone(),
                    report,
                });
            }
        }
        for event in events {
            (self.sink)(event);
        }
    }

    /// A control message.
    fn on_control(&mut self, control: Control) {
        match control {
            Control::Open {
                panel,
                compiled,
                mode,
            } => {
                self.close_panel(&panel);
                let engine = match mode {
                    EngineMode::Live => Engine::new(*compiled),
                    EngineMode::Preview => Engine::preview(*compiled),
                };
                let panel_state = Panel {
                    engine: engine.with_run_ids(self.run_ids.clone()),
                    timer: None,
                    present: Coalescer::default(),
                    flushed: None,
                    report: Report::new(),
                };
                self.panels.insert(panel.clone(), panel_state);
                self.feed(&panel, Input::Open);
            }
            Control::Reload { panel, compiled } => self.feed(&panel, Input::Reload(compiled)),
            Control::Close(panel) => self.close_panel(&panel),
            Control::Visible(panel, visible) => self.feed(&panel, Input::Visible(visible)),
            Control::Element(panel, event) => self.feed(&panel, Input::Element(event)),
            Control::Approve(panel, run, answer) => self.answer(&panel, run, answer),
            Control::Cancel(panel, node) => self.feed(&panel, Input::Cancel { node }),
            Control::Replay(panel) => {
                if let Some(state) = self.panels.get(&panel) {
                    let updates = state.engine.snapshot();
                    (self.sink)(DriverEvent::Updates { panel, updates });
                }
            }
            Control::Wake | Control::Shutdown => {}
        }
    }

    /// Stop a panel's engine (which drops its watches, runs and
    /// transforms) and forget it.
    fn close_panel(&mut self, panel: &str) {
        self.feed(panel, Input::Close);
        self.panels.remove(panel);
    }

    /// The user answered an approval (one `panel` is waiting for).
    fn answer(&mut self, panel: &str, run: RunId, answer: ApprovalAnswer) {
        let Entry::Occupied(entry) = self.approvals.entry(run) else {
            return;
        };
        if entry.get().0 != panel {
            return;
        }
        let (panel, request, approved) = entry.remove();
        let closed = DriverEvent::ApprovalClosed {
            panel: panel.clone(),
            run,
        };
        (self.sink)(closed);
        if answer == ApprovalAnswer::Deny {
            let reason = DENIED.to_owned();
            return self.feed(
                &panel,
                Input::Approval {
                    run,
                    approval: Approval::Deny { reason },
                },
            );
        }
        if answer == ApprovalAnswer::AlwaysAllow
            && request.can_remember()
            && let Err(error) = self.ports.runner.remember(&request)
        {
            self.problem(&panel, error.message);
        }
        self.feed(
            &panel,
            Input::Approval {
                run,
                approval: Approval::Allow,
            },
        );
        self.proceed(&panel, run, request.command, approved);
    }

    /// Do what an allowed request asked: spawn its command, or hand its
    /// value to its host sink.
    fn proceed(&self, panel: &str, run: RunId, command: ResolvedCommand, approved: Approved) {
        match approved {
            Approved::Spawn(surface) => self.spawn(panel, run, command, surface),
            Approved::Host(call, input) => self.host_send(panel, run, call, input),
        }
    }

    /// Hand `input` to the host sink `call` in a job; what it returns
    /// comes back as [`Input::HostDone`].
    fn host_send(&self, panel: &str, run: RunId, call: HostCall, input: Named) {
        let host = self.ports.host.clone();
        let panel = panel.to_owned();
        self.job(
            "pipeui host",
            Box::new(move || {
                let result = host.send(&call, &input);
                Some(Data::Input(panel, Input::HostDone { run, result }))
            }),
        );
    }

    /// Something came back on the data inbox.
    fn on_data(&mut self, data: Data) {
        match data {
            Data::Input(panel, input) => {
                if let Input::CommandExit { run, .. } = &input {
                    self.cancelled.remove(run);
                    if self.runs.remove(run).is_none() {
                        self.exited.insert(*run);
                    }
                }
                self.feed(&panel, input);
            }
            Data::Prepared(panel, node, result) => {
                if !self.panels.contains_key(&panel) {
                    return;
                }
                let error = match result {
                    Ok(transform) => {
                        self.slots
                            .insert((panel.clone(), node.clone()), Some(transform));
                        None
                    }
                    Err(error) => Some(error),
                };
                self.feed(&panel, Input::TransformReady { node, error });
            }
            Data::Ran(panel, node, run, transform, result) => {
                self.tokens.remove(&run);
                if let Some(slot) = self.slots.get_mut(&(panel.clone(), node))
                    && slot.is_none()
                {
                    *slot = transform;
                }
                self.feed(&panel, Input::TransformDone { run, result });
            }
            Data::Spawned(panel, run, result) => match result {
                Ok(handle) => {
                    if self.cancelled.remove(&run) {
                        handle.cancel();
                    }
                    if !self.exited.remove(&run) {
                        self.runs.insert(run, handle);
                    }
                }
                Err(error) => self.feed(&panel, Input::RunFailed { run, error }),
            },
            Data::Problem(panel, message) => self.problem(&panel, message),
        }
    }

    /// Record a port failure for `panel`'s next report.
    fn problem(&mut self, panel: &str, message: String) {
        if let Some(state) = self.panels.get_mut(panel) {
            state
                .report
                .error(Diagnostic::new(Code::Runtime, "", message));
        }
    }

    /// Give `panel`'s engine `input` (after a tick when the clock moved),
    /// and carry out what it asks.
    fn feed(&mut self, panel: &str, input: Input) {
        let Some(state) = self.panels.get_mut(panel) else {
            return;
        };
        let now = self.ports.clock.now_ms();
        let mut effects = Vec::new();
        if state.engine.now_ms() != now {
            effects.extend(state.engine.input(Input::Tick { now_ms: now }));
        }
        effects.extend(state.engine.input(input));
        for effect in effects {
            self.effect(panel, effect);
        }
    }

    /// Hand `work` to the spawner; what it returns comes back as data.
    fn job(&self, name: &str, work: Job) {
        let tx = self.tx.clone();
        self.ports.spawner.spawn(
            name,
            Box::new(move || {
                if let Some(data) = work() {
                    let _ = tx.send(data);
                }
            }),
        );
    }

    /// Start `command`'s process for `run`, opening its live view first
    /// when it has one: the view's variables join the environment here,
    /// after approval, and a view that can't open is reported while the
    /// process still starts.
    fn spawn(
        &self,
        panel: &str,
        run: RunId,
        mut command: ResolvedCommand,
        surface: Option<SurfaceRequest>,
    ) {
        let tx = self.tx.clone();
        let owner = panel.to_owned();
        let sink: StreamSink = Arc::new(move |event| {
            let input = match event {
                StreamEvent::Output { stream, data } => Input::CommandChunk { run, stream, data },
                StreamEvent::Exit(exit) => Input::CommandExit { run, exit },
            };
            let _ = tx.send(Data::Input(owner.clone(), input));
        });
        let tx = self.tx.clone();
        let owner = panel.to_owned();
        let view: SurfaceSink = Arc::new(move |event| {
            let input = Input::Surface { run, event };
            let _ = tx.send(Data::Input(owner.clone(), input));
        });
        let runner = self.ports.runner.clone();
        let surfaces = self.ports.surfaces.clone();
        let panel = panel.to_owned();
        self.job(
            "pipeui command",
            Box::new(move || {
                if let Some(request) = surface {
                    match surfaces.open(&request, view.clone()) {
                        Ok(env) => command.env.extend(env),
                        Err(error) => view(SurfaceEvent::Error(error)),
                    }
                }
                let result = runner.spawn(run, &command, sink);
                Some(Data::Spawned(panel, run, result))
            }),
        );
    }

    /// Carry out one of `panel`'s effects.
    fn effect(&mut self, panel: &str, effect: Effect) {
        let owner = panel.to_owned();
        match effect {
            Effect::ReadFile { node, path } => {
                let fs = self.ports.fs.clone();
                self.job(
                    "pipeui read",
                    Box::new(move || {
                        let result = fs.read(&path);
                        Some(Data::Input(owner, Input::FileRead { node, path, result }))
                    }),
                );
            }
            Effect::ListFiles { node, globs } => {
                let fs = self.ports.fs.clone();
                self.job(
                    "pipeui list",
                    Box::new(move || {
                        let result = fs.list(&globs);
                        Some(Data::Input(owner, Input::FilesListed { node, result }))
                    }),
                );
            }
            Effect::Watch { node, globs } => {
                let tx = self.tx.clone();
                let to = owner.clone();
                let sink: ChangeSink = Arc::new(move |changes| {
                    let _ = tx.send(Data::Input(to.clone(), Input::FilesChanged(changes)));
                });
                match self.ports.watcher.watch(&globs, sink) {
                    Ok(watch) => {
                        if let Some(old) = self.watches.insert((owner, node), watch) {
                            old.cancel();
                        }
                    }
                    Err(error) => self.problem(panel, error.message),
                }
            }
            Effect::Subscribe(call) => {
                let tx = self.tx.clone();
                let (to, node) = (owner.clone(), call.node.clone());
                let output: HostOutput = Arc::new(move |result| {
                    let input = Input::Host {
                        node: node.clone(),
                        result,
                    };
                    let _ = tx.send(Data::Input(to.clone(), input));
                });
                match self.ports.host.subscribe(&call, output) {
                    Ok(subscription) => {
                        if let Some(old) = self.watches.insert((owner, call.node), subscription) {
                            old.cancel();
                        }
                    }
                    Err(error) => {
                        let node = call.node;
                        self.feed(
                            panel,
                            Input::Host {
                                node,
                                result: Err(error),
                            },
                        );
                    }
                }
            }
            Effect::Unwatch { node } => {
                if let Some(watch) = self.watches.remove(&(owner, node)) {
                    watch.cancel();
                }
            }
            Effect::WriteFile {
                node,
                path,
                data,
                base,
            } => {
                let fs = self.ports.fs.clone();
                self.job(
                    "pipeui write",
                    Box::new(move || {
                        let result = fs.write(&path, &data, base);
                        Some(Data::Input(
                            owner,
                            Input::FileWritten { node, path, result },
                        ))
                    }),
                );
            }
            Effect::LoadState { node, key } => {
                let state = self.ports.state.clone();
                self.job(
                    "pipeui load",
                    Box::new(move || {
                        let result = state.load(&key);
                        Some(Data::Input(owner, Input::StateLoaded { node, result }))
                    }),
                );
            }
            Effect::SaveState { key, value } => {
                let state = self.ports.state.clone();
                self.job(
                    "pipeui save",
                    Box::new(move || {
                        let result = state.save(&key, &value);
                        result.err().map(|e| Data::Problem(owner, e.message))
                    }),
                );
            }
            Effect::RenameState { from, to } => {
                let state = self.ports.state.clone();
                self.job(
                    "pipeui rename",
                    Box::new(move || {
                        let result = state.rename(&from, &to);
                        result.err().map(|e| Data::Problem(owner, e.message))
                    }),
                );
            }
            Effect::RequestRun {
                run,
                command,
                surface,
                approved,
            } => match approved {
                true => {
                    self.feed(
                        panel,
                        Input::Approval {
                            run,
                            approval: Approval::Allow,
                        },
                    );
                    self.spawn(panel, run, command, surface);
                }
                false => self.request(panel, run, command, Approved::Spawn(surface)),
            },
            Effect::HostSend {
                run,
                call,
                input,
                approval,
            } => match approval {
                Some(command) => self.request(panel, run, command, Approved::Host(call, input)),
                None => self.host_send(panel, run, call, input),
            },
            Effect::CancelRun { run } => self.cancel(run),
            Effect::SurfaceSend { run, port, payload } => {
                self.ports.surfaces.send(run, &port, &payload);
            }
            Effect::CloseSurface { run } => self.ports.surfaces.close(run),
            Effect::PrepareTransform(spec) => {
                let runner = self.ports.transforms.clone();
                let assets = self.ports.assets.clone();
                self.job(
                    "pipeui prepare",
                    Box::new(move || {
                        let result = match &spec.def.engine {
                            TransformEngine::Builtin { name } => builtins::prepare(name, &spec),
                            _ => runner.prepare(&spec, assets.as_ref()),
                        };
                        Some(Data::Prepared(owner, spec.node, result))
                    }),
                );
            }
            Effect::DropTransform { node } => {
                self.slots.remove(&(owner, node));
            }
            Effect::RunTransform { run, node, call } => {
                let key = (owner.clone(), node.clone());
                let transform = self.slots.get_mut(&key).and_then(Option::take);
                let token = CancelToken::new();
                self.tokens.insert(run, token.clone());
                self.job(
                    "pipeui transform",
                    Box::new(move || {
                        let Some(mut transform) = transform else {
                            let error = TransformError::new(
                                TransformErrorKind::Interface,
                                "the transform isn't prepared",
                            );
                            return Some(Data::Ran(owner, node, run, None, Err(error)));
                        };
                        let result = transform.run(call, &token);
                        Some(Data::Ran(owner, node, run, Some(transform), result))
                    }),
                );
            }
            Effect::SetTimer { at_ms } => {
                self.with_panel(panel, Box::new(move |state| state.timer = Some(at_ms)));
            }
            Effect::Present(updates) => self.with_panel(
                panel,
                Box::new(move |state| {
                    for update in updates {
                        state.present.push(update);
                    }
                }),
            ),
            Effect::Agent {
                node,
                mode,
                message,
            } => (self.sink)(DriverEvent::Agent {
                panel: owner,
                node,
                mode,
                message,
            }),
            Effect::Notify { node, title, body } => (self.sink)(DriverEvent::Notify {
                panel: owner,
                node,
                title,
                body,
            }),
            Effect::Open { node, request } => (self.sink)(DriverEvent::Open {
                panel: owner,
                node,
                request,
            }),
            Effect::Diagnostic(diagnostic) => {
                self.with_panel(panel, Box::new(move |state| state.report.error(diagnostic)));
            }
        }
    }

    /// Change `panel`'s driver-side state.
    fn with_panel(&mut self, panel: &str, change: Box<dyn FnOnce(&mut Panel) + '_>) {
        if let Some(state) = self.panels.get_mut(panel) {
            change(state);
        }
    }

    /// Ask the runner about `run`: do what it asks at once, surface the
    /// request, or tell the engine it was denied. (A crash restart, already
    /// approved, never comes here.)
    fn request(&mut self, panel: &str, run: RunId, command: ResolvedCommand, then: Approved) {
        let request = ApprovalRequest { run, command };
        let approval = self.ports.runner.approve(&request);
        if approval == Approval::Ask {
            let pending = (panel.to_owned(), request.clone(), then.clone());
            self.approvals.insert(run, pending);
            (self.sink)(DriverEvent::Approval {
                panel: panel.to_owned(),
                request: request.clone(),
            });
        }
        let allowed = approval == Approval::Allow;
        self.feed(panel, Input::Approval { run, approval });
        if allowed {
            self.proceed(panel, run, request.command, then);
        }
    }

    /// Stop `run`, whatever it is: a pending approval, a transform call, or
    /// a process (now, or as soon as it is known to have started).
    fn cancel(&mut self, run: RunId) {
        if let Some((panel, _, _)) = self.approvals.remove(&run) {
            (self.sink)(DriverEvent::ApprovalClosed { panel, run });
        } else if let Some(token) = self.tokens.get(&run) {
            token.cancel();
        } else if let Some(handle) = self.runs.get(&run) {
            handle.cancel();
        } else {
            self.cancelled.insert(run);
        }
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests;
