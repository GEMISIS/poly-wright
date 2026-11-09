use super::*;

#[test]
fn a_preference_naming_no_shown_provider_names_none() {
    let none = preference_details(&[]);
    assert!(none.starts_with("Specialists use providers PolyWright does not offer."));
    assert!(!none.contains(": ."), "{none}");
    let some = preference_details(&["anthropic".to_string(), "openai".to_string()]);
    assert!(some.contains("serves it: anthropic, openai."), "{some}");
}
