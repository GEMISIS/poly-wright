//! The readers of a running task's desks: a panel designer's look desk
//! ([`crate::designer`]) and any task's made-file desk
//! ([`crate::made_desk`]), each read every few seconds while the task runs.
//!
//! A task has at most one reader a desk, started only while it is live and
//! stopped the moment it is taken out of the live tasks: none is left to
//! wake and find it gone. A read under way when it stops runs to its end,
//! counted as work in flight like any background job.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use polywright_core::TaskId;
use tokio::task::AbortHandle;

use crate::service::{BusyGuard, Service, State};

/// A desk a running task's reader reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Desk {
    /// A panel designer's looks.
    Looks,
    /// The files a task asked for of what its run made.
    Made,
}

/// The readers of each live task's desks.
pub(crate) type Readers = BTreeMap<TaskId, BTreeMap<Desk, AbortHandle>>;

impl Service {
    /// Read the live task `task`'s `desk` with `read`, every `every`
    /// milliseconds, on the async runtime, each read on a blocking thread.
    /// Nothing for a task that is not live, or whose desk is read already.
    pub(crate) fn read_desk(
        self: &Arc<Self>,
        task: &TaskId,
        desk: Desk,
        every: fn(&Service) -> u64,
        read: fn(&Arc<Service>, &TaskId),
    ) {
        let mut state = self.state();
        let live = state.tasks.contains_key(task);
        if !live
            || state
                .readers
                .get(task)
                .is_some_and(|read| read.contains_key(&desk))
        {
            return;
        }
        let service = Arc::clone(self);
        let id = task.clone();
        let reader = self.runtime.spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(every(&service))).await;
                service.busy.fetch_add(1, Ordering::SeqCst);
                let guard = BusyGuard(Arc::clone(&service.busy));
                let (service, id) = (Arc::clone(&service), id.clone());
                let _ = tokio::task::spawn_blocking(move || {
                    let _guard = guard;
                    read(&service, &id);
                })
                .await;
            }
        });
        let readers = state.readers.entry(task.clone()).or_default();
        readers.insert(desk, reader.abort_handle());
    }
}

/// Stop the readers of `task`'s desks, as it is taken out of the live
/// tasks in `state`.
pub(crate) fn stop_readers(state: &mut State, task: &TaskId) {
    let readers = state
        .readers
        .remove(task)
        .into_iter()
        .flat_map(BTreeMap::into_values);
    readers.for_each(|reader| reader.abort());
}
