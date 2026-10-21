//! Test support (feature `test-support`): [`FakeClient`], a scripted
//! client implementing the protocol sans-IO; [`FakeApp`], which runs one
//! on a thread over the real transport; [`run_cli`], which runs one as a
//! program of its own; and fake seams: [`FakeClock`], [`FakeRng`],
//! [`FakeStore`] and [`FakeBackend`].

mod app;
mod cli;
mod client;

use std::io;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Map, Value};

pub use app::{FakeApp, FakeReport};
pub use cli::run_cli;
pub use client::{
    FakeClient, FilePixels, Misbehaviour, Pixels, Script, decode_seq, expected_pixel,
};

use crate::frames::{Backend, FrameStore, Handle};
use crate::model::Layout;
use crate::proto::Rect;
use crate::seams::{Clock, Rng};

/// A clock that moves only when told.
#[derive(Debug)]
pub struct FakeClock {
    /// Now.
    now: Mutex<Instant>,
}

impl FakeClock {
    /// A clock at the real now.
    pub fn new() -> Self {
        Self {
            now: Mutex::new(Instant::now()),
        }
    }

    /// Move forward by `by`.
    pub fn advance(&self, by: Duration) {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner) += by;
    }
}

impl Default for FakeClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for FakeClock {
    fn now(&self) -> Instant {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Counting bytes instead of random ones, failing from a given call on.
#[derive(Debug, Default)]
pub struct FakeRng {
    /// Calls so far.
    calls: AtomicUsize,
    /// The first call that fails, if any.
    fail_from: Option<usize>,
}

impl FakeRng {
    /// An rng whose call number `call` (from 0) and later ones fail.
    pub fn failing_from(call: usize) -> Self {
        Self {
            calls: AtomicUsize::new(0),
            fail_from: Some(call),
        }
    }
}

impl Rng for FakeRng {
    fn fill(&self, buf: &mut [u8]) -> io::Result<()> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fail_from.is_some_and(|from| call >= from) {
            return Err(io::Error::other("the fake rng was told to fail"));
        }
        for (index, byte) in buf.iter_mut().enumerate() {
            *byte = (call * 31 + index) as u8;
        }
        Ok(())
    }
}

/// What a [`FakeStore`] or [`FakeBackend`] was asked to do.
pub type Calls = Arc<Mutex<Vec<String>>>;

/// A shared on/off switch for a fake's failure.
pub type Switch = Arc<AtomicBool>;

/// Record `call` on `calls`.
fn record(calls: &Calls, call: String) {
    calls
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(call);
}

/// A frames store that records calls and fails on request.
#[derive(Debug, Default, Clone)]
pub struct FakeStore {
    /// The calls.
    pub calls: Calls,
    /// Whether `create` fails.
    pub fail_create: Switch,
    /// Whether `copy` fails.
    pub fail_copy: Switch,
}

impl FrameStore for FakeStore {
    fn create(&mut self, generation: u64, layout: &Layout) -> io::Result<String> {
        record(
            &self.calls,
            format!("create {generation} {}x{}", layout.width, layout.height),
        );
        if self.fail_create.load(Ordering::SeqCst) {
            return Err(io::Error::other("the fake store was told to fail"));
        }
        Ok(format!("fake/f{generation}"))
    }

    fn copy(&mut self, slot: u32, damage: Option<&[Rect]>) -> Result<(), String> {
        record(&self.calls, format!("copy {slot} {damage:?}"));
        if self.fail_copy.load(Ordering::SeqCst) {
            return Err("the fake store's copy was told to fail".to_owned());
        }
        Ok(())
    }
}

/// A GPU backend that records calls and fails on request.
#[derive(Debug, Default, Clone)]
pub struct FakeBackend {
    /// The profile it provides.
    pub profile: String,
    /// The calls.
    pub calls: Calls,
    /// Whether `create` fails.
    pub fail_create: Switch,
    /// Whether `frame` fails.
    pub fail_frame: Switch,
    /// Whether each generation comes with a handle (this executable, open).
    pub send_handles: Switch,
}

impl FakeBackend {
    /// A backend for `profile`.
    pub fn new(profile: &str) -> Self {
        Self {
            profile: profile.to_owned(),
            ..Self::default()
        }
    }
}

impl Backend for FakeBackend {
    fn profile(&self) -> &str {
        &self.profile
    }

    fn create(&mut self, generation: u64, layout: &Layout) -> Result<Map<String, Value>, String> {
        record(
            &self.calls,
            format!("create {generation} {}", layout.profile),
        );
        if self.fail_create.load(Ordering::SeqCst) {
            return Err("the fake backend was told to fail".to_owned());
        }
        let mut extra = Map::new();
        extra.insert(
            "mach".to_owned(),
            Value::String(format!("fake.{generation}")),
        );
        Ok(extra)
    }

    fn frame(&mut self, slot: u32, damage: Option<&[Rect]>) -> Result<(), String> {
        record(&self.calls, format!("frame {slot} {damage:?}"));
        if self.fail_frame.load(Ordering::SeqCst) {
            return Err("the fake backend's frame was told to fail".to_owned());
        }
        Ok(())
    }

    fn take_handles(&mut self) -> Vec<Handle> {
        let wanted = self.send_handles.load(Ordering::SeqCst);
        std::env::current_exe()
            .and_then(std::fs::File::open)
            .ok()
            .filter(|_| wanted)
            .map(Handle::from)
            .into_iter()
            .collect()
    }
}

/// The calls recorded so far.
pub fn calls(calls: &Calls) -> Vec<String> {
    calls.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

#[cfg(test)]
mod tests;
