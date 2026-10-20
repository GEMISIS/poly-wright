//! Real host ports over std, for standalone hosts (`std-ports` feature):
//! a `FileSystem` rooted at a project folder, a `SystemClock`, a
//! `ThreadSpawner`, and a `StateStore` over JSON files. A host with its own
//! fencing, watcher or process policy (PolyWright) implements the
//! [`crate::host`] traits itself instead.
