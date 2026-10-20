//! One prepared transform node: its live instance, the limits each call
//! runs under, and how a failure is classified.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use pipeui_core::doc::{PortDecl, ResolvedLimits};
use pipeui_core::host::{
    CancelToken, Named, Transform, TransformCall, TransformError, TransformErrorKind,
};
use wasmtime::component::{Instance, InstancePre, Linker, Resource, ResourceTable};
use wasmtime::{ResourceLimiter, Store, StoreContextMut, Trap, UpdateDeadline};
use wasmtime_wasi::clocks::WasiClocksView;
use wasmtime_wasi::p2::DynPollable;
use wasmtime_wasi::p2::bindings::clocks::monotonic_clock;
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView};

use crate::engine::{MAX_TABLE_ELEMENTS, Shared, TICK};
use crate::output;
use crate::world;

/// The most log text one call keeps.
pub const MAX_LOG: usize = 64 * 1024;

/// How important a log line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    /// `console.debug`, level 0.
    Debug,
    /// `console.log` and `console.info`, level 1.
    Info,
    /// `console.warn`, level 2.
    Warn,
    /// `console.error`, level 3 (and anything higher).
    Error,
}

impl LogLevel {
    /// The level a guest's `log(level, ..)` names.
    pub fn from_wire(level: u8) -> Self {
        match level {
            0 => Self::Debug,
            1 => Self::Info,
            2 => Self::Warn,
            _ => Self::Error,
        }
    }
}

/// One line a transform logged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLine {
    /// The panel.
    pub panel: String,
    /// The transform node.
    pub node: String,
    /// How important it is.
    pub level: LogLevel,
    /// What it said.
    pub message: String,
}

/// Where a runner's log lines go.
pub type LogSink = Arc<dyn Fn(LogLine) + Send + Sync>;

/// Why the epoch callback stopped a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stop {
    Timeout,
    Cancelled,
}

/// The most core instances one store may hold (the JS engine needs a
/// handful), so no transform can take the shared pool from the others.
pub const MAX_INSTANCES: usize = 16;
/// The most linear memories one store may hold.
pub const MAX_MEMORIES: usize = 4;
/// The most tables one store may hold.
pub const MAX_TABLES: usize = 8;

/// The interface whose subscriptions are bounded by [`State::sleep`].
const MONOTONIC_CLOCK: &str = "wasi:clocks/monotonic-clock@0.2.12";

/// The memory and table limits of one store, remembering whether memory
/// growth was refused so the failure reads as a memory failure.
struct Limiter {
    /// The most bytes all of the store's memories may hold together.
    memory: usize,
    /// What they hold now.
    used: usize,
    refused: bool,
}

impl ResourceLimiter for Limiter {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        _maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        let total = self.used.saturating_sub(current).saturating_add(desired);
        let fits = total <= self.memory;
        if fits {
            self.used = total;
        }
        self.refused |= !fits;
        Ok(fits)
    }

    fn table_growing(
        &mut self,
        _current: usize,
        desired: usize,
        _maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        Ok(desired <= MAX_TABLE_ELEMENTS)
    }

    fn instances(&self) -> usize {
        MAX_INSTANCES
    }

    fn memories(&self) -> usize {
        MAX_MEMORIES
    }

    fn tables(&self) -> usize {
        MAX_TABLES
    }
}

/// What a store holds for one live instance.
pub struct State {
    wasi: WasiCtx,
    table: ResourceTable,
    limiter: Limiter,
    /// Who is logging, and where it goes.
    panel: String,
    node: String,
    sink: LogSink,
    /// Log bytes left this call, and whether some were dropped.
    log_left: usize,
    log_cut: bool,
    /// This call's cancellation, deadline, and why it was stopped.
    cancel: CancelToken,
    deadline: Instant,
    stopped: Option<Stop>,
}

