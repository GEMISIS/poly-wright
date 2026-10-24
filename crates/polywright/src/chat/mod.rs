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
//!
//! Lines come from a [`Keyboard`]; the binary's reads stdin on a thread of
//! its own ([`keyboard`]). When the input is a terminal, the session also
//! looks at what is typed during a wait: `/stop` stops the turn at once, and
//! `/quit` ends the wait and the session. Anything else typed then is kept
//! for when the wait is over. Piped input is a script, so it is taken one
//! line at a time, each after the last one's wait.

pub mod input;
pub mod keyboard;
pub mod render;
pub mod state;

use std::collections::VecDeque;
use std::io::Write;

use polywright_core::conversation::CreatorMode;
use polywright_core::{Command, Event, WorkerLink};

use crate::headless::{self, Listener};
use input::Input;
pub use keyboard::{Keyboard, StdinKeyboard, Typed};
pub use state::HELP;
use state::{ChatState, Plan, Reply, Request, Wait};

/// What the session prints before reading each line.
pub const PROMPT: &str = "you> ";

/// A conversation with the Project Agent over a keyboard and an output
/// stream.
pub struct Session<'a> {
    link: &'a WorkerLink,
    keyboard: &'a mut dyn Keyboard,
    /// Whether `/stop` and `/quit` act during a wait.
    interrupts: bool,
    out: &'a mut dyn Write,
    wait: &'a dyn Fn(),
    state: ChatState,
    /// What was typed during a wait, for when it is over.
    held: VecDeque<Typed>,
    /// The user asked to leave.
    quit: bool,
    start_creator: bool,
}

impl<'a> Session<'a> {
    /// A session on `link`, reading lines from `keyboard` and printing to
    /// `out`. With `interrupts` (the input is a terminal), `/stop` and
    /// `/quit` act during a wait. `wait` is called whenever the service has
    /// nothing new, and should return once it might have.
    pub fn new(
        link: &'a WorkerLink,
        keyboard: &'a mut dyn Keyboard,
        interrupts: bool,
        out: &'a mut dyn Write,
        wait: &'a dyn Fn(),
    ) -> Self {
        Self {
            link,
            keyboard,
            interrupts,
            out,
            wait,
            state: ChatState::default(),
            held: VecDeque::new(),
            quit: false,
            start_creator: false,
        }
    }

    /// A session that starts the new-project interview instead of reopening
    /// the project's current conversation.
    pub fn new_project(
        link: &'a WorkerLink,
        keyboard: &'a mut dyn Keyboard,
        interrupts: bool,
        out: &'a mut dyn Write,
        wait: &'a dyn Fn(),
    ) -> Self {
        let mut session = Self::new(link, keyboard, interrupts, out, wait);
        session.start_creator = true;
        session
    }

    /// Run until `/quit` or the end of the input.
    ///
    /// Fails if the service stops, or the input or `out` fails.
    pub fn run(&mut self) -> anyhow::Result<()> {
        let opening = [
            (Command::LoadSetup, Reply::Setup),
            (
                if self.start_creator {
                    Command::StartCreator(CreatorMode::NewProject)
                } else {
                    Command::OpenConversation
                },
                Reply::Conversation,
            ),
        ];
        for (command, reply) in opening {
            if !self.quit {
                self.perform(Request {
                    command,
                    wait: Wait::Reply(reply),
                })?;
            }
        }
        while !self.quit {
            self.prompt()?;
            match self.next_typed() {
                Typed::Line(line) => self.handle(&line)?,
                Typed::End => return Ok(()),
                Typed::Failed(error) => {
                    return Err(anyhow::Error::new(error).context("could not read the input"));
                }
            }
        }
        Ok(())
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

    /// What was typed during the last wait, or else the next line.
    fn next_typed(&mut self) -> Typed {
        match self.held.pop_front() {
            Some(typed) => typed,
            None => self.keyboard.next(),
        }
    }

    fn handle(&mut self, line: &str) -> anyhow::Result<()> {
        match self.state.plan(input::parse(line)) {
            Plan::Quit => self.quit = true,
            Plan::Say(text) => headless::write_text(self.out, &text)?,
            Plan::Send(request) => self.perform(request)?,
        }
        Ok(())
    }

    /// Send `request`'s command and print events until its wait is over.
    fn perform(&mut self, request: Request) -> anyhow::Result<()> {
        self.state.expect(request.wait);
        headless::send(self.link, request.command)?;
        let mut printer = Printer {
            link: self.link,
            state: &mut self.state,
            out: &mut *self.out,
            keyboard: &mut *self.keyboard,
            interrupts: self.interrupts,
            held: &mut self.held,
            quit: &mut self.quit,
        };
        headless::pump(self.link, self.wait, &mut printer)
    }
}

/// Prints each event as the state words it, and acts on what is typed
/// during the wait.
struct Printer<'s> {
    link: &'s WorkerLink,
    state: &'s mut ChatState,
    out: &'s mut dyn Write,
    keyboard: &'s mut dyn Keyboard,
    interrupts: bool,
    held: &'s mut VecDeque<Typed>,
    quit: &'s mut bool,
}

impl Printer<'_> {
    /// Act on `typed`: `/quit` ends the wait, `/stop` stops the turn, and
    /// anything else is kept for after the wait.
    fn take(&mut self, typed: Typed) -> anyhow::Result<()> {
        match typed {
            Typed::Line(line) => match input::parse(&line) {
                Input::Quit => *self.quit = true,
                Input::Stop => self.stop()?,
                _ => self.held.push_back(Typed::Line(line)),
            },
            other => self.held.push_back(other),
        }
        Ok(())
    }

    /// `/stop` now, leaving the wait for the turn's end.
    fn stop(&mut self) -> anyhow::Result<()> {
        let (command, text) = self.state.stop_now();
        if let Some(command) = command {
            headless::send(self.link, command)?;
        }
        headless::write_text(self.out, &text)
    }
}

impl Listener for Printer<'_> {
    fn event(&mut self, event: Event) -> anyhow::Result<()> {
        let text = self.state.apply(event);
        headless::write_text(self.out, &text)
    }

    fn between(&mut self) -> anyhow::Result<()> {
        while self.interrupts && !*self.quit {
            match self.keyboard.typed() {
                Some(typed) => self.take(typed)?,
                None => break,
            }
        }
        Ok(())
    }

    fn done(&self) -> bool {
        *self.quit || self.state.done()
    }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
