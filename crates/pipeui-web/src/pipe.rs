//! Payloads handed to a page by address instead of inline: anything over
//! [`INLINE_MAX`] bytes, and every file reference. The host puts each in
//! the [`PipeStore`] and delivers `pipe/<instance>/<port>/<seq>`; the
//! protocol thread serves it from there.
//!
//! The store keeps the most recently used entries, up to [`PIPE_CAP`]
//! bytes and [`MAX_ENTRIES`] entries, and forgets an instance's entries
//! when its webview closes. A file entry holds only its project path: the
//! file is read (in parts, for a video) when the page asks.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use pipeui_core::mime::Mime;
use pipeui_core::payload::Payload;

/// The most bytes a payload is delivered inline, in the deliver script.
pub const INLINE_MAX: usize = 256 * 1024;

/// The most bytes the store holds.
pub const PIPE_CAP: usize = 64 * 1024 * 1024;

/// The most entries the store holds.
pub const MAX_ENTRIES: usize = 4096;

/// One entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piped {
    /// A payload's bytes.
    Bytes(Payload),
    /// A project file.
    File {
        /// Its project path.
        path: String,
        /// What it is.
        mime: Mime,
        /// Whether the files beside it may be read through it too (a
        /// `.gltf`'s buffers and textures).
        neighbours: bool,
    },
}

impl Piped {
    /// How many bytes it holds in memory.
    fn size(&self) -> usize {
        match self {
            Self::Bytes(payload) => payload.len(),
            Self::File { path, .. } => path.len(),
        }
    }
}

/// Which entry: the instance, the port, the sequence number.
type Key = (String, String, u64);

/// What the store holds, oldest use first.
#[derive(Debug, Default)]
struct Inner {
    /// The entries, least recently used first.
    entries: VecDeque<(Key, Piped)>,
    /// Their bytes.
    bytes: usize,
}

/// The payloads handed over by address. Cheap to clone; every clone is the
/// same store.
#[derive(Debug, Clone, Default)]
pub struct PipeStore {
    /// The entries.
    inner: Arc<Mutex<Inner>>,
}

impl PipeStore {
    /// An empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// The entries, even after a panic while they were held: each change
    /// leaves them whole.
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keep `piped` as the payload `seq` on the view `key`'s `port`,
    /// forgetting the least recently used entries to make room.
    ///
    /// # Errors
    ///
    /// When it is larger than the whole store.
    pub fn put(&self, key: &str, port: &str, seq: u64, piped: Piped) -> Result<(), String> {
        let size = piped.size();
        if size > PIPE_CAP {
            return Err(format!(
                "a payload of {size} bytes is larger than the {PIPE_CAP}-byte limit"
            ));
        }
        let mut inner = self.lock();
        while (inner.bytes + size > PIPE_CAP || inner.entries.len() >= MAX_ENTRIES)
            && let Some((_, oldest)) = inner.entries.pop_front()
        {
            inner.bytes -= oldest.size();
        }
        inner.bytes += size;
        inner
            .entries
            .push_back(((key.to_owned(), port.to_owned(), seq), piped));
        Ok(())
    }

    /// The payload `seq` on the view `key`'s `port`, if the store still
    /// has it; it becomes the most recently used.
    pub fn get(&self, key: &str, port: &str, seq: u64) -> Option<Piped> {
        let mut inner = self.lock();
        let at = inner
            .entries
            .iter()
            .position(|((k, p, s), _)| k == key && p == port && *s == seq)?;
        let entries = inner.entries.make_contiguous();
        entries[at..].rotate_left(1);
        entries.last().map(|(_, piped)| piped.clone())
    }

    /// Forget every entry of the view `key`.
    pub fn forget(&self, key: &str) {
        let mut inner = self.lock();
        let before = inner.entries.len();
        inner.entries.retain(|((k, _, _), _)| k != key);
        if inner.entries.len() != before {
            inner.bytes = inner.entries.iter().map(|(_, piped)| piped.size()).sum();
        }
    }

    /// How many bytes it holds.
    pub fn bytes(&self) -> usize {
        self.lock().bytes
    }

    /// How many entries it holds.
    pub fn len(&self) -> usize {
        self.lock().entries.len()
    }

    /// Whether it holds nothing.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests;
