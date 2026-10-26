//! What the user types into `polywright chat`, read on a thread of its own.
//!
//! Reading a line blocks, and the session must not block on it while it
//! waits on the service: in a terminal, `/stop` and `/quit` act during a
//! wait. So [`StdinKeyboard`] reads lines on a thread and hands them over a
//! channel. The session looks for the next one while it prompts
//! ([`Keyboard::next`]) and between the service's events during a wait
//! ([`Keyboard::typed`]); neither blocks, so what the service says while the
//! prompt is up is printed as it arrives. The thread rings `wake` after each
//! line, so a wait in progress returns at once, and it stops reading at the end of the input,
//! after a read fails, and after `/quit`: it never takes input meant for
//! whatever runs after PolyWright.

use std::io::{self, BufRead};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

use polywright_core::Repaint;

use super::input::{self, Input};

/// One thing the user typed.
#[derive(Debug)]
pub enum Typed {
    /// A line, with its line ending.
    Line(String),
    /// The end of the input.
    End,
    /// Reading failed.
    Failed(io::Error),
}

/// Where a session's lines come from.
pub trait Keyboard {
    /// What the user typed at the prompt, without waiting: `None` while
    /// nothing more has been typed yet, and [`Typed::End`] once the input is
    /// over.
    fn next(&mut self) -> Option<Typed>;

    /// What the user has typed already, if anything, without waiting.
    fn typed(&mut self) -> Option<Typed>;
}

/// Lines read from stdin on a thread of their own.
pub struct StdinKeyboard {
    lines: Receiver<Typed>,
}

impl StdinKeyboard {
    /// Start reading `input` on its own thread, calling `wake` after each
    /// line it hands over.
    pub fn spawn(input: Box<dyn BufRead + Send>, wake: Repaint) -> Self {
        let (sender, lines) = mpsc::channel();
        let mut input = input;
        std::thread::Builder::new()
            .name("polywright-stdin".to_string())
            .spawn(move || read_lines(&mut *input, &sender, &*wake))
            .expect("the OS refused to start the thread that reads stdin");
        Self { lines }
    }
}

impl Keyboard for StdinKeyboard {
    fn next(&mut self) -> Option<Typed> {
        // The reader hangs up after the end, a failure or `/quit`: after any
        // of those, there is nothing more to read.
        match self.lines.try_recv() {
            Ok(typed) => Some(typed),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Typed::End),
        }
    }

    fn typed(&mut self) -> Option<Typed> {
        self.lines.try_recv().ok()
    }
}

/// Read `input` a line at a time into `sender`, calling `wake` after each,
/// until the input ends, a read fails, the user types `/quit`, or nobody is
/// listening any more.
pub fn read_lines(input: &mut dyn BufRead, sender: &Sender<Typed>, wake: &dyn Fn()) {
    loop {
        let typed = read_one(input);
        let more = matches!(&typed, Typed::Line(line) if input::parse(line) != Input::Quit);
        let sent = sender.send(typed).is_ok();
        wake();
        if !(more && sent) {
            return;
        }
    }
}

/// The next line of `input`.
fn read_one(input: &mut dyn BufRead) -> Typed {
    let mut line = String::new();
    match input.read_line(&mut line) {
        Ok(0) => Typed::End,
        Ok(_) => Typed::Line(line),
        Err(error) => Typed::Failed(error),
    }
}

#[cfg(test)]
#[path = "keyboard_tests.rs"]
mod tests;
