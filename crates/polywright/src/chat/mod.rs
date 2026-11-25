//! `polywright chat`: the Project Agent in the terminal.
//!
//! A [`Session`] talks to the same service the window runs, through a
//! [`WorkerLink`]. It asks for the setup report and opens the latest
//! conversation, prints both, and reads the inbox, the tasks and the
//! workspace as the window does, then reads one line at a time: plain text
//! goes to the Project Agent, and slash commands answer questions, approve
//! or deny what a task asks, apply or discard a task's changes, and list
//! tasks and decisions, and answer model requests, agent proposals, inbox
//! entries, the Project Agent's bug report drafts, setup's Try again, files
//! a landing left to the user and proposed panels ([`HELP`] lists them, and
//! `/help` adds the last five's while one waits). Reply text is printed as it
//! streams in, or once, whole, when the output is not a terminal, question
//! options are numbered, each task's status is a line of its own, with its
//! stage and, once it finishes, the files it changed, and setting a project
//! up prints a line per step as it moves on ([`creation`]) and each model
//! request with its choices ([`capability`]). A bug report is made by the
//! injected [`Reporter`], as the launcher makes it for the window.
//!
//! What a line means and what each event prints is decided by
//! [`state::ChatState`], which does no I/O. After each command the session
//! pumps events until that state says the wait is over (see
//! [`state`]), calling the injected `wait` between polls, so nothing spins.
//!
//! Lines come from a [`Keyboard`]; the binary's reads stdin on a thread of
//! its own ([`keyboard`]). The prompt waits on the service too: what it says
//! while nobody types (a scout finishing, a question, a step of setting up)
//! is printed as it arrives, with the prompt again after it. The session also looks at what is typed during a
//! wait: `/stop` stops the turn at once, and in a terminal `/quit` ends the
//! wait and the session. Anything else typed then is kept for when the wait
//! is over, so piped input, a script, is still taken one line at a time,
//! each after the last one's wait (its `/quit` too).
//!
//! When the input ends while the project is being set up, the session waits
//! for setting up to be over (or to need the user) before it leaves.

pub mod bundle;
pub mod capability;
pub mod creation;
pub mod help;
pub mod input;
pub mod keyboard;
pub mod panel_proposals;
pub mod render;
pub mod reply;
pub mod shown;
pub mod state;

use std::collections::VecDeque;
use std::io::Write;

use polywright_core::conversation::CreatorMode;
use polywright_core::{Command, Event, WorkerLink};

