use super::*;
use crate::screens::start::StartPage;

#[test]
fn names_follow_the_launcher_s_rules() {
    assert_eq!(name_problem("  "), Some("Give the project a name."));
    assert_eq!(
        name_problem(&"x".repeat(MAX_NAME_CHARS + 1)),
        Some("Project names can be at most 80 characters.")
    );
    for bad in ["a/b", "a\\b", "a:b", "what?", "tab\there"] {
        assert!(
            name_problem(bad).is_some_and(|problem| problem.contains("slashes")),
            "{bad}"
        );
    }
    assert_eq!(
        name_problem("."),
        Some("A project name can’t be “.” or contain “..”.")
    );
    assert!(name_problem("a..b").is_some());
    assert_eq!(name_problem(" Northstar Planner "), None);
    assert_eq!(name_problem(&"x".repeat(MAX_NAME_CHARS)), None);
}

#[test]
fn a_project_s_folder_is_its_name_in_lower_case_with_hyphens() {
    assert_eq!(slug("Northstar"), "northstar");
    assert_eq!(slug("  Lumen   Planner "), "lumen-planner");
    assert_eq!(slug("Atlas - CLI v2.0"), "atlas-cli-v2.0");
    assert_eq!(slug("my_app!"), "my_app");
    assert_eq!(slug("Café Ünïcode"), "café-ünïcode");
    assert_eq!(slug("-lead"), "lead");
    assert_eq!(slug("trail -"), "trail");
    assert_eq!(slug("✨✨"), "✨✨", "nothing left: the name itself");
    assert_eq!(slug(""), "");
}

#[test]
fn the_location_is_the_folder_inside_its_parent() {
    let parent = Path::new("/Users/sam/Projects");
    assert_eq!(
        location(parent, "Lumen Planner"),
        Path::new("/Users/sam/Projects/lumen-planner")
    );
    assert_eq!(location(parent, " "), parent, "no name yet");
}

#[test]
fn a_draft_remembers_where_it_goes_and_why_it_was_refused() {
    let mut draft = NewProjectDraft::default();
    draft.refused(
        LauncherSubject::NotEmpty(PathBuf::from("/p/northstar")),
        "It isn't empty.".to_string(),
    );
    assert_eq!(draft.open_instead, Some(PathBuf::from("/p/northstar")));
    assert_eq!(draft.refusal.as_deref(), Some("It isn't empty."));
    draft.refused(LauncherSubject::Picker, "No picker.".to_string());
    assert_eq!(draft.open_instead, None);
    draft.located(PathBuf::from("/work"));
    assert_eq!(draft.parent, Some(PathBuf::from("/work")));
    assert_eq!(draft.refusal, None);
}

#[test]
fn each_window_shows_one_example_brief_of_many_kinds() {
    let all: std::collections::BTreeSet<&str> = BRIEF_HINTS.into_iter().collect();
    assert_eq!(all.len(), BRIEF_HINTS.len(), "no example twice");
    for kind in ["podcast", "novel", "study", "game", "album", "app"] {
        assert!(BRIEF_HINTS.iter().any(|hint| hint.contains(kind)), "{kind}");
    }
    assert_eq!(brief_hint(0), BRIEF_HINTS[0]);
    assert_eq!(brief_hint(BRIEF_HINTS.len() + 2), BRIEF_HINTS[2]);
    // A window keeps its example for every open of the page.
    let mut screen = StartScreen::new();
    screen.example = 3;
    screen.new_project();
    let StartPage::NewProject(draft) = &screen.page else {
        unreachable!("the New project page")
    };
    assert_eq!(brief_hint(draft.example), BRIEF_HINTS[3]);
    assert!(StartScreen::opened(true).page != StartPage::Home);
}
