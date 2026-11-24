//! A dispatch for several items at once, and what follows it in order
//! ([`DispatchCall`]).

use serde::{Deserialize, Serialize};

#[cfg(doc)]
use super::DISPATCH_SPECIALIST;
use super::DispatchArgs;

/// The most steps one call plans: its own dispatch and three after it.
pub const MAX_STEPS: usize = 4;

/// A [`DISPATCH_SPECIALIST`] call as the Project Agent makes it: one task,
/// or the same task once for each of several items to fill, and the
/// dispatches that follow it in order, each once the one before has landed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DispatchCall {
    /// The task.
    #[serde(flatten)]
    pub args: DispatchArgs,
    /// Several items the specialist fills, each as `kind/id`, in place of
    /// `target`: one task starts for each, asked about once.
    #[serde(default)]
    pub targets: Vec<String>,
    /// What runs after this has landed, in order: each step starts when
    /// the one before it has landed, and none when one fails.
    #[serde(default)]
    pub then: Vec<DispatchStep>,
}

/// One later step of a [`DispatchCall`]: a dispatch as the call's own is,
/// with no steps of its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DispatchStep {
    /// The task.
    #[serde(flatten)]
    pub args: DispatchArgs,
    /// Several items the specialist fills, in place of `target`.
    #[serde(default)]
    pub targets: Vec<String>,
}
