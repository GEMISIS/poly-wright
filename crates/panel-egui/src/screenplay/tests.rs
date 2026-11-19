use super::Element::{Action, Character, Dialogue, Parenthetical, Scene, Transition};
use super::*;

fn text(s: &str) -> String {
    s.to_owned()
}

#[test]
fn a_scene_reads_as_the_parts_of_a_script_page() {
    let script = "INT. KITCHEN - NIGHT\n\nMara stands at the sink.\nThe tap drips.\n\nMARA\n(quietly)\nYou're late.\nAgain.\n\nJON (O.S.)\nTraffic.\n\nCUT TO:\n\next. street - day\n\nRain.";
    assert_eq!(
        parse(script),
        [
            Scene(text("INT. KITCHEN - NIGHT")),
            Action(text("Mara stands at the sink.\nThe tap drips.")),
            Character(text("MARA")),
            Parenthetical(text("(quietly)")),
            Dialogue(text("You're late.\nAgain.")),
            Character(text("JON (O.S.)")),
            Dialogue(text("Traffic.")),
            Transition(text("CUT TO:")),
            Scene(text("ext. street - day")),
            Action(text("Rain.")),
        ]
    );
}

#[test]
fn scene_headings_take_the_usual_starts_or_a_leading_dot() {
    for heading in [
        "INT. HALL",
        "EXT. YARD",
        "EST. CITY",
        "INT./EXT. CAR",
        "INT/EXT CAR",
        "I/E CAR",
        "int hall",
    ] {
        assert_eq!(parse(heading), [Scene(text(heading))], "{heading}");
    }
    // Forced with a dot, which is left out.
    assert_eq!(parse(".THE VOID"), [Scene(text("THE VOID"))]);
    // Not headings: a word that only starts the same, and an ellipsis.
    assert_eq!(
        parse("Interior thoughts."),
        [Action(text("Interior thoughts."))]
    );
    assert_eq!(parse("...and then"), [Action(text("...and then"))]);
    // Only after a blank line: under a heading it is action.
    assert_eq!(
        parse("INT. HALL\nEXT. YARD\nmore"),
        [Scene(text("INT. HALL")), Action(text("EXT. YARD\nmore"))]
    );
}

#[test]
fn a_cue_needs_capitals_a_blank_line_before_and_text_after() {
    // Nothing under it: action.
    assert_eq!(parse("MARA"), [Action(text("MARA"))]);
    assert_eq!(
        parse("MARA\n\nHello."),
        [Action(text("MARA")), Action(text("Hello."))]
    );
    // No blank line before: more of the paragraph.
    assert_eq!(
        parse("She turns.\nMARA\nHello."),
        [Action(text("She turns.\nMARA\nHello."))]
    );
    // Small letters, or no letters at all: action.
    assert_eq!(parse("Mara\nHello."), [Action(text("Mara\nHello."))]);
    assert_eq!(parse("1234\nHello."), [Action(text("1234\nHello."))]);
    // Its extension may be in small letters.
    assert_eq!(
        parse("MARA (cont'd)\nHello."),
        [Character(text("MARA (cont'd)")), Dialogue(text("Hello."))]
    );
    // A parenthetical between lines splits what is said.
    assert_eq!(
        parse("MARA\nOne.\n(beat)\nTwo."),
        [
            Character(text("MARA")),
            Dialogue(text("One.")),
            Parenthetical(text("(beat)")),
            Dialogue(text("Two.")),
        ]
    );
}

#[test]
fn a_transition_is_capitals_ending_to_with_blank_lines_around() {
    assert_eq!(parse("SMASH CUT TO:"), [Transition(text("SMASH CUT TO:"))]);
    // With text under it, it is someone speaking.
    assert_eq!(
        parse("NOTE TO:\nself"),
        [Character(text("NOTE TO:")), Dialogue(text("self"))]
    );
    assert_eq!(parse("Cut to:"), [Action(text("Cut to:"))]);
}

#[test]
fn blank_lines_and_spaces_around_lines_are_dropped() {
    assert_eq!(parse(""), []);
    assert_eq!(parse("\n\n  \n"), []);
    assert_eq!(
        parse("  One.  \n\n\n   Two."),
        [Action(text("One.")), Action(text("Two."))]
    );
}
