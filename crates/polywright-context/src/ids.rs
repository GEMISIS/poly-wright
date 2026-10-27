//! The ids items and their provenance carry: time-ordered, unique across
//! machines (UUID v7), and safe as file names.

use serde::{Deserialize, Serialize};

/// A fresh time-ordered id with `prefix`, such as `task_0190f2...`.
pub fn new_id(prefix: &str) -> String {
    format!("{prefix}_{}", uuid::Uuid::now_v7().simple())
}

/// Identifies one specialist task.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct TaskId(pub String);

/// Identifies one item among the items of its kind. It names the item's
/// record file, so it is ASCII letters, digits, `-` and `_`: a generated
/// one, or a readable one such as `opening-scene`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ItemId(pub String);

impl TaskId {
    /// A new task id.
    pub fn generate() -> Self {
        Self(new_id("task"))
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
    use super::*;

    #[test]
    fn generated_ids_carry_their_prefix() {
        assert!(TaskId::generate().0.starts_with("task_"));
        assert!(ItemId::generate().0.starts_with("item_"));
        assert_eq!(new_id("x").len(), 34);
    }
}
