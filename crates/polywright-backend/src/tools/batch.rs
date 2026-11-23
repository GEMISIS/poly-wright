//! A dispatch for several items at once ([`DispatchCall`]).

use serde::{Deserialize, Serialize};

#[cfg(doc)]
use super::DISPATCH_SPECIALIST;
use super::DispatchArgs;

/// A [`DISPATCH_SPECIALIST`] call as the Project Agent makes it: one task,
/// or the same task once for each of several items to fill.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DispatchCall {
    /// The task.
    #[serde(flatten)]
    pub args: DispatchArgs,
    /// Several items the specialist fills, each as `kind/id`, in place of
    /// `target`: one task starts for each, asked about once.
    #[serde(default)]
    pub targets: Vec<String>,
}
