//! A panel button's work as its host reports it: which command or agent
//! call it is ([`ActionKey`]) and where it stands ([`ActionState`]).
//!
//! A `ctl.run` button's work is its command item; a `ctl.invoke` button's
//! is its agent on its items (and slot). The host keys every run and every
//! agent call the same way, so a button finds its own state, a status view
//! finds its command's or agent's, and a gallery badges the items an agent
//! is working on. Two buttons on different items (Regenerate the frog,
//! Regenerate the beetle) are two keys, and go independently.

use serde::{Deserialize, Serialize};

/// What a button starts: a command item, or an agent.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "type", content = "id", rename_all = "snake_case")]
pub enum ActionTarget {
    /// A `command` item, by key (`command/tests`).
    Command(String),
    /// An agent, by id.
    Agent(String),
}

/// One button's work: what it starts and on what.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ActionKey {
    /// The command or agent.
    pub target: ActionTarget,
    /// The items an agent call works on, by key; none for a command.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<String>,
    /// The one part of them it fills, when the button names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<String>,
}

impl ActionKey {
    /// The run of the `command` item `key`.
    pub fn command(key: &str) -> Self {
        Self {
            target: ActionTarget::Command(key.to_owned()),
            items: Vec::new(),
            slot: None,
        }
    }

    /// A call of `agent` on `items`, filling `slot` when it names one.
    pub fn agent(agent: &str, items: Vec<String>, slot: Option<String>) -> Self {
        Self {
            target: ActionTarget::Agent(agent.to_owned()),
            items,
            slot,
        }
    }

    /// Whether it works on the item `key`: an agent call on it, or the
    /// run of the command it is.
    pub fn touches(&self, key: &str) -> bool {
        match &self.target {
            ActionTarget::Command(command) => command == key,
            ActionTarget::Agent(_) => self.items.iter().any(|item| item == key),
        }
    }

    /// The agent it calls, when it is an agent call.
    pub fn agent_id(&self) -> Option<&str> {
        match &self.target {
            ActionTarget::Agent(agent) => Some(agent),
            ActionTarget::Command(_) => None,
        }
    }
}

/// Where a button's work stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ActionState {
    /// Pressed, and not heard of from the host yet.
    Starting,
    /// Waiting for the user: a command's approval in the panel's strip,
    /// an agent's question or approval in the conversation.
    Waiting,
    /// Going.
    Running,
    /// It ended as it should.
    Done,
    /// It ended badly.
    Failed {
        /// Why, in a sentence.
        reason: String,
    },
    /// The user stopped it (or denied its approval).
    Stopped,
}

impl ActionState {
    /// Whether it is still going: a press now would start nothing new.
    pub fn is_live(&self) -> bool {
        matches!(self, Self::Starting | Self::Waiting | Self::Running)
    }

    /// Its name, as a status badge shows it: `running`, `failed`.
    pub fn word(&self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Waiting => "waiting",
            Self::Running => "running",
            Self::Done => "done",
            Self::Failed { .. } => "failed",
            Self::Stopped => "stopped",
        }
    }
}

/// One button's work and where it stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    /// What it is.
    pub key: ActionKey,
    /// Where it stands.
    pub state: ActionState,
    /// What it is called (`Tests`, `sprite-artist on 1 item`).
    #[serde(default)]
    pub title: String,
    /// When it came to stand there, in milliseconds since the Unix epoch.
    #[serde(default)]
    pub since_ms: u64,
    /// What happened, in a line, once it ended ("Built in 12 s", "Build
    /// failed: no input files"); empty while it goes, or when the host
    /// says nothing more than its state.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub said: String,
    /// What a command's run has printed so far, while it runs: the end of
    /// it, both streams in the order their lines arrived, as its record
    /// keeps it once it ends. Empty while it has printed nothing, once it
    /// ended, and for an agent call.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub output: String,
    /// Which of a command's steps its run is on, while it runs one of a
    /// command with steps before it; none otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<RunStep>,
}

/// The step of a command a run is on: one of the steps it runs before the
/// command, or the command itself, which is the last.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunStep {
    /// Which it is, from 1.
    pub at: usize,
    /// How many there are, the command among them.
    pub of: usize,
    /// What it runs, its words joined by spaces (`cmake -S . -B build`).
    pub argv: String,
}

