//! What a window does before it lets the user on: first-run setup, and on
//! every later launch a check that PolyWright is ready to use.
//!
//! ```text
//! Stage
//!   Checking            the first frames, until the launcher says what the
//!                       user has set up (never longer than CHECK_TIMEOUT)
//!   Onboarding          first-run setup, full window: "Make PolyWright
//!                       yours" questions, then "Get connected"
//!   Gate(Needs)         a setup sheet over the screen, for just what is
//!                       missing: a model connection, or the task runner
//!   Ready               the screen alone
//! ```
//!
//! The launcher answers `LoadUserSetup` at once (the providers, the user's
//! settings) and `CheckTaskRunner` when its check is done, each with the
//! whole [`UserSetup`]. A missing connection opens the sheet as soon as it is
//! known; a task runner found missing later opens it then, unless the user
//! chose to carry on without specialists. Nothing here waits: every answer
//! arrives as a launcher event.

pub(crate) mod connect;
pub(crate) mod gate;
pub(crate) mod onboarding;
pub(crate) mod steps;

use polywright_core::launcher::{LauncherCommand, LauncherEvent, LauncherSubject, UserSetup};
use polywright_core::settings::onboarding_due;
use polywright_core::setup::BackendStatus;

use crate::prefs::Prefs;
use connect::ConnectUi;
use onboarding::Onboarding;

/// The longest the window shows nothing while it waits to hear what the
/// user has set up, in seconds. The launcher answers in milliseconds; past
/// this, the screen shows and any setup sheet follows the answer.
pub(crate) const CHECK_TIMEOUT: f64 = 2.0;

/// Where the window is, before the user goes on.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Stage {
    /// Waiting to hear what the user has set up, since this time.
    Checking(Option<f64>),
    /// First-run setup, or setup run again from Settings.
    Onboarding(Box<Onboarding>),
    /// The setup sheet for what is missing.
    Gate(Needs),
    /// Nothing in the way.
    Ready,
}

/// What the setup sheet asks for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Needs {
    /// A model connection.
    pub(crate) key: bool,
    /// The task runner specialists run on.
    pub(crate) runner: bool,
}

impl Needs {
    /// What `setup` is missing, leaving out the task runner when the user
    /// chose to carry on without it.
    pub(crate) fn of(setup: &UserSetup, without_specialists: bool) -> Self {
        Self {
            key: !setup.connected,
            runner: !without_specialists && runner_missing(&setup.task_runner),
        }
    }

    /// Whether anything is missing.
    pub(crate) fn any(self) -> bool {
        self.key || self.runner
    }

    /// Both lists together.
    fn and(self, other: Self) -> Self {
        Self {
            key: self.key || other.key,
            runner: self.runner || other.runner,
        }
    }
}

/// Whether the task runner, as checked, keeps specialists from working.
/// Not checked yet is not missing.
pub(crate) fn runner_missing(status: &BackendStatus) -> bool {
    match status {
        BackendStatus::NotInstalled { .. } | BackendStatus::NeedsAttention { .. } => true,
        BackendStatus::Unknown | BackendStatus::Ready { .. } => false,
    }
}

/// The window's state before the user goes on, and what it knows of the
/// user's setup.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Welcome {
    /// Where the window is.
    pub(crate) stage: Stage,
    /// What the launcher last said the user has set up.
    pub(crate) setup: Option<UserSetup>,
    /// The connection cards' state: the key being pasted, checks in flight.
    pub(crate) connect: ConnectUi,
    /// Why a setting the user chose could not be saved.
    pub(crate) refusal: Option<String>,
}

impl Default for Welcome {
    fn default() -> Self {
        Self {
            stage: Stage::Checking(None),
            setup: None,
            connect: ConnectUi::default(),
            refusal: None,
        }
    }
}

impl Welcome {
    /// What the window asks the launcher first: the user's setup, then a
    /// check of the task runner.
    pub(crate) const FIRST_COMMANDS: [LauncherCommand; 2] = [
        LauncherCommand::LoadUserSetup,
        LauncherCommand::CheckTaskRunner,
    ];

    /// Whether the welcome takes the whole window: while checking, and
    /// during first-run setup.
    pub(crate) fn covers_screen(&self) -> bool {
        match self.stage {
            Stage::Checking(_) | Stage::Onboarding(_) => true,
            Stage::Gate(_) | Stage::Ready => false,
        }
    }

    /// Note the time while checking, and stop waiting once the launcher
    /// has taken longer than [`CHECK_TIMEOUT`] to answer. Returns the
    /// seconds left to wait, to schedule a frame for.
    pub(crate) fn tick(&mut self, now: f64) -> Option<f64> {
        let Stage::Checking(since) = &mut self.stage else {
            return None;
        };
        let since = *since.get_or_insert(now);
        let left = CHECK_TIMEOUT - (now - since);
        if left > 0.0 {
            return Some(left);
        }
        tracing::warn!("the launcher has not said what the user set up, so the window opens");
        self.stage = Stage::Ready;
        None
    }

    /// Take the launcher's event if it is the welcome's: the user's setup,
    /// and refusals about a key, a sign-in, the user's settings, or letting
    /// specialists use a provider. Anything else is handed back.
    pub(crate) fn apply(
        &mut self,
        event: LauncherEvent,
        prefs: &mut Prefs,
    ) -> Option<LauncherEvent> {
        match event {
            LauncherEvent::UserSetup(setup) => {
                self.update(setup, prefs);
                None
            }
            LauncherEvent::Refused {
                about: LauncherSubject::ApiKey,
                message,
            } => {
                self.connect.refused(message);
                None
            }
            LauncherEvent::Refused {
                about: LauncherSubject::SignIn,
                message,
            } => {
                self.connect.sign_in_refused(message);
                None
            }
            LauncherEvent::Refused {
                about: LauncherSubject::UserSetup,
                message,
            } => {
                self.refusal = Some(message);
                None
            }
            LauncherEvent::Refused {
                about: LauncherSubject::Preference(provider),
                message,
            } => {
                self.connect.prefer_refused(provider, message);
                None
            }
            other => Some(other),
        }
    }

    /// A new report of the user's setup: settle what was in flight, then
    /// move on from checking, or open the setup sheet for what is missing.
    fn update(&mut self, setup: UserSetup, prefs: &mut Prefs) {
        self.connect.settle(&setup);
        if let BackendStatus::Ready { .. } = setup.task_runner {
            prefs.without_specialists = false;
        }
        let needs = Needs::of(&setup, prefs.without_specialists);
        self.stage = match std::mem::replace(&mut self.stage, Stage::Ready) {
            Stage::Checking(_) if onboarding_due(setup.onboarding) => {
                Stage::Onboarding(Box::new(Onboarding::first_run()))
            }
            Stage::Checking(_) | Stage::Ready => gate_for(needs),
            Stage::Gate(open) => Stage::Gate(open.and(needs)),
            onboarding @ Stage::Onboarding(_) => onboarding,
        };
        self.setup = Some(setup);
    }

    /// Run first-run setup again, from Settings, starting from the user's
    /// current choices.
    pub(crate) fn run_again(&mut self, prefs: &Prefs) {
        self.connect = ConnectUi::default();
        self.refusal = None;
        let again = Onboarding::again(prefs, self.setup.as_ref());
        self.stage = Stage::Onboarding(Box::new(again));
    }
}

/// The sheet for `needs`, or nothing when nothing is missing.
fn gate_for(needs: Needs) -> Stage {
    if needs.any() {
        Stage::Gate(needs)
    } else {
        Stage::Ready
    }
}

#[cfg(test)]
mod tests;
