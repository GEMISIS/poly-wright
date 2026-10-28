//! Where the pages' messages arrive: the adapter's IPC handlers post to a
//! [`Messenger`] (from any thread), and the host reads them on its own
//! thread with [`Inbox::take`].
//!
//! A page can post far faster than a frame reads, so both ends are
//! bounded: at most [`MAX_QUEUED`] messages and [`MAX_QUEUED_BYTES`] wait
//! (a post past either is dropped, as a page's flood should be), and each
//! take reads at most [`TAKE_MESSAGES`] messages and [`TAKE_BYTES`] bytes,
//! leaving the rest for the next frame ([`Inbox::pending`]).

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};

/// The most messages waiting to be read.
pub const MAX_QUEUED: usize = 256;

/// The most bytes of messages waiting to be read.
pub const MAX_QUEUED_BYTES: usize = 32 * 1024 * 1024;

/// The most messages one take reads.
pub const TAKE_MESSAGES: usize = 64;

/// The most bytes one take reads (it always reads at least one message).
pub const TAKE_BYTES: usize = 4 * 1024 * 1024;

/// A message from a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Incoming {
    /// The view whose webview it came from.
    pub key: String,
    /// The address of the page that sent it.
    pub url: String,
    /// What it said.
    pub body: String,
}

/// Where the pages' messages are posted from. Cheap to clone.
#[derive(Debug, Clone)]
pub struct Messenger {
    /// The host's inbox.
    sender: SyncSender<Incoming>,
    /// The bytes of the bodies waiting, shared with the inbox.
    queued: Arc<AtomicUsize>,
}

impl Messenger {
    /// Post `body`, which the page at `url` sent from the view `key`, or
    /// drop it when the inbox is full.
    pub fn post(&self, key: &str, url: &str, body: String) {
        let size = body.len();
        let before = self.queued.fetch_add(size, Ordering::AcqRel);
        if before + size > MAX_QUEUED_BYTES {
            self.queued.fetch_sub(size, Ordering::AcqRel);
            return;
        }
        let incoming = Incoming {
            key: key.to_owned(),
            url: url.to_owned(),
            body,
        };
        // Full (or the host is gone, once its webviews are): dropped.
        if self.sender.try_send(incoming).is_err() {
            self.queued.fetch_sub(size, Ordering::AcqRel);
        }
    }
}

/// The host's end: what was posted.
#[derive(Debug)]
pub struct Inbox {
    /// Where messages are posted.
    messenger: Messenger,
    /// What was posted.
    receiver: Receiver<Incoming>,
    /// A message read past the last take's byte budget, first next time.
    held: Option<Incoming>,
}

impl Default for Inbox {
    fn default() -> Self {
        Self::new()
    }
}

impl Inbox {
    /// An empty inbox.
    pub fn new() -> Self {
        let (sender, receiver) = mpsc::sync_channel(MAX_QUEUED);
        Self {
            messenger: Messenger {
                sender,
                queued: Arc::new(AtomicUsize::new(0)),
            },
            receiver,
            held: None,
        }
    }

    /// Where the adapter posts.
    pub fn messenger(&self) -> Messenger {
        self.messenger.clone()
    }

    /// What was posted since the last call, oldest first, up to this
    /// take's budget. Never blocks.
    pub fn take(&mut self) -> Vec<Incoming> {
        let mut out = Vec::new();
        let mut bytes = 0;
        while out.len() < TAKE_MESSAGES {
            let Some(next) = self.held.take().or_else(|| self.receiver.try_recv().ok()) else {
                break;
            };
            if !out.is_empty() && bytes + next.body.len() > TAKE_BYTES {
                self.held = Some(next);
                break;
            }
            bytes += next.body.len();
            self.messenger
                .queued
                .fetch_sub(next.body.len(), Ordering::AcqRel);
            out.push(next);
        }
        out
    }

    /// Whether messages are left for the next take.
    pub fn pending(&self) -> bool {
        self.held.is_some() || self.messenger.queued.load(Ordering::Acquire) > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn posted_messages_are_taken_in_order() {
        let mut inbox = Inbox::default();
        let messenger = inbox.messenger();
        messenger.post("p:a", "x://panel/p/i.html", "1".to_owned());
        messenger.post("p:b", "x://panel/p/i.html", "2".to_owned());
        assert!(inbox.pending());
        let taken = inbox.take();
        assert_eq!(
            taken.iter().map(|m| m.body.as_str()).collect::<Vec<_>>(),
            ["1", "2"]
        );
        assert_eq!(taken[0].key, "p:a");
        assert!(inbox.take().is_empty());
        assert!(!inbox.pending());
    }

    #[test]
    fn a_flood_is_dropped_past_the_bound() {
        let mut inbox = Inbox::default();
        let messenger = inbox.messenger();
        for n in 0..MAX_QUEUED + 10 {
            messenger.post("p:a", "u", n.to_string());
        }
        let mut taken = Vec::new();
        while inbox.pending() {
            let batch = inbox.take();
            assert!(batch.len() <= TAKE_MESSAGES);
            taken.extend(batch);
        }
        assert_eq!(taken.len(), MAX_QUEUED, "the overflow was dropped");
        assert_eq!(taken[0].body, "0");
        // Room again once read.
        messenger.post("p:a", "u", "again".to_owned());
        assert_eq!(inbox.take()[0].body, "again");
    }

    #[test]
    fn queued_bytes_are_bounded_and_each_take_has_a_budget() {
        let mut inbox = Inbox::default();
        let messenger = inbox.messenger();
        let big = "x".repeat(TAKE_BYTES - 10);
        messenger.post("p:a", "u", big.clone());
        messenger.post("p:a", "u", big.clone());
        let huge = "y".repeat(MAX_QUEUED_BYTES);
        messenger.post("p:a", "u", huge);
        // The first take reads one, holding the second for the next frame.
        assert_eq!(inbox.take().len(), 1);
        assert!(inbox.pending());
        assert_eq!(
            inbox.take(),
            [Incoming {
                key: "p:a".to_owned(),
                url: "u".to_owned(),
                body: big,
            }]
        );
        assert!(!inbox.pending(), "the huge one was never queued");
    }
}
