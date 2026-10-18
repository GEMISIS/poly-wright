use super::*;

#[test]
fn the_thinking_line_is_the_latest_reasoning() {
    assert_eq!(thinking_line(""), "Thinking...");
    assert_eq!(thinking_line("\n  \n"), "Thinking...");
    assert_eq!(
        thinking_line("Reading app.js\nChecking the header\n\n"),
        "Checking the header"
    );
    let long = "x".repeat(THINKING_CHARS + 10);
    let line = thinking_line(&long);
    assert_eq!(line.chars().count(), THINKING_CHARS);
    assert!(line.ends_with("..."));
}
