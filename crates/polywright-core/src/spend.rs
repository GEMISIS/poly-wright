//! What PolyWright's own model calls cost, and how a cost reads.
//!
//! PolyWright makes model calls of its own, in process: the Project
//! Agent's and the Project Creator's turns, and the vision model a panel's
//! look asks. In the live run of 2026-11-11 the setup's tasks summed to
//! $8.81 while 22 such turns were billed and shown nowhere. So each call's
//! cost is kept on the project's ledger of calls ([`CallLedger`],
//! [`CALLS_FILE`]), by what it was made for ([`CallFor`]): a
//! conversation's turns, a task's looks, or the choices of how pieces are
//! shown. A task's calls live on the
//! ledger and never on its record, which other work writes while they
//! come in, so none can be lost to a record written over, and one for a
//! task PolyWright no longer knows still counts. The setup conversation's
//! turns count on the record of setting up as well
//! ([`crate::creation::CreationRecord::turns`]).
//!
//! The rule is Leviath's: an unknown cost never reads as a number, and it
//! never erases a known one. Every sum keeps what was priced and, apart,
//! whether some part was not, by one rule ([`Spend::and`]): [`CallSpend`]
//! is a [`Spend`] with a count of calls, and a turn's usage carries one.
//! How a total reads is one rule too ([`spend_words`]): nothing spent is
//! not said; nothing priced but something unknown is [`UNKNOWN_COST`];
//! a floor reads "at least"; anything else is the sum.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::agents::Spend;
use crate::{ConversationId, TaskId};

/// The ledger's file, relative to `.polywright/`.
pub const CALLS_FILE: &str = "local/calls.json";

/// What a cost says when nothing of it was priced and some of it is
/// unknown.
pub const UNKNOWN_COST: &str = "cost unknown";

/// What some of PolyWright's own model calls cost between them: what was
/// priced and whether some was not, as a [`Spend`] keeps them, and how many
/// calls there were.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct CallSpend {
    /// What the priced calls cost, in millionths of a US dollar. Written
    /// as `micros` before 2026-11-12.
    #[serde(alias = "micros")]
    pub priced_micros: u64,
    /// Whether some call could not be priced, so `priced_micros` is a
    /// floor. Written as `unknown` before 2026-11-12.
    #[serde(alias = "unknown")]
    pub unpriced: bool,
    /// How many calls there were.
    pub calls: u64,
}

impl CallSpend {
    /// This and `other` together: their costs by [`Spend::and`], their
    /// calls added.
    pub fn and(self, other: CallSpend) -> CallSpend {
        let cost = self.spend().and(other.spend());
        CallSpend {
            priced_micros: cost.priced_micros,
            unpriced: cost.unpriced,
            calls: self.calls.saturating_add(other.calls),
        }
    }

    /// Whether no call was counted.
    pub fn is_empty(&self) -> bool {
        self.calls == 0
    }

    /// Its cost as a [`Spend`], to add to what tasks and agents cost: read
    /// once a call was counted, or once some earlier cost is known to be
    /// unknown.
    pub fn spend(&self) -> Spend {
        Spend {
            priced_micros: self.priced_micros,
            unpriced: self.unpriced,
            read: self.calls > 0 || self.unpriced,
        }
    }

    /// The whole cost, in millionths of a US dollar; `None` when some call
    /// could not be priced. No call cost nothing.
    pub fn cost_micros(&self) -> Option<u64> {
        (!self.unpriced).then_some(self.priced_micros)
    }
}

/// What a call of PolyWright's own was made for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CallFor {
    /// A turn of this conversation.
    Conversation(ConversationId),
    /// Work done for this task in process: its panel looks.
    Task(TaskId),
    /// Choosing which component shows a piece of a kind.
    Decide,
}

/// What the project's own model calls cost: each conversation's turns and
/// each task's calls, by its id. Kept in [`CALLS_FILE`], so a reopened
/// project reads back the same numbers without reading every transcript.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CallLedger {
    /// Each conversation's turns, by its id.
    pub conversations: BTreeMap<String, CallSpend>,
    /// Each task's calls, by its id.
    pub tasks: BTreeMap<String, CallSpend>,
    /// The calls that chose how pieces are shown.
    #[serde(skip_serializing_if = "CallSpend::is_empty")]
    pub decide: CallSpend,
    /// Whether what was spent before is unknown: the ledger's file could
    /// not be read, and was set aside, so every total is a floor.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub lost: bool,
}

