//! The Agents tree's words: states, what an agent is doing, times, tokens
//! and cost, and how answers and logs are cut.

use polywright_core::agents::{AgentNode, AgentState, Rollup, Spend};

use super::*;

fn node(state: AgentState) -> AgentNode {
    AgentNode {
        state,
        ..AgentNode::new("r", None, "build")
    }
}

#[test]
fn each_state_has_its_tone() {
    let tones = [
        (AgentState::Starting, Tone::Info),
        (AgentState::Running, Tone::Info),
        (AgentState::Waiting, Tone::Neutral),
        (AgentState::NeedsYou, Tone::Warning),
        (AgentState::Done, Tone::Success),
        (AgentState::Failed, Tone::Danger),
        (AgentState::Stopped, Tone::Neutral),
    ];
    for (state, expected) in tones {
        assert_eq!(tone(state), expected, "{state:?}");
    }
}

#[test]
fn what_an_agent_is_doing_reads_as_words() {
    let mut running = node(AgentState::Running);
    assert_eq!(doing(&running), None);
    running.stage = Some("check".to_string());
    assert_eq!(doing(&running).as_deref(), Some("Checking"));
    running.tool = Some("read_files".to_string());
    assert_eq!(
        doing(&running).as_deref(),
        Some("Checking · reading the project")
    );
    running.stage = None;
    assert_eq!(doing(&running).as_deref(), Some("reading the project"));
    let mut done = node(AgentState::Done);
    done.stage = Some("check".to_string());
    assert_eq!(doing(&done), None, "an agent that ended does nothing");
    done.note = Some("Tests failed".to_string());
    assert_eq!(doing(&done).as_deref(), Some("Tests failed"));
}

#[test]
fn spans_tokens_and_costs_read_briefly() {
    assert_eq!(duration(45), "45s");
    assert_eq!(duration(72), "1m 12s");
    assert_eq!(duration(7_500), "2h 05m");
    assert_eq!(tokens(950), "950 tokens");
    assert_eq!(tokens(12_345), "12.3k tokens");
    assert_eq!(tokens(1_234_567), "1.2M tokens");
    assert_eq!(cost(40_000), "$0.04");
}

#[test]
fn a_row_adds_up_its_own_spend_or_its_subtree_s() {
    let mut own = node(AgentState::Running);
    own.working_secs = 50;
    assert_eq!(spent(&own, None, 0), "worked 50s");
    own.tokens = 12_300;
    own.cost_micros = Some(40_000);
    assert_eq!(spent(&own, None, 0), "worked 50s · 12.3k tokens · $0.04");
    let rollup = Rollup {
        agents: 3,
        running: 1,
        working_secs: 130,
        tokens: 0,
        cost: Spend::default(),
    };
    assert_eq!(spent(&own, Some(&rollup), 0), "3 agents · worked 2m 10s");
}

#[test]
fn a_cost_with_an_unpriced_call_reads_as_at_least_or_unknown() {
    let whole = Spend {
        priced_micros: 40_000,
        unpriced: false,
        read: true,
    };
    assert_eq!(spend(&whole).as_deref(), Some("$0.04"));
    let part = Spend {
        unpriced: true,
        ..whole
    };
    assert_eq!(spend(&part).as_deref(), Some("\u{2265} $0.04"));
    let none = Spend {
        priced_micros: 0,
        ..part
    };
    assert_eq!(spend(&none).as_deref(), Some(COST_UNKNOWN));
    assert_eq!(spend(&Spend::default()), None);
    let mut own = node(AgentState::Running);
    own.priced_micros = 40_000;
    own.unpriced = true;
    assert_eq!(spent(&own, None, 0), "worked 0s · \u{2265} $0.04");
}

#[test]
fn answers_and_logs_are_cut_where_they_should_be() {
    assert_eq!(shorten("abcdef", 3), ("abc", true));
    assert_eq!(shorten("abc", 3), ("abc", false));
    assert_eq!(shorten("ééé", 2), ("éé", true));
    assert_eq!(last_lines("a\nb\nc\n", 2), "b\nc");
    assert_eq!(last_lines("a\nb", 5), "a\nb");
    assert_eq!(last_lines("", 5), "");
}

#[test]
fn the_clock_reads_the_wall_in_unix_seconds() {
    let wall = UNIX_EPOCH + std::time::Duration::from_secs(90);
    assert_eq!(Clock::new(1.5, wall), Clock { now: 1.5, wall: 90 });
    let before = UNIX_EPOCH - std::time::Duration::from_secs(1);
    assert_eq!(Clock::new(0.0, before).wall, 0);
    assert!(opens_at_first(0, 2));
    assert!(!opens_at_first(0, 0));
    assert!(!opens_at_first(1, 2));
    assert_eq!(stop_agent_name("build"), "Stop build");
    assert_eq!(stop_agent_question("build"), "Stop build?");
}