impl WasiView for State {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

impl State {
    /// Hand one log line to the sink, within the per-call budget.
    fn log(&mut self, level: u8, message: String) {
        if message.len() > self.log_left {
            if !self.log_cut {
                self.log_cut = true;
                self.emit(
                    LogLevel::Warn,
                    format!(
                        "log output past {} KiB in one call was dropped",
                        MAX_LOG / 1024
                    ),
                );
            }
            return;
        }
        self.log_left -= message.len();
        self.emit(LogLevel::from_wire(level), message);
    }

    /// A guest's sleep of `nanos`, cut to end by the next tick and before
    /// the call's deadline: a WASI pollable blocks the host thread, where
    /// neither the epoch nor cancellation can reach it, so a long sleep
    /// wakes early and the epoch callback then stops the call if it must.
    fn sleep(&mut self, nanos: u64) -> wasmtime::Result<Resource<DynPollable>> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        let cap = u64::try_from(left.min(TICK).as_nanos()).unwrap_or(u64::MAX);
        monotonic_clock::Host::subscribe_duration(&mut self.clocks(), nanos.min(cap))
    }

    /// A guest's sleep until monotonic instant `when`, as [`State::sleep`].
    fn sleep_until(&mut self, when: u64) -> wasmtime::Result<Resource<DynPollable>> {
        let now = monotonic_clock::Host::now(&mut self.clocks());
        now.and_then(|now| self.sleep(when.saturating_sub(now)))
    }

    fn emit(&self, level: LogLevel, message: String) {
        (self.sink)(LogLine {
            panel: self.panel.clone(),
            node: self.node.clone(),
            level,
            message,
        });
    }
}

/// Define the world's imports in `linker`: `log`, and WASI preview 2 over
/// each store's empty context, with the monotonic clock's subscriptions
/// replaced by ones bounded by the call's limits (`State::sleep`).
pub fn link(linker: &mut Linker<State>) {
    wasmtime_wasi::p2::add_to_linker_sync(linker).expect("WASI's names are unique in a new linker");
    linker.allow_shadowing(true);
    let mut clock = linker
        .instance(MONOTONIC_CLOCK)
        .expect("WASI defines the monotonic clock");
    clock
        .func_wrap(
            "subscribe-duration",
            |mut cx: StoreContextMut<'_, State>, (nanos,): (u64,)| {
                cx.data_mut().sleep(nanos).map(|pollable| (pollable,))
            },
        )
        .expect("shadowing is allowed");
    clock
        .func_wrap(
            "subscribe-instant",
            |mut cx: StoreContextMut<'_, State>, (when,): (u64,)| {
                cx.data_mut().sleep_until(when).map(|pollable| (pollable,))
            },
        )
        .expect("shadowing is allowed");
    linker.allow_shadowing(false);
    linker
        .root()
        .func_wrap(
            world::LOG,
            |mut cx: StoreContextMut<'_, State>, (level, message): (u8, String)| {
                cx.data_mut().log(level, message);
                Ok(())
            },
        )
        .expect("`log` is defined once");
}

/// The empty WASI context: no preopened directories, environment,
/// arguments or network, with stdin empty and stdout and stderr discarded.
fn empty_wasi() -> WasiCtx {
    WasiCtx::builder()
        .allow_tcp(false)
        .allow_udp(false)
        .allow_ip_name_lookup(false)
        .build()
}

/// The epoch callback: stop at the deadline or on cancellation, otherwise
/// check again next tick.
fn on_tick(mut cx: StoreContextMut<'_, State>) -> wasmtime::Result<UpdateDeadline> {
    let state = cx.data_mut();
    state.stopped = if state.cancel.is_cancelled() {
        Some(Stop::Cancelled)
    } else if Instant::now() >= state.deadline {
        Some(Stop::Timeout)
    } else {
        return Ok(UpdateDeadline::Continue(1));
    };
    Ok(UpdateDeadline::Interrupt)
}

/// Who a node is, for its logs and diagnostics.
pub struct Identity {
    /// The panel.
    pub panel: String,
    /// The node.
    pub node: String,
    /// Where its log lines go.
    pub sink: LogSink,
}

