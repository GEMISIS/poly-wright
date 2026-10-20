//! Where the pages' messages arrive: the adapter's IPC handlers post to a
//! [`Messenger`] (from any thread), and the host reads them on its own
//! thread with [`Inbox::take`].

use std::sync::mpsc::{self, Receiver, Sender};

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
    sender: Sender<Incoming>,
}

impl Messenger {
    /// Post `body`, which the page at `url` sent from the view `key`.
    pub fn post(&self, key: &str, url: &str, body: String) {
        let incoming = Incoming {
            key: key.to_owned(),
            url: url.to_owned(),
            body,
        };
        // The host is gone only once its webviews are, so nothing can post.
        let _ = self.sender.send(incoming);
    }
}

/// The host's end: what was posted.
#[derive(Debug)]
pub struct Inbox {
    /// Where messages are posted.
    messenger: Messenger,
    /// What was posted.
    receiver: Receiver<Incoming>,
}

impl Default for Inbox {
    fn default() -> Self {
        Self::new()
    }
}

impl Inbox {
    /// An empty inbox.
    pub fn new() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            messenger: Messenger { sender },
            receiver,
        }
    }

    /// Where the adapter posts.
    pub fn messenger(&self) -> Messenger {
        self.messenger.clone()
    }

    /// Everything posted since the last call, oldest first. Never blocks.
    pub fn take(&self) -> Vec<Incoming> {
        self.receiver.try_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn posted_messages_are_taken_in_order() {
        let inbox = Inbox::default();
        let messenger = inbox.messenger();
        messenger.post("p:a", "x://panel/p/i.html", "1".to_owned());
        messenger.post("p:b", "x://panel/p/i.html", "2".to_owned());
        let taken = inbox.take();
        assert_eq!(
            taken.iter().map(|m| m.body.as_str()).collect::<Vec<_>>(),
            ["1", "2"]
        );
        assert_eq!(taken[0].key, "p:a");
        assert!(inbox.take().is_empty());
    }
}