impl CallLedger {
    /// What the calls made for `what` cost.
    pub fn of(&self, what: &CallFor) -> CallSpend {
        match what {
            CallFor::Conversation(id) => self.conversations.get(&id.0),
            CallFor::Task(id) => self.tasks.get(&id.0),
            CallFor::Decide => Some(&self.decide),
        }
        .copied()
        .unwrap_or_default()
    }

    /// What the turns of `conversation` cost.
    pub fn conversation(&self, conversation: &ConversationId) -> CallSpend {
        self.of(&CallFor::Conversation(conversation.clone()))
    }

    /// What the calls made for `task` cost.
    pub fn task(&self, task: &TaskId) -> CallSpend {
        self.of(&CallFor::Task(task.clone()))
    }

    /// Count `spent` toward `what`; what its calls cost now.
    pub fn add(&mut self, what: &CallFor, spent: CallSpend) -> CallSpend {
        let now = self.of(what).and(spent);
        self.set(what, now);
        now
    }

    /// Say that the calls made for `what` cost `spent` in all.
    pub fn set(&mut self, what: &CallFor, spent: CallSpend) {
        match what {
            CallFor::Conversation(id) => {
                self.conversations.insert(id.0.clone(), spent);
            }
            CallFor::Task(id) => {
                self.tasks.insert(id.0.clone(), spent);
            }
            CallFor::Decide => self.decide = spent,
        }
    }

    /// Every task's calls, together.
    pub fn tasks_total(&self) -> CallSpend {
        self.tasks
            .values()
            .fold(CallSpend::default(), |total, spent| total.and(*spent))
    }

    /// Every call made for no task, together: each conversation's turns
    /// and the choices of how pieces are shown. A floor once earlier
    /// spend is lost.
    pub fn chat(&self) -> CallSpend {
        let lost = CallSpend {
            unpriced: self.lost,
            ..self.decide
        };
        self.conversations
            .values()
            .fold(lost, |total, spent| total.and(*spent))
    }

    /// Every call it counts, together.
    pub fn total(&self) -> CallSpend {
        self.tasks_total().and(self.chat())
    }
}

/// A cost in millionths of a dollar, to the cent: `$0.29`; less than a
/// cent but more than nothing reads `<$0.01`.
pub fn dollars(micros: u64) -> String {
    match micros {
        1..10_000 => "<$0.01".to_string(),
        _ => format!("${:.2}", micros as f64 / 1_000_000.0),
    }
}

/// How `spend` reads wherever a cost or a total is said (the setup card,
/// History, an agent's page, the chat drawer, a task's card,
/// `polywright chat`): not at all when nothing was spent and nothing is
/// unknown; [`UNKNOWN_COST`] when nothing was priced but something is not
/// known (codex on a ChatGPT plan reports no price); "at least $X" when
/// part of it was priced and part not; the sum otherwise. Never "$0.00",
/// and never "at least $0.00".
pub fn spend_words(spend: &Spend) -> Option<String> {
    match (spend.priced_micros, spend.unpriced) {
        (0, false) => None,
        (0, true) => Some(UNKNOWN_COST.to_string()),
        (micros, true) => Some(format!("at least {}", dollars(micros))),
        (micros, false) => Some(dollars(micros)),
    }
}

