use super::*;

#[test]
fn a_specialists_row_names_its_provider() {
    let item = Item::Specialists("openrouter");
    assert_eq!(item.title(), "Specialists on OpenRouter");
    assert_eq!(item.action(), SPECIALISTS_ACTION);
    assert_eq!(item.step(), "let specialists use OpenRouter.");
    assert!(
        item.why()
            .starts_with("Specialists can’t use OpenRouter yet")
    );
    assert_eq!(
        name_of("meta"),
        "your provider",
        "a hidden provider is never named"
    );
}
