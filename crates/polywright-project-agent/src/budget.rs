//! How much the Project Agent may do in its own turn before it hands the
//! rest to a task.
//!
//! The conversation is for answers and plans; anything that takes more than
//! a few seconds belongs to a specialist. Past [`INLINE_ROUNDS`] tool rounds
//! or [`INLINE_MS`] of one turn without a hand-off, the round's last tool
//! result tells the agent to hand the rest off now. Whatever it does, a turn
//! still stops at [`crate::turn::MAX_TOOL_ROUNDS`].

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use polywright_backend::TurnItem;
use polywright_backend::tools::{ASK_USER, CREATE_SPECIALIST, DISPATCH_SPECIALIST, FOLLOW_UP_TASK};
use polywright_core::ConversationId;
use polywright_core::conversation::ConversationKind;

use crate::service::Service;
use crate::turn::conversation;

/// Tool rounds in one turn, without a hand-off, after which the agent is
/// told to hand the rest to a task: room for a few reads, a third of [`crate::turn::MAX_TOOL_ROUNDS`].
pub(crate) const INLINE_ROUNDS: u32 = 8;

/// Milliseconds of one turn, its model calls included, after which the
/// same: "more than a few seconds", with room for one slow model call. A
/// turn ends while it waits on the user, so that wait never counts.
pub(crate) const INLINE_MS: u64 = 20_000;

/// The calls that hand work off or check in with the user, which start the
/// inline budget again when they do not fail.
pub(crate) const HAND_OFFS: [&str; 5] = [
    DISPATCH_SPECIALIST,
    polywright_backend::tools::RUN,
    FOLLOW_UP_TASK,
    CREATE_SPECIALIST,
    ASK_USER,
];

/// What a round's last tool result ends with once the turn is past its
/// inline budget.
pub(crate) const HAND_OFF_NOW: &str = "\n\n[PolyWright: this turn is past its inline budget \
    (a few tool rounds or seconds). Hand what remains to a task now with dispatch_specialist, \
    or create_specialist when no specialist fits, and tell the user; if only your reply is \
    left, give it.]";

/// What one turn has spent.
#[derive(Debug)]
pub(crate) struct Budget {
    /// When the turn, or its work since the last hand-off, started.
    started: Instant,
    /// Tool rounds since then.
    rounds: u32,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            started: Instant::now(),
            rounds: 0,
        }
    }
}

/// Whether `call` handed work off: a [`HAND_OFFS`] call that waits, or
/// whose `result` is not an error.
pub(crate) fn hands_off(call: &str, result: Option<&TurnItem>) -> bool {
    HAND_OFFS.contains(&call)
        && !matches!(result, Some(TurnItem::ToolResult { is_error: true, .. }))
}

impl Service {
    /// Count a tool round of a Project Agent turn whose calls `handed_off`
    /// work or not. Past the inline budget, the round's last result, in
    /// `results`, ends with [`HAND_OFF_NOW`]. The Project Creator, which
    /// has no one to hand off to, is not counted.
    pub(crate) fn spend(
        &self,
        id: &ConversationId,
        kind: ConversationKind,
        handed_off: bool,
        results: &mut [TurnItem],
    ) {
        if kind != ConversationKind::ProjectAgent {
            return;
        }
        let limit = Duration::from_millis(self.inline_ms.load(Ordering::SeqCst));
        let mut state = self.state();
        let budget = &mut conversation(&mut state, id).budget;
        if handed_off {
            budget.started = Instant::now();
            budget.rounds = 0;
            return;
        }
        budget.rounds += 1;
        let spent = budget.rounds >= INLINE_ROUNDS || budget.started.elapsed() >= limit;
        if spent && let Some(TurnItem::ToolResult { output, .. }) = results.last_mut() {
            output.push_str(HAND_OFF_NOW);
        }
    }
}