/// [`spend_words`] for `micros` priced, and some part unknown when
/// `unknown`.
pub fn cost_words(micros: u64, unknown: bool) -> Option<String> {
    spend_words(&Spend {
        priced_micros: micros,
        unpriced: unknown,
        read: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `calls` calls that cost `micros`, some unpriced when `unknown`.
    fn spent(micros: u64, calls: u64, unknown: bool) -> CallSpend {
        CallSpend {
            priced_micros: micros,
            unpriced: unknown,
            calls,
        }
    }

    #[test]
    fn calls_add_up_and_one_nothing_priced_keeps_what_the_rest_cost() {
        let empty = CallSpend::default();
        assert!(empty.is_empty());
        assert!(!empty.spend().read);
        let priced = spent(1_200, 1, false).and(spent(300, 1, false));
        assert_eq!(priced, spent(1_500, 2, false));
        assert_eq!(priced.cost_micros(), Some(1_500));
        let floor = priced.and(spent(0, 1, true));
        assert_eq!(floor, spent(1_500, 3, true));
        assert_eq!(floor.cost_micros(), None);
        assert_eq!(floor.spend().priced_micros, 1_500);
        // Known to be unknown, with no call of its own: still said.
        assert!(spent(0, 0, true).spend().read);
    }

    #[test]
    fn a_sum_written_with_the_earlier_names_still_reads() {
        let old: CallSpend =
            serde_json::from_str(r#"{"micros":5,"calls":2,"unknown":true}"#).unwrap();
        assert_eq!(old, spent(5, 2, true));
        let text = serde_json::to_string(&old).unwrap();
        assert_eq!(text, r#"{"priced_micros":5,"unpriced":true,"calls":2}"#);
    }

    #[test]
    fn the_ledger_keeps_each_conversation_and_task_and_reads_back() {
        let one = CallFor::Conversation(ConversationId("conv_1".to_string()));
        let two = CallFor::Conversation(ConversationId("conv_2".to_string()));
        let look = CallFor::Task(TaskId("task_1".to_string()));
        let mut ledger = CallLedger::default();
        assert_eq!(ledger.of(&one), CallSpend::default());
        ledger.add(&one, spent(100, 1, false));
        assert_eq!(ledger.add(&one, spent(50, 1, false)), spent(150, 2, false));
        ledger.add(&two, spent(0, 1, true));
        ledger.add(&look, spent(30, 2, false));
        assert_eq!(
            ledger.conversation(&ConversationId("conv_1".to_string())),
            spent(150, 2, false)
        );
        assert_eq!(
            ledger.task(&TaskId("task_1".to_string())),
            spent(30, 2, false)
        );
        assert_eq!(ledger.tasks_total(), spent(30, 2, false));
        assert_eq!(ledger.chat(), spent(150, 3, true));
        assert_eq!(ledger.total(), spent(180, 5, true));
        let text = serde_json::to_string(&ledger).unwrap();
        assert!(!text.contains("lost"), "left out while nothing is");
        assert_eq!(serde_json::from_str::<CallLedger>(&text).unwrap(), ledger);
        // The choices of how pieces are shown are a line of their own,
        // counted with the calls made for no task.
        let mut chose = ledger.clone();
        assert_eq!(chose.of(&CallFor::Decide), CallSpend::default());
        chose.add(&CallFor::Decide, spent(7, 2, false));
        assert_eq!(chose.of(&CallFor::Decide), spent(7, 2, false));
        assert_eq!(chose.chat(), spent(157, 5, true));
        assert_eq!(chose.total(), spent(187, 7, true));
        let text = serde_json::to_string(&chose).unwrap();
        assert!(text.contains("\"decide\""), "{text}");
        assert_eq!(serde_json::from_str::<CallLedger>(&text).unwrap(), chose);
        let text = serde_json::to_string(&ledger).unwrap();
        assert!(!text.contains("decide"), "left out while nothing is");
        // A ledger or a sum written with fewer fields still reads.
        let old: CallLedger =
            serde_json::from_str(r#"{"conversations":{"conv_1":{"micros":5}}}"#).unwrap();
        assert_eq!(old.of(&one).priced_micros, 5);
        assert!(old.tasks.is_empty());
        // Earlier spend that is lost makes every total a floor.
        let lost = CallLedger {
            lost: true,
            ..ledger
        };
        assert!(lost.chat().unpriced && lost.total().unpriced);
        assert_eq!(lost.total().priced_micros, 180);
    }

    #[test]
    fn a_cost_reads_by_one_rule_and_never_as_nothing_or_a_floor_of_nothing() {
        assert_eq!(dollars(0), "$0.00");
        assert_eq!(dollars(9_999), "<$0.01");
        assert_eq!(dollars(290_654), "$0.29");
        assert_eq!(dollars(12_345_678), "$12.35");
        assert_eq!(cost_words(0, false), None, "nothing spent: not said");
        assert_eq!(cost_words(0, true).as_deref(), Some(UNKNOWN_COST));
        assert_eq!(
            cost_words(1_410_000, true).as_deref(),
            Some("at least $1.41")
        );
        assert_eq!(cost_words(1_410_000, false).as_deref(), Some("$1.41"));
        assert_eq!(spend_words(&Spend::default()), None);
    }
}
