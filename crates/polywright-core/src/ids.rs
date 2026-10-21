//! Stable, time-ordered identifiers.
//!
//! Every entity PolyWright persists carries an id that is unique across
//! machines and sorts by creation time (UUID v7), so transcripts, tasks and
//! decisions from several people can later be merged without renumbering.

use serde::{Deserialize, Serialize};

/// A fresh time-ordered id with `prefix`, such as `task_0190f2...`.
pub fn new_id(prefix: &str) -> String {
    format!("{prefix}_{}", uuid::Uuid::now_v7().simple())
}

/// Identifies one Project Agent conversation. The default, an empty id,
/// names none.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ConversationId(pub String);

/// Identifies one message in a conversation.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct MessageId(pub String);

/// Identifies one specialist task.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct TaskId(pub String);

/// Identifies one question the Project Agent asked.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct QuestionId(pub String);

/// Identifies one entry in the decision ledger.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct DecisionId(pub String);

/// Identifies one reasoning turn of the Project Agent.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct TurnId(pub String);

/// Identifies one request for a model that can handle some content: the
/// capability check, and the connecting or scouting that follows it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CapabilityRequestId(pub String);

/// Identifies one project specialist the agent creator proposed.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SpecialistProposalId(pub String);

/// Identifies one item among the items of its kind. It names the item's
/// record file, so it is ASCII letters, digits, `-` and `_`: a generated
/// one, or a readable one such as `opening-scene`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ItemId(pub String);

impl ConversationId {
    /// A new conversation id.
    pub fn generate() -> Self {
        Self(new_id("conv"))
    }
}

impl MessageId {
    /// A new message id.
    pub fn generate() -> Self {
        Self(new_id("msg"))
    }
}

impl TaskId {
    /// A new task id.
    pub fn generate() -> Self {
        Self(new_id("task"))
    }
}

impl QuestionId {
    /// A new question id.
    pub fn generate() -> Self {
        Self(new_id("q"))
    }
}

impl DecisionId {
    /// A new decision id.
    pub fn generate() -> Self {
        Self(new_id("dec"))
    }
}

impl TurnId {
    /// A new turn id.
    pub fn generate() -> Self {
        Self(new_id("turn"))
    }
}

impl CapabilityRequestId {
    /// A new capability request id.
    pub fn generate() -> Self {
        Self(new_id("cap"))
    }
}

impl SpecialistProposalId {
    /// A new specialist proposal id.
    pub fn generate() -> Self {
        Self(new_id("prop"))
    }
}

impl ItemId {
    /// A new item id.
    pub fn generate() -> Self {
        Self(new_id("item"))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn assert_prefixed(id: &str, prefix: &str) {
        let hex = id.strip_prefix(prefix).unwrap_or_default();
        assert_eq!(hex.len(), 32, "{id}");
        assert!(hex.chars().all(|c| c.is_ascii_hexdigit()), "{id}");
    }

    #[test]
    fn a_new_id_is_its_prefix_then_32_hex_digits() {
        assert_prefixed(&new_id("thing"), "thing_");
    }

    #[test]
    fn every_kind_of_id_has_its_own_prefix() {
        assert_prefixed(&ConversationId::generate().0, "conv_");
        assert_prefixed(&MessageId::generate().0, "msg_");
        assert_prefixed(&TaskId::generate().0, "task_");
        assert_prefixed(&QuestionId::generate().0, "q_");
        assert_prefixed(&DecisionId::generate().0, "dec_");
        assert_prefixed(&TurnId::generate().0, "turn_");
        assert_prefixed(&CapabilityRequestId::generate().0, "cap_");
        assert_prefixed(&SpecialistProposalId::generate().0, "prop_");
        assert_prefixed(&ItemId::generate().0, "item_");
    }

    #[test]
    fn ids_are_unique_and_sort_by_creation() {
        let ids: Vec<TaskId> = (0..500).map(|_| TaskId::generate()).collect();
        let unique: BTreeSet<&TaskId> = ids.iter().collect();
        assert_eq!(unique.len(), ids.len());
        let mut sorted = ids.clone();
        sorted.sort();
        assert_eq!(sorted, ids);
    }

    #[test]
    fn ids_serialize_as_plain_strings() {
        let id = ConversationId("conv_1".to_string());
        assert_eq!(serde_json::to_string(&id).unwrap(), r#""conv_1""#);
        let back: ConversationId = serde_json::from_str(r#""conv_1""#).unwrap();
        assert_eq!(back, id);
    }
}