/// What a node needs from its declaration.
pub struct Plan {
    /// The argument to `init`.
    pub init: String,
    /// Its limits.
    pub limits: ResolvedLimits,
    /// Its declared outputs.
    pub outputs: BTreeMap<String, PortDecl>,
}

/// A prepared transform: its component, and its instance while one is live
/// (after a trap the next call starts a new one).
pub struct Node {
    shared: Arc<Shared>,
    pre: InstancePre<State>,
    who: Identity,
    plan: Plan,
    live: Option<(Store<State>, Instance)>,
}

/// Why looking up `init` and `run` can't fail: every component is checked
/// against the world, exports' exact types included, before it is linked.
const CHECKED: &str = "world::check verified the export's type";

/// `run`'s Rust type.
type RunFunc<'a> = wasmtime::component::TypedFunc<
    (&'a str, &'a [(&'a str, &'a str, &'a [u8])]),
    (Result<Vec<output::Raw>, String>,),
>;

impl Node {
    /// Instantiate `pre` and call `init`.
    pub fn start(
        shared: Arc<Shared>,
        pre: InstancePre<State>,
        who: Identity,
        plan: Plan,
    ) -> Result<Self, TransformError> {
        let mut node = Self {
            shared,
            pre,
            who,
            plan,
            live: None,
        };
        let live = node.instantiate(&CancelToken::new())?;
        node.live = Some(live);
        Ok(node)
    }

    /// A new store and instance, with `init` called.
    fn instantiate(
        &self,
        cancel: &CancelToken,
    ) -> Result<(Store<State>, Instance), TransformError> {
        let memory = usize::try_from(self.plan.limits.memory_bytes).unwrap_or(usize::MAX);
        let state = State {
            wasi: empty_wasi(),
            table: ResourceTable::new(),
            limiter: Limiter {
                memory,
                used: 0,
                refused: false,
            },
            panel: self.who.panel.clone(),
            node: self.who.node.clone(),
            sink: self.who.sink.clone(),
            log_left: MAX_LOG,
            log_cut: false,
            cancel: cancel.clone(),
            deadline: Instant::now(),
            stopped: None,
        };
        let mut store = Store::new(&self.shared.engine, state);
        store.limiter(|state| &mut state.limiter);
        store.epoch_deadline_callback(on_tick);
        self.arm(&mut store, cancel);
        let instance = self
            .pre
            .instantiate(&mut store)
            .map_err(|error| self.failure(&store, &error))?;
        let init = instance
            .get_typed_func::<(&str,), (Result<(), String>,)>(&mut store, world::INIT)
            .expect(CHECKED);
        match init.call(&mut store, (self.plan.init.as_str(),)) {
            Ok((Ok(()),)) => Ok((store, instance)),
            Ok((Err(message),)) => Err(self.reported(&store, &message)),
            Err(error) => Err(self.failure(&store, &error)),
        }
    }

    /// Reset a store's per-call budgets: fuel, time, memory, log, and the
    /// cancellation to watch.
    fn arm(&self, store: &mut Store<State>, cancel: &CancelToken) {
        store
            .set_fuel(self.plan.limits.fuel)
            .expect("fuel is enabled");
        store.set_epoch_deadline(1);
        let time = Duration::from_millis(self.plan.limits.time_ms);
        let state = store.data_mut();
        state.cancel = cancel.clone();
        state.deadline = Instant::now() + time;
        state.stopped = None;
        state.limiter.refused = false;
        state.log_left = MAX_LOG;
        state.log_cut = false;
    }

    /// A trap or host error, classified by what the store saw.
    fn failure(&self, store: &Store<State>, error: &wasmtime::Error) -> TransformError {
        let state = store.data();
        let limits = &self.plan.limits;
        if state.limiter.refused {
            return memory_error(limits);
        }
        match state.stopped {
            Some(Stop::Cancelled) => {
                TransformError::new(TransformErrorKind::Cancelled, "it was cancelled")
            }
            Some(Stop::Timeout) => TransformError::new(
                TransformErrorKind::Timeout,
                format!("it ran past its time limit of {} ms", limits.time_ms),
            ),
            None if error.downcast_ref::<Trap>() == Some(&Trap::OutOfFuel) => TransformError::new(
                TransformErrorKind::Fuel,
                format!("it ran out of fuel ({} instructions per call)", limits.fuel),
            ),
            None => {
                TransformError::new(TransformErrorKind::Runtime, format!("it failed: {error:#}"))
            }
        }
    }

    /// An error the guest returned, read as `kind: line:column: message`
    /// (both prefixes optional).
    fn reported(&self, store: &Store<State>, message: &str) -> TransformError {
        if store.data().limiter.refused {
            return memory_error(&self.plan.limits);
        }
        reported(message)
    }

    /// One call on the live instance (starting one if the last trapped).
    fn call(
        &mut self,
        call: &str,
        inputs: &[(&str, &str, &[u8])],
        cancel: &CancelToken,
    ) -> Result<Vec<output::Raw>, TransformError> {
        let (mut store, instance) = match self.live.take() {
            Some(live) => live,
            None => self.instantiate(cancel)?,
        };
        self.arm(&mut store, cancel);
        let run: RunFunc<'_> = instance
            .get_typed_func(&mut store, world::RUN)
            .expect(CHECKED);
        let result = run.call(&mut store, (call, inputs));
        match result {
            Ok((Ok(outputs),)) => {
                self.live = Some((store, instance));
                Ok(outputs)
            }
            Ok((Err(message),)) => {
                let error = self.reported(&store, &message);
                self.live = Some((store, instance));
                Err(error)
            }
            Err(error) => Err(self.failure(&store, &error)),
        }
    }
}

impl Transform for Node {
    fn run(
        &mut self,
        call: TransformCall,
        cancel: &CancelToken,
    ) -> Result<Vec<Named>, TransformError> {
        let raw = match &call {
            TransformCall::Value(inputs) => {
                let mimes: Vec<String> = inputs
                    .iter()
                    .map(|named| named.payload.mime.to_string())
                    .collect();
                let wire: Vec<(&str, &str, &[u8])> = inputs
                    .iter()
                    .zip(&mimes)
                    .map(|(named, mime)| (named.port.as_str(), mime.as_str(), &*named.payload.data))
                    .collect();
                self.call("value", &wire, cancel)?
            }
            TransformCall::Lines { port, lines } => {
                let batch = serde_json::to_vec(lines).expect("strings always serialize");
                self.call(
                    "lines",
                    &[(port.as_str(), "application/json", &batch)],
                    cancel,
                )?
            }
        };
        output::check(raw, &self.plan.outputs, self.plan.limits.output_bytes)
    }
}

/// Running out of memory.
fn memory_error(limits: &ResolvedLimits) -> TransformError {
    TransformError::new(
        TransformErrorKind::Memory,
        format!(
            "it needed more than its memory limit of {} MiB",
            limits.memory_bytes >> 20
        ),
    )
}

/// The error kinds a guest may prefix its message with.
const KINDS: &[(&str, TransformErrorKind)] = &[
    ("syntax: ", TransformErrorKind::Syntax),
    ("interface: ", TransformErrorKind::Interface),
    ("runtime: ", TransformErrorKind::Runtime),
];

/// A guest's `kind: line:column: message`, both prefixes optional.
pub fn reported(message: &str) -> TransformError {
    let (kind, rest) = KINDS
        .iter()
        .find_map(|(prefix, kind)| message.strip_prefix(prefix).map(|rest| (*kind, rest)))
        .unwrap_or((TransformErrorKind::Runtime, message));
    let mut parts = rest.splitn(3, ':');
    let line = parts.next().and_then(|line| line.parse::<u32>().ok());
    let column = parts.next().and_then(|column| column.parse::<u32>().ok());
    match (line, column, parts.next()) {
        (Some(line), Some(column), Some(text)) => TransformError {
            kind,
            message: text.trim_start().to_string(),
            line: Some(line),
            column: Some(column),
        },
        _ => TransformError::new(kind, rest),
    }
}

#[cfg(test)]
mod tests;
