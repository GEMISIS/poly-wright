//! The decision policy's vocabulary: one-way and two-way doors, the user's
//! autonomy preferences, and the ledger every decision is recorded in.
//!
//! A one-way door is hard or expensive to reverse, so PolyWright always asks
//! before walking through one. A two-way door is cheap to undo; whether to ask
//! depends on the user's preference for that kind of decision. Either way,
//! nothing is decided silently: every assumption lands in the ledger.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::{ConversationId, DecisionId, TaskId};

/// How reversible a decision is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Door {
    /// Hard or expensive to reverse: always confirmed with the user.
    OneWay,
    /// Cheap to reverse: confirmed or not according to the user's preference.
    TwoWay,
}

/// How much a decision matters to the product.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Impact {
    /// A detail the user is unlikely to care about.
    Low,
    /// Something the user would want to weigh in on.
    High,
}

/// What a decision is about. Some categories are one-way doors by definition,
/// whatever the model claims; see [`DecisionCategory::always_one_way`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecisionCategory {
    /// Product behaviour and scope.
    Product,
    /// User-facing design and copy.
    Design,
    /// Code structure inside the existing architecture.
    Code,
    /// Tests and verification.
    Testing,
    /// Adding, removing or upgrading dependencies.
    Dependencies,
    /// Architecture, core technology and frameworks.
    Architecture,
    /// The data model and stored data, including migrations.
    Data,
    /// Deleting or overwriting work outside a revertible task branch.
    Destructive,
    /// Pushing, publishing, deploying, or sending anything off the machine.
    External,
    /// Spending money or opting into data sharing.
    Spending,
    /// Credentials, secrets and access.
    Security,
    /// Licensing.
    Licensing,
    /// The user's tools and setup, such as their Leviath installation.
    Environment,
    /// Anything else.
    Other,
}

impl DecisionCategory {
    /// Whether every decision in this category is a one-way door. The policy
    /// enforces this floor: neither the model nor a preference can lower it.
    pub fn always_one_way(self) -> bool {
        matches!(
            self,
            Self::Architecture
                | Self::Data
                | Self::Destructive
                | Self::External
                | Self::Spending
                | Self::Security
                | Self::Licensing
                | Self::Environment
        )
    }
}

/// How much the user wants to be consulted on two-way doors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutonomyLevel {
    /// Ask about two-way doors too, and explain the options.
    GuideMe,
    /// Ask about high-impact two-way doors; proceed on low-impact ones,
    /// showing the assumption.
    #[default]
    Balanced,
    /// Proceed on every two-way door, showing the assumptions. One-way doors
    /// are still always confirmed.
    Autonomous,
}

/// A per-category override of the autonomy level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CategoryRule {
    /// Always ask about this category.
    AlwaysAsk,
    /// Proceed on two-way doors in this category without asking.
    Proceed,
}

/// The user's decision preferences, for one project or as their default.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preferences {
    /// The overall autonomy level, or `None` to inherit the user default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub autonomy: Option<AutonomyLevel>,
    /// Overrides for particular categories.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub categories: BTreeMap<DecisionCategory, CategoryRule>,
}

/// Who made a decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecidedBy {
    /// The user chose.
    User,
    /// The Project Agent proceeded on a two-way door, as the user's
    /// preferences allow.
    Agent,
}

/// Where a decision stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecisionStatus {
    /// Waiting for the user.
    Pending,
    /// In effect.
    Accepted,
    /// The user said no.
    Rejected,
    /// Replaced by a later decision.
    Superseded,
}

/// One entry in the decision ledger, `.polywright/decisions.jsonl`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecisionRecord {
    /// The decision's id.
    pub id: DecisionId,
    /// When it was recorded.
    pub at: DateTime<Utc>,
    /// The conversation it came from, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation: Option<ConversationId>,
    /// The task it belongs to, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<TaskId>,
    /// What was decided, in one line.
    pub summary: String,
    /// The option chosen, or the assumption made.
    pub choice: String,
    /// Why.
    pub rationale: String,
    /// How reversible it is.
    pub door: Door,
    /// What it is about.
    pub category: DecisionCategory,
    /// How much it matters.
    pub impact: Impact,
    /// Who decided.
    pub decided_by: DecidedBy,
    /// Where it stands.
    pub status: DecisionStatus,
    /// How to undo it, when it is a two-way door.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revert: Option<String>,
}
