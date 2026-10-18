use super::*;

#[test]
fn a_good_name_is_trimmed() {
    assert_eq!(check_name("  Northstar  "), Ok("Northstar"));
    assert_eq!(check_name("todo-web v2.1"), Ok("todo-web v2.1"));
    assert_eq!(check_name("Café ☕ planner"), Ok("Café ☕ planner"));
}

#[test]
fn an_empty_name_is_refused() {
    assert_eq!(check_name(""), Err(NameProblem::Empty));
    assert_eq!(check_name("  \t "), Err(NameProblem::Empty));
}

#[test]
fn eighty_characters_fit_and_eighty_one_do_not() {
    assert!(check_name(&"a".repeat(80)).is_ok());
    assert_eq!(check_name(&"a".repeat(81)), Err(NameProblem::TooLong));
    // Characters, not bytes: eighty multi-byte characters are fine.
    assert!(check_name(&"é".repeat(80)).is_ok());
}

#[test]
fn separators_and_forbidden_characters_are_refused() {
    for name in [
        "a/b", "a\\b", "a:b", "a*b", "a?b", "a\"b", "a<b", "a>b", "a|b", "a\nb", "a\0b",
    ] {
        assert_eq!(check_name(name), Err(NameProblem::BadCharacter), "{name:?}");
    }
}

#[test]
fn dots_that_climb_out_are_refused() {
    for name in [".", "..", "...", "a..b", "../x"] {
        let problem = check_name(name).unwrap_err();
        assert!(
            problem == NameProblem::Dots || problem == NameProblem::BadCharacter,
            "{name:?}: {problem:?}"
        );
    }
    assert_eq!(check_name(".."), Err(NameProblem::Dots));
    assert_eq!(check_name("."), Err(NameProblem::Dots));
    assert_eq!(check_name("a..b"), Err(NameProblem::Dots));
    assert_eq!(check_name(".hidden"), Ok(".hidden"));
}

#[test]
fn every_problem_has_a_plain_message() {
    for problem in [
        NameProblem::Empty,
        NameProblem::TooLong,
        NameProblem::BadCharacter,
        NameProblem::Dots,
    ] {
        let message = problem.message();
        assert!(message.ends_with('.'), "{message}");
        assert!(!message.contains("Error"), "{message}");
    }
    assert_eq!(NameProblem::Empty.message(), "Give the project a name.");
}
