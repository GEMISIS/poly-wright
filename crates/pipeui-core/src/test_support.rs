//! In-memory fakes of every host port (`test-support` feature), for this
//! crate's tests and for hosts' tests: a map-backed `FileSystem` with
//! scriptable conflicts, a manual `Watcher`, a `CommandRunner` that replays
//! recorded transcripts, a map `StateStore`, a hand-advanced `Clock`, an
//! inline `Spawner`, and a map `AssetReader`. No timing, no threads.
