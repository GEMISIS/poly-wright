use super::*;

#[test]
fn a_prompt_s_first_paragraph_is_its_title_and_the_rest_its_body() {
    assert_eq!(prompt_parts("Which colour?"), ("Which colour?", None));
    assert_eq!(
        prompt_parts("Make it a repository?\n\nYour projects use git.\n\n- found it\n"),
        (
            "Make it a repository?",
            Some("Your projects use git.\n\n- found it")
        )
    );
    assert_eq!(prompt_parts(" Title \n\n  \n"), ("Title", None));
}

#[test]
fn the_thinking_line_is_the_latest_reasoning() {
    assert_eq!(thinking_line(""), "Thinking…");
    assert_eq!(thinking_line("\n  \n"), "Thinking…");
    assert_eq!(
        thinking_line("Reading app.js\nChecking the header\n\n"),
        "Checking the header"
    );
    let long = "x".repeat(THINKING_CHARS + 10);
    let line = thinking_line(&long);
    assert_eq!(line.chars().count(), THINKING_CHARS);
    assert!(line.ends_with('…'));
}

#[test]
fn a_code_line_wider_than_its_block_scrolls_inside_it() {
    let seen = std::rc::Rc::new(std::cell::Cell::new(0.0_f32));
    let width = std::rc::Rc::clone(&seen);
    let mut harness = crate::tests::themed(
        move |ui: &mut Ui, _: &mut ()| {
            let used = ui.allocate_ui(vec2(300.0, 400.0), |ui| {
                code_block(ui, &format!("let {} = 1;", "very_long_name_".repeat(12)));
            });
            width.set(used.response.rect.width());
        },
        (),
    );
    harness.run();
    assert!(seen.get() <= 300.5, "the block is {}", seen.get());
}
