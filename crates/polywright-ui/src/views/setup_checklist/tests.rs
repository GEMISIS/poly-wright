use super::*;

#[test]
fn the_agents_row_sends_the_user_to_review_them() {
    let item = Item::Agents;
    assert_eq!(item.title(), AGENTS);
    assert_eq!(item.action(), "Review");
    assert_eq!(item.step(), "review PolyWright's agents in Leviath.");
    assert_eq!(item.why(), AGENTS_WHY);
    assert!(item.confirmation().is_none());
}

#[test]
fn a_specialists_row_names_its_provider() {
    let item = Item::Specialists {
        id: "openrouter".to_string(),
        name: "OpenRouter".to_string(),
    };
    assert_eq!(item.title(), "Specialists on OpenRouter");
    assert_eq!(item.action(), SPECIALISTS_ACTION);
    assert_eq!(item.step(), "let specialists use OpenRouter.");
    assert!(
        item.why()
            .starts_with("Specialists can’t use OpenRouter yet")
    );
    assert!(item.confirmation().is_none());
}

#[test]
fn a_task_runner_short_of_a_provider_says_so() {
    let row = runner_row(&BackendStatus::NeedsProvider {
        problem: "No provider is connected.".to_string(),
        remedy: "Connect one.".to_string(),
    });
    assert_eq!(row.state, RowState::NotReady);
    assert_eq!(row.value, "Needs a provider");
    assert_eq!(row.details, "No provider is connected. Connect one.");
}