impl RunStep {
    /// The step in words: `Step 1 of 3: cmake -S . -B build`.
    pub fn words(&self) -> String {
        format!("Step {} of {}: {}", self.at, self.of, self.argv)
    }
}

/// The action keyed `key` among `actions`, if there is one.
pub fn find<'a>(actions: &'a [Action], key: &ActionKey) -> Option<&'a Action> {
    actions.iter().find(|action| action.key == *key)
}

/// The live actions among `actions` that work on the item `item`.
pub fn live_on<'a>(actions: &'a [Action], item: &'a str) -> impl Iterator<Item = &'a Action> {
    actions
        .iter()
        .filter(move |action| action.state.is_live() && action.key.touches(item))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(key: ActionKey, state: ActionState) -> Action {
        Action {
            key,
            state,
            title: String::new(),
            since_ms: 0,
            said: String::new(),
            output: String::new(),
            step: None,
        }
    }

    #[test]
    fn keys_say_what_they_touch() {
        let tests = ActionKey::command("command/tests");
        assert!(tests.touches("command/tests"));
        assert!(!tests.touches("sprite/frog"));
        assert_eq!(tests.agent_id(), None);
        let frog = ActionKey::agent("artist", vec!["sprite/frog".into()], Some("sheet".into()));
        assert!(frog.touches("sprite/frog"));
        assert!(!frog.touches("sprite/beetle"));
        assert_eq!(frog.agent_id(), Some("artist"));
        let beetle = ActionKey::agent("artist", vec!["sprite/beetle".into()], Some("sheet".into()));
        assert_ne!(frog, beetle, "different contexts are different keys");
    }

    #[test]
    fn states_are_live_until_they_end_and_have_words() {
        let all = [
            (ActionState::Starting, true, "starting"),
            (ActionState::Waiting, true, "waiting"),
            (ActionState::Running, true, "running"),
            (ActionState::Done, false, "done"),
            (
                ActionState::Failed {
                    reason: "exit 1".into(),
                },
                false,
                "failed",
            ),
            (ActionState::Stopped, false, "stopped"),
        ];
        for (state, live, word) in all {
            assert_eq!(state.is_live(), live, "{state:?}");
            assert_eq!(state.word(), word);
        }
    }

    #[test]
    fn actions_are_found_by_key_and_by_item() {
        let frog = ActionKey::agent("artist", vec!["sprite/frog".into()], None);
        let beetle = ActionKey::agent("artist", vec!["sprite/beetle".into()], None);
        let actions = vec![
            action(frog.clone(), ActionState::Running),
            action(beetle.clone(), ActionState::Done),
        ];
        assert_eq!(find(&actions, &frog).unwrap().state, ActionState::Running);
        assert!(find(&actions, &ActionKey::command("command/x")).is_none());
        assert_eq!(live_on(&actions, "sprite/frog").count(), 1);
        assert_eq!(live_on(&actions, "sprite/beetle").count(), 0, "ended");
        let text = serde_json::to_string(&actions[0]).unwrap();
        assert!(text.contains(r#""type":"agent""#), "{text}");
        let back: Action = serde_json::from_str(&text).unwrap();
        assert_eq!(back, actions[0]);
        let bare: Action = serde_json::from_str(
            r#"{"key":{"target":{"type":"command","id":"command/t"}},"state":{"state":"stopped"}}"#,
        )
        .unwrap();
        assert_eq!(bare.key, ActionKey::command("command/t"));
        assert_eq!(bare.state, ActionState::Stopped);
        assert!(bare.output.is_empty() && bare.step.is_none());
        assert!(!text.contains("output") && !text.contains("step"), "{text}");
    }

    #[test]
    fn a_live_run_carries_what_it_printed_and_its_step() {
        let mut live = action(ActionKey::command("command/build"), ActionState::Running);
        live.output = "configuring\nbuilding".into();
        live.step = Some(RunStep {
            at: 1,
            of: 3,
            argv: "cmake -S . -B build".into(),
        });
        let text = serde_json::to_string(&live).unwrap();
        let back: Action = serde_json::from_str(&text).unwrap();
        assert_eq!(back, live);
        assert_eq!(
            live.step.unwrap().words(),
            "Step 1 of 3: cmake -S . -B build"
        );
    }
}
