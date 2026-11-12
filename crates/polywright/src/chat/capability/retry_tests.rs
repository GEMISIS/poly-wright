use polywright_core::StepState;

use super::*;

fn say(text: &str) -> Act {
    Act::Say(text.to_string())
}

fn retry(id: &str, name: &str, awaiting: bool) -> StepRetry {
    StepRetry {
        id: id.to_string(),
        name: name.to_string(),
        awaiting,
    }
}

/// The Agents step's news, offering `retries`.
fn agents(state: StepState, retries: Vec<StepRetry>) -> CreationProgress {
    CreationProgress {
        retries,
        ..CreationProgress::new(CreationStep::Agents, state, None)
    }
}

fn failed() -> StepState {
    StepState::Failed("one agent couldn't be made".to_string())
}

#[test]
fn an_agent_setting_up_could_not_make_is_offered_once_to_retry() {
    let mut requests = Requests::default();
    let news = agents(
        failed(),
        vec![
            retry("writer", "Writer", false),
            retry("editor", "Editor", true),
        ],
    );
    let text = requests.setup_progress(&news);
    assert_eq!(
        text,
        "setup retry 1: Writer couldn't be made. /retry 1 has the agent creator design it \
         again.\n",
        "a design waiting for the user's OK is a proposal, not a retry"
    );
    assert_eq!(requests.also_waiting(), ["setup retry 1 (for Writer)"]);
    assert!(!requests.holds_setup());
    assert_eq!(requests.list(), text, "/requests lists it");
    assert_eq!(requests.setup_progress(&news), "", "a repeat says nothing");
    // Another step's news changes nothing.
    let other = CreationProgress::new(CreationStep::Panels, StepState::Running, None);
    assert_eq!(requests.setup_progress(&other), "");
    assert!(!requests.also_waiting().is_empty());
}

#[test]
fn retry_sends_the_window_s_try_again_and_waits_for_the_step() {
    let mut requests = Requests::default();
    requests.setup_progress(&agents(failed(), vec![retry("writer", "Writer", false)]));
    assert_eq!(
        requests.retry(None),
        Act::Send(
            vec![Command::RetrySetupAgent("writer".to_string())],
            "setup retry 1: designing Writer again.\n".to_string()
        )
    );
    assert!(requests.busy());
    assert!(requests.also_waiting().is_empty());
    assert_eq!(
        requests.retry(Some(1)),
        say("Setup retry 1 isn't offered now; /requests lists what is open.\n")
    );
    // News from before the answer, still listing it, changes nothing.
    let stale = agents(failed(), vec![retry("writer", "Writer", false)]);
    assert_eq!(requests.setup_progress(&stale), "");
    assert!(requests.busy());
    // The service's answer: the step runs again, and no longer offers it.
    assert_eq!(
        requests.setup_progress(&agents(StepState::Running, Vec::new())),
        ""
    );
    assert!(!requests.busy());
    assert_eq!(
        requests.retry(None),
        say("Setting up offers no agent to try again.\n")
    );
    // It failed again: offered with the same number.
    assert_eq!(
        requests.setup_progress(&agents(failed(), vec![retry("writer", "Writer", false)])),
        "setup retry 1: Writer still couldn't be made. /retry 1 tries again.\n"
    );
    assert_eq!(
        requests.retry(Some(4)),
        say("There is no setup retry 4; /requests lists what is open.\n")
    );
}

#[test]
fn a_refused_retry_is_offered_again() {
    let mut requests = Requests::default();
    requests.setup_progress(&agents(failed(), vec![retry("writer", "Writer", false)]));
    assert_eq!(
        requests.retry_refused("writer"),
        "",
        "nothing was under way"
    );
    assert_eq!(requests.retry_refused("nobody"), "", "an agent never seen");
    let _ = requests.retry(Some(1));
    assert_eq!(
        requests.retry_refused("writer"),
        "setup retry 1 (Writer) didn't start: /retry 1 tries again.\n"
    );
    assert!(!requests.also_waiting().is_empty());
    assert!(!requests.busy());
    // /decline and /dismiss say what the number is.
    assert_eq!(
        requests.dismiss(Some(1)),
        say(
            "/dismiss answers model requests and agent proposals; 1 is a setup retry: nothing \
             drops it, and /retry 1 has the agent designed again.\n"
        )
    );
}