use crate::headless::{self, Listener};
pub use bundle::{BundleReporter, NoReporter, Reporter};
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
    /// Whether the prompt is the last thing printed.
    prompted: bool,
    /// Makes the bug reports `/report send` asks for.
    reporter: &'a dyn Reporter,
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
        let mut state = ChatState::default();
        state.terminal = interrupts;
        Self {
            link,
            keyboard,
            interrupts,
            out,
            wait,
            state,
            held: VecDeque::new(),
            quit: false,
            start_creator: false,
            prompted: false,
            reporter: &NoReporter,
        }
    }

    /// Make the bug reports `/report send` asks for with `reporter`; without
    /// one, making a report says it can't be made here.
    pub fn reporter(mut self, reporter: &'a dyn Reporter) -> Self {
        self.reporter = reporter;
        self
    }

    /// Print each reply once, whole, when it ends, rather than as it
    /// streams: for an output that is not a terminal.
    pub fn whole_replies(mut self, whole: bool) -> Self {
        self.state.stream.whole = whole;
        self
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
            // What waits on the user, as the window reads it when it
            // opens, so a first piped answer finds it: the inbox, the files
            // of tasks' landings left to the user, and proposed panels (a
            // read that starts no panel host).
            (Command::LoadInbox, Reply::Inbox),
            (Command::LoadTasks, Reply::TaskList),
            (Command::ReadWorkspace, Reply::Workspace),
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
            match self.next_typed()? {
                Typed::Line(line) => self.handle(&line)?,
                Typed::End => return self.finish_setting_up(),
                Typed::Failed(error) => {
                    return Err(anyhow::Error::new(error).context("could not read the input"));
                }
            }
        }
        Ok(())
    }

    /// At the end of the input: if setting the project up is in hand, wait
    /// for that to be over first, so a script that ends with the interview
    /// still sees its project set up.
    ///
    /// Nobody is left to answer then: the wait goes on while setting up
    /// still moves by itself, and when what is left waits on the user, the
    /// session says what and where to answer it, and leaves. A project
    /// whose setup is over, with nothing of it running again, ends at once
    /// and says nothing more, as one never set up does: what it left for
    /// the user (agents to try again, a proposal) was printed when it
    /// arrived, whether as the session opened or later. A paused setup is
    /// waited for only while a run it already had still goes, and the
    /// session leaves saying it is still paused, and how it is continued.
    fn finish_setting_up(&mut self) -> anyhow::Result<()> {
        if self.state.setup_in_hand() || self.state.setup_paused() {
            self.state.input_over = true;
            let going_on = self.state.going_on();
            let going_on = self.state.say(going_on);
            headless::write_text(self.out, &going_on)?;
            self.perform_all(Vec::new(), Wait::Settle)?;
            let left = self.state.left_waiting();
            let left = self.state.say(left);
            headless::write_text(self.out, &left)?;
        }
        Ok(())
    }

    /// Print whatever arrived while the user was typing, then the prompt,
    /// unless a reply is still streaming: then the prompt follows its end.
    fn prompt(&mut self) -> anyhow::Result<()> {
        let mut text = String::new();
        for event in self.link.drain() {
            text.push_str(&self.state.apply(event));
        }
        self.prompted = !self.state.mid_reply();
        if self.prompted {
            text.push_str(PROMPT);
        }
        headless::write_text(self.out, &text)
    }

    /// What was typed during the last wait, or else the next line. While
    /// the prompt waits for it, whatever the service says (a scout that
    /// finished, a request or a question, a step of setting up) is printed
    /// as it arrives, followed by the prompt again, so nobody sits at a
    /// prompt that has news behind it.
    fn next_typed(&mut self) -> anyhow::Result<Typed> {
        if let Some(typed) = self.held.pop_front() {
            return Ok(typed);
        }
        let mut idle = Idle {
            state: &mut self.state,
            out: &mut *self.out,
            keyboard: &mut *self.keyboard,
            typed: None,
            prompted: self.prompted,
        };
        headless::pump(self.link, self.wait, &mut idle)?;
        Ok(idle.typed.unwrap_or(Typed::End))
    }

    fn handle(&mut self, line: &str) -> anyhow::Result<()> {
        match self.state.plan(input::parse(line)) {
            Plan::Quit => self.quit = true,
            Plan::Say(text) => {
                let text = self.state.say(text);
                headless::write_text(self.out, &text)?;
            }
            Plan::Send(request) => self.perform(request)?,
            Plan::Build(build) => {
                let making = format!("bug report draft {}: making the report...\n", build.number);
                let making = self.state.say(making);
                headless::write_text(self.out, &making)?;
                let made = self.reporter.make(&build.draft);
                let text = self.state.report_built(build, made);
                headless::write_text(self.out, &text)?;
            }
            Plan::SendAll {
                said,
                commands,
                wait,
            } => {
                let said = self.state.say(said);
                headless::write_text(self.out, &said)?;
                self.perform_all(commands, wait)?;
            }
        }
        Ok(())
    }

    /// Send `request`'s command and print events until its wait is over.
    fn perform(&mut self, request: Request) -> anyhow::Result<()> {
        self.perform_all(vec![request.command], request.wait)
    }

    /// Send `commands`, in order, and print events until `wait` is over.
    fn perform_all(&mut self, commands: Vec<Command>, wait: Wait) -> anyhow::Result<()> {
        self.state.expect(wait);
        for command in commands {
            headless::send(self.link, command)?;
        }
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

/// Waits at the prompt for the next line, printing each event as the state
/// words it in the meantime, then the prompt again.
struct Idle<'s> {
    state: &'s mut ChatState,
    out: &'s mut dyn Write,
    keyboard: &'s mut dyn Keyboard,
    /// The line, once typed.
    typed: Option<Typed>,
    /// Whether the prompt is the last thing printed.
    prompted: bool,
}

impl Listener for Idle<'_> {
    fn event(&mut self, event: Event) -> anyhow::Result<()> {
        let text = self.state.apply(event);
        if text.is_empty() {
            return Ok(());
        }
        // The news starts on a line of its own, not after the prompt.
        let lead = if self.prompted { "\n" } else { "" };
        self.prompted = false;
        headless::write_text(self.out, &format!("{lead}{text}"))
    }

    fn between(&mut self) -> anyhow::Result<()> {
        // Only asked while nothing has been typed: the wait ends with a line.
        // A reply still streaming is not cut into by the prompt: in run 8
        // each piece came out with a prompt after it.
        self.typed = self.keyboard.next();
        if !self.prompted && self.typed.is_none() && !self.state.mid_reply() {
            self.prompted = true;
            headless::write_text(self.out, PROMPT)?;
        }
        Ok(())
    }

    fn done(&self) -> bool {
        self.typed.is_some()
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
    /// Act on `typed`: `/stop` stops the turn, in a terminal `/quit` ends
    /// the wait, and anything else is kept for after the wait.
    fn take(&mut self, typed: Typed) -> anyhow::Result<()> {
        match typed {
            Typed::Line(line) => match input::parse(&line) {
                Input::Quit if self.interrupts => *self.quit = true,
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
        while !*self.quit {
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

#[cfg(test)]
#[path = "offers_tests.rs"]
mod offers_tests;

#[cfg(test)]
#[path = "coverage_tests.rs"]
mod coverage_tests;

#[cfg(test)]
#[path = "asks_tests.rs"]
mod asks_tests;

#[cfg(test)]
#[path = "jobs_tests.rs"]
mod jobs_tests;

#[cfg(test)]
#[path = "setup_over_tests.rs"]
mod setup_over_tests;
