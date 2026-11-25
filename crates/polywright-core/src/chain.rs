//! A plan of tasks in order, as the shell shows it: the steps one approval
//! started, each beginning when the one before has landed. The steps still
//! waiting have no task record yet, so they are listed from here.

use serde::{Deserialize, Serialize};

use crate::ConversationId;

/// Where one step of a plan stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChainStepState {
    /// Everything it started has landed.
    Landed,
    /// Its tasks are running, or what they made is landing.
    Running,
    /// It waits for the step before it.
    Queued,
}

/// One step of a plan: its tasks, in a line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChainStepView {
    /// What it runs, such as "level-designer: Lay out level 1".
    pub label: String,
    /// Where it stands.
    pub state: ChainStepState,
}

/// A plan under way.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChainView {
    /// Its id.
    pub id: String,
    /// The conversation it was approved in.
    pub conversation: ConversationId,
    /// Its steps, in the order they run.
    pub steps: Vec<ChainStepView>,
}

impl ChainView {
    /// Its steps still waiting, each with the label of the step it follows.
    pub fn queued(&self) -> Vec<(&str, &str)> {
        self.steps
            .windows(2)
            .filter(|pair| pair[1].state == ChainStepState::Queued)
            .map(|pair| (pair[1].label.as_str(), pair[0].label.as_str()))
            .collect()
    }
}

/// What a waiting step's row says under its label.
pub fn queued_after(after: &str) -> String {
    format!("Queued, after {after}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(label: &str, state: ChainStepState) -> ChainStepView {
        ChainStepView {
            label: label.to_owned(),
            state,
        }
    }

    #[test]
    fn the_waiting_steps_say_what_they_follow() {
        let chain = ChainView {
            id: "chain_1".to_owned(),
            conversation: ConversationId("c".to_owned()),
            steps: vec![
                step("tile-artist: Tiles", ChainStepState::Landed),
                step("level-designer: Level", ChainStepState::Running),
                step("coder: Load the level", ChainStepState::Queued),
            ],
        };
        assert_eq!(
            chain.queued(),
            [("coder: Load the level", "level-designer: Level")]
        );
        assert_eq!(
            queued_after("level-designer: Level"),
            "Queued, after level-designer: Level"
        );
        let text = serde_json::to_string(&chain).unwrap();
        assert_eq!(serde_json::from_str::<ChainView>(&text).unwrap(), chain);
        assert!(format!("{:?}", chain.clone()).contains("Queued"));
    }
}
