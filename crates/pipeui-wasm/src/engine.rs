//! The one wasmtime [`Engine`] a runner shares across its transforms: its
//! configuration, its compile cache, the epoch ticker that enforces wall
//! time, and the linker every component is instantiated through.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread::JoinHandle;
use std::time::Duration;

use pipeui_core::doc::Limits;
use pipeui_core::payload::ContentHash;
use wasmtime::component::{Component, InstancePre, Linker};
use wasmtime::{
    Cache, CacheConfig, Config, Engine, InstanceAllocationStrategy, PoolingAllocationConfig,
};

use crate::node::State;
use crate::world;

/// How often the epoch advances: the granularity of time limits and of
/// cancellation.
pub const TICK: Duration = Duration::from_millis(10);

/// How many transforms may be live at once (per runner). Each is one
/// component instance with a handful of core instances and memories.
pub const DEFAULT_SLOTS: u32 = 128;

/// The most elements a table may grow to.
pub const MAX_TABLE_ELEMENTS: usize = 100_000;

/// What a runner shares: the engine, the linker, and the components it has
/// compiled, by content.
pub struct Shared {
    /// The engine.
    pub engine: Engine,
    /// `log` plus the empty WASI context.
    pub linker: Linker<State>,
    /// Compiled and linked components, by their bytes' hash.
    compiled: Mutex<HashMap<ContentHash, InstancePre<State>>>,
}

impl Shared {
    /// A new engine with `slots` pooled instances, caching compiled code in
    /// `cache_dir` when it can (and compiling without a cache when it
    /// can't), with its epoch ticker running.
    pub fn new(slots: u32, cache_dir: Option<&Path>) -> Result<Arc<Self>, String> {
        let mut config = Config::new();
        config
            .consume_fuel(true)
            .epoch_interruption(true)
            // Reserve only what the hard cap allows, so a pool of `slots`
            // memories stays a modest amount of address space.
            .memory_reservation(Limits::CAP.memory_bytes)
            .cache(cache_dir.and_then(cache));
        let mut pool = PoolingAllocationConfig::new();
        let memory = usize::try_from(Limits::CAP.memory_bytes).unwrap_or(usize::MAX);
        pool.total_component_instances(slots)
            .total_core_instances(slots.saturating_mul(4))
            .total_memories(slots)
            .total_tables(slots.saturating_mul(2))
            .max_memory_size(memory)
            .table_elements(MAX_TABLE_ELEMENTS);
        config.allocation_strategy(InstanceAllocationStrategy::Pooling(pool));
        let engine = Engine::new(&config)
            .map_err(|e| format!("the WebAssembly engine couldn't start: {e}"))?;
        let mut linker = Linker::new(&engine);
        crate::node::link(&mut linker);
        let shared = Arc::new(Self {
            engine,
            linker,
            compiled: Mutex::new(HashMap::new()),
        });
        drop(tick(Arc::downgrade(&shared)));
        Ok(shared)
    }

    /// `bytes` (a component, or WAT text) compiled, checked against the
    /// world and linked, reusing an earlier compile of the same bytes.
    pub fn prepare(&self, bytes: &[u8]) -> Result<InstancePre<State>, String> {
        let hash = ContentHash::of(bytes);
        if let Some(pre) = self.lock().get(&hash) {
            return Ok(pre.clone());
        }
        let component = Component::new(&self.engine, bytes)
            .map_err(|e| format!("it isn't a WebAssembly component: {e:#}"))?;
        world::check(&self.engine, &component)?;
        let pre = self
            .linker
            .instantiate_pre(&component)
            .map_err(|e| format!("it can't be linked: {e:#}"))?;
        self.lock().insert(hash, pre.clone());
        Ok(pre)
    }

    /// The compiled components, recovering from a poisoned lock (the map is
    /// only ever inserted into whole).
    fn lock(&self) -> MutexGuard<'_, HashMap<ContentHash, InstancePre<State>>> {
        self.compiled.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A compile cache in `dir`, or none if it can't be set up there.
fn cache(dir: &Path) -> Option<Cache> {
    let mut config = CacheConfig::new();
    config.with_directory(dir);
    Cache::new(config).ok()
}

/// Advance `shared`'s epoch every [`TICK`] until the runner and every
/// transform it prepared are gone.
fn tick(shared: Weak<Shared>) -> JoinHandle<()> {
    std::thread::spawn(move || {
        while let Some(shared) = shared.upgrade() {
            shared.engine.increment_epoch();
            drop(shared);
            std::thread::sleep(TICK);
        }
    })
}

#[cfg(test)]
mod tests;
