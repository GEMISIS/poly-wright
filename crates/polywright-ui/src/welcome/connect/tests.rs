use super::*;

#[test]
fn a_preference_naming_no_shown_provider_names_none() {
    assert_eq!(
        preference_details(&[]),
        "Specialists use providers PolyWright does not offer."
    );
    assert_eq!(
        preference_details(&["anthropic".to_string()]),
        "Leviath’s provider preference, best first: anthropic."
    );
}
