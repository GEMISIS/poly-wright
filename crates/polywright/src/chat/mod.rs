//! `polywright chat`: the Project Agent in the terminal.
//!
//! A [`Session`] talks to the same service the window runs, through a
//! [`WorkerLink`]. It asks for the setup report and opens the latest
//! conversation, prints both, then reads one line at a time: plain text goes
//! to the Project Agent, and slash commands answer questions, approve or
//! deny what a task asks, apply or discard a task's changes, and list tasks
//! and decisions ([`HELP`] lists them). Reply text is printed as it streams
//! in, question options are numbered, and each task's status is a line of
//! its own, with its stage and, once it finishes, the files it changed.
//!
//! What a line means and what each event prints is decided by
//! [`state::ChatState`], which does no I/O. After each command the session
//! pumps events until that state says the wait is over (see
//! [`state`]), calling the injected `wait` between polls, so nothing spins.

pub mod input;
pub mod render;
pub mod state;

use std::io::{BufRead, Write};

use anyhow::Context;
use polywright_core::{Command, Event, WorkerLink};

use crate::headless::{self, Listener};
pub use state::HELP;
use state::{ChatState, Plan, Reply, Request, Wait};

/// What the session prints before reading each line.
pub const PROMPT: &str = "you> ";

/// A conversation with the Project Agent over a terminal-like pair of
/// streams.
pub struct Session<'a> {
    link: &'a WorkerLink,
    input: &'a mut dyn BufRead,
    out: &'a mut dyn Write,
    wait: &'a dyn Fn(),
    state: ChatState,
}

/// Whether the session goes on after a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flow {
    Continue,
    Quit,
}

impl<'a> Session<'a> {
    /// A session on `link`, reading lines from `input` and printing to `out`.
    /// `wait` is called whenever the service has nothing new, and should
    /// return once it might have.
    pub fn new(
        link: &'a WorkerLink,
        input: &'a mut dyn BufRead,
        out: &'a mut dyn Write,
        wait: &'a dyn Fn(),
    ) -> Self {
        Self {
            link,
            input,
            out,
            wait,
            state: ChatState::default(),
        }
    }

    /// Run until `/quit` or the end of the input.
    ///
    /// Fails if the service stops, or `input` or `out` fails.
    pub fn run(&mut self) -> anyhow::Result<()> {
        let opening = [
            (Command::LoadSetup, Reply::Setup),
            (Command::OpenConversation, Reply::Conversation),
        ];
        for (command, reply) in opening {
            self.perform(Request {
                command,
                wait: Wait::Reply(reply),
            })?;
        }
        loop {
            self.prompt()?;
            let Some(line) = self.read_line()? else {
                return Ok(());
            };
            if self.handle(&line)? == Flow::Quit {
                return Ok(());
            }
        }
    }

    /// Print whatever arrived while the user was typing, then the prompt.
    fn prompt(&mut self) -> anyhow::Result<()> {
        let mut text = String::new();
        for event in self.link.drain() {
            text.push_str(&self.state.apply(event));
        }
        text.push_str(PROMPT);
        headless::write_text(self.out, &text)
    }

    /// The next line, or `None` at the end of the input.
    fn read_line(&mut self) -> anyhow::Result<Option<String>> {
        let mut line = String::new();
        let read = self
            .input
            .read_line(&mut line)
            .context("could not read the input")?;
        Ok((read > 0).then_some(line))
    }

    fn handle(&mut self, line: &str) -> anyhow::Result<Flow> {
        match self.state.plan(input::parse(line)) {
            Plan::Quit => return Ok(Flow::Quit),
            Plan::Say(text) => headless::write_text(self.out, &text)?,
            Plan::Send(request) => self.perform(request)?,
        }
        Ok(Flow::Continue)
    }

    /// Send `request`'s command and print events until its wait is over.
    fn perform(&mut self, request: Request) -> anyhow::Result<()> {
        self.state.expect(request.wait);
        headless::send(self.link, request.command)?;
        let mut printer = Printer {
            state: &mut self.state,
            out: &mut *self.out,
        };
        headless::pump(self.link, self.wait, &mut printer)
    }
}

/// Prints each event as the state words it.
struct Printer<'s, 'o> {
    state: &'s mut ChatState,
    out: &'o mut dyn Write,
}

impl Listener for Printer<'_, '_> {
    fn event(&mut self, event: Event) -> anyhow::Result<()> {
        let text = self.state.apply(event);
        headless::write_text(self.out, &text)
    }

    fn done(&self) -> bool {
        self.state.done()
    }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
