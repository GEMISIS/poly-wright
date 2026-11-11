//! How `polywright chat` prints the Project Agent's reply as it streams.
//!
//! In a terminal each piece is printed as it comes, on one line that stays
//! open until the reply's round ends: the agent's full message for that
//! round (which the service posts before any tool call it makes, so the
//! line closes before a silent call runs), the turn's end, or anything
//! else printed. When the output is not a terminal ([`Stream::whole`]) the
//! pieces are held and printed once, whole: in run 8 each piece came out on
//! a line of its own. Held text is printed before anything else is, so the
//! output keeps the order a terminal shows.

/// The reply being streamed, and the line it is on.
#[derive(Debug, Default)]
pub struct Stream {
    /// Whether a reply is held and printed whole rather than streamed.
    pub whole: bool,
    /// Reply text is being streamed on the current line.
    in_reply: bool,
    /// The reply so far, held while [`Stream::whole`].
    held: String,
    /// Reply text came since the agent's last full message, which
    /// therefore repeats it.
    streamed: bool,
    /// The last thing printed did not end its line.
    line_open: bool,
}

impl Stream {
    /// Whether a streamed reply's line is open: the prompt waits for its
    /// end rather than cut into it.
    pub fn mid_reply(&self) -> bool {
        self.in_reply
    }

    /// More of the reply: what to print for it now.
    pub fn delta(&mut self, text: &str) -> String {
        self.streamed = true;
        if self.whole {
            self.held.push_str(text);
            return String::new();
        }
        let mut out = String::new();
        if !self.in_reply {
            out = self.close();
            out.push_str("agent: ");
            self.in_reply = true;
        }
        out.push_str(text);
        self.line_open = !text.ends_with('\n');
        out
    }

    /// What comes before anything else is printed: the held reply, whole
    /// (nothing when it is only whitespace), and the end of an open line.
    pub fn close(&mut self) -> String {
        let held = std::mem::take(&mut self.held);
        let mut out = match held.trim().is_empty() {
            true => String::new(),
            false => format!("agent: {}\n", held.trim()),
        };
        if self.line_open {
            out.push('\n');
        }
        self.line_open = false;
        self.in_reply = false;
        out
    }

    /// A turn started: nothing of it was streamed yet.
    pub fn turn_started(&mut self) {
        self.streamed = false;
    }

    /// The agent's full message came: whether it repeats what was
    /// streamed, which then needs only [`Stream::close`].
    pub fn full_message(&mut self) -> bool {
        std::mem::take(&mut self.streamed)
    }

    /// A conversation opened: what was streamed or held before is gone.
    pub fn reset(&mut self) {
        self.streamed = false;
        self.held.clear();
    }
}
