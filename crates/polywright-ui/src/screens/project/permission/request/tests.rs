//! Reading a specialist's request for the permission dialog.

use super::*;

/// What the project service sends for a tool approval, its question's copy
/// of the arguments cut short.
fn approval(tool: &str, arguments: &str) -> String {
    let short: String = arguments.chars().take(20).collect();
    let line = format!("{tool}: {arguments}");
    format!("Allow tool call: `{tool}` - `{short}…`?\n{line}\nApprove runs \"{line}\" once")
}

const COMMAND: &str = "npm pkg set devDependencies.vite=^5.4.10 && npm install && npm test";

#[test]
fn a_shell_approval_reads_as_a_command_in_plain_words() {
    let read = read(&approval("shell", COMMAND));
    assert_eq!(
        read.action,
        Some(Action {
            tool: "shell".to_string(),
            kind: ToolKind::Command,
            what: "Run a command in your project".to_string(),
            arguments: Some(COMMAND.to_string()),
        }),
        "the fuller copy of the command wins"
    );
    assert_eq!(read.text, "", "nothing else to say");
    assert!(read.options.is_empty());
    assert_eq!(read.approve, None, "Allow names no command");
}

#[test]
fn the_whole_call_wins_over_a_cut_summary() {
    let command = (0..30)
        .map(|n| format!("echo line-{n:02}; true | cat"))
        .collect::<Vec<_>>()
        .join("\n");
    let one_line = command.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut = format!("{}...", one_line.chars().take(200).collect::<String>());
    let call = ToolCall {
        name: "shell".to_string(),
        arguments: command.clone(),
    };
    let read = read_call(&approval("shell", &cut), Some(&call));
    let action = read.action.expect("a tool");
    assert_eq!(action.arguments.as_deref(), Some(command.as_str()));
    assert_eq!(action.kind, ToolKind::Command);
    assert!(command.chars().count() > 600);
    // No call, or one with nothing in it, leaves the prompt's reading.
    let bare = ToolCall {
        name: "shell".to_string(),
        arguments: "  ".to_string(),
    };
    for call in [None, Some(&bare)] {
        let read = read_call(&approval("shell", &cut), call);
        assert_eq!(read.action.unwrap().arguments, Some(cut.clone()));
    }
    // A question has no tool for a call to belong to.
    assert_eq!(read_call("Which file?", Some(&call)).action, None);
}

#[test]
fn a_command_with_quotes_of_its_own_reads_as_the_tool_line() {
    let command = "cd \"$DIR\" && echo \"a b\" && npm test";
    let prompt = approval("shell", command);
    let read = read(&prompt);
    assert_eq!(read.text, "", "the summary is not a paragraph");
    let action = read.action.expect("a tool");
    assert_eq!(action.tool, "shell");
    assert_eq!(action.arguments.as_deref(), Some(command));
    let call = ToolCall {
        name: "shell".to_string(),
        arguments: format!("set -e\n{command}"),
    };
    let read = read_call(&prompt, Some(&call));
    assert_eq!(read.text, "");
    assert_eq!(
        read.action.unwrap().arguments,
        Some(format!("set -e\n{command}"))
    );
}

#[test]
fn the_question_alone_still_names_the_tool_and_its_arguments() {
    let read = read("Allow tool call: `bash` - `ls -la`?");
    let action = read.action.expect("a tool");
    assert_eq!(action.tool, "bash");
    assert_eq!(action.kind, ToolKind::Command);
    assert_eq!(action.arguments.as_deref(), Some("ls -la"));

    let read = super::read("Allow tool call: `read_file`?");
    let action = read.action.expect("a tool");
    assert_eq!(action.what, "Use the read_file tool");
    assert_eq!(action.kind, ToolKind::Other);
    assert_eq!(action.arguments, None);
}

#[test]
fn a_tool_line_without_arguments_is_just_the_tool() {
    let read = read("May I look this up?\nweb_search\nApprove runs \"web_search\" once");
    let action = read.action.expect("a tool");
    assert_eq!(action.tool, "web_search");
    assert_eq!(action.arguments, None);
    assert_eq!(read.text, "May I look this up?");
}

#[test]
fn what_the_agent_says_about_the_tool_is_kept() {
    let prompt = format!(
        "I need the new sync code in place first.\n{}",
        approval("edit_file", "src-tauri/src/sync.rs")
    );
    let read = read(&prompt);
    let action = read.action.expect("a tool");
    assert_eq!(action.what, "Edit a file");
    assert_eq!(action.arguments.as_deref(), Some("src-tauri/src/sync.rs"));
    assert_eq!(read.text, "I need the new sync code in place first.");
}

#[test]
fn lines_that_only_look_like_a_tool_call_are_words() {
    let read = read("Allow tool call: `` please\nIs a tool call needed? No.");
    assert_eq!(read.action, None);
    assert_eq!(
        read.text,
        "Allow tool call: `` please\nIs a tool call needed? No."
    );
    let read = super::read("Allow tool call: `a` - `one`\nAllow tool call: `b` - `two`");
    let action = read.action.expect("the first tool");
    assert_eq!(action.tool, "a");
    assert_eq!(action.arguments.as_deref(), Some("one"));
    assert_eq!(read.text, "Allow tool call: `b` - `two`");
}

#[test]
fn a_question_keeps_its_words_and_options() {
    let read = read("Which test runner?\nOptions: vitest, jest\nApprove chooses \"jest\"");
    assert_eq!(read.action, None);
    assert_eq!(read.text, "Which test runner?", "Allow's button says it");
    assert_eq!(read.options, ["vitest", "jest"]);
    assert_eq!(read.approve.as_deref(), Some("jest"));
}

#[test]
fn the_fuller_reading_of_the_arguments_wins() {
    let some = |text: &str| Some(text.to_string());
    assert_eq!(longer(some("npm te…"), some("npm test")), some("npm test"));
    assert_eq!(longer(some("npm test"), some("npm…")), some("npm test"));
    assert_eq!(
        longer(some("npm test..."), some("npm test")),
        some("npm test...")
    );
    assert_eq!(longer(None, some("ls")), some("ls"));
    assert_eq!(longer(some("ls"), None), some("ls"));
    assert_eq!(longer(some(" "), None), None);
    assert_eq!(longer(None, None), None);
}

#[test]
fn tools_are_known_by_the_last_part_of_their_name_in_any_case() {
    for (tool, kind) in [
        ("Bash", ToolKind::Command),
        ("run_shell_command", ToolKind::Command),
        ("mcp__files__write_file", ToolKind::Write),
        ("functions.create_file", ToolKind::Write),
        ("fs/apply-patch", ToolKind::Edit),
        ("tools:str_replace_editor", ToolKind::Edit),
        ("web_fetch", ToolKind::Other),
    ] {
        assert_eq!(super::kind(tool), kind, "{tool}");
    }
    assert_eq!(what(ToolKind::Write, "w"), "Write a file");
    assert_eq!(what(ToolKind::Other, "web_fetch"), "Use the web_fetch tool");
    assert_eq!(ToolKind::Command.arguments_label(), "Command");
    assert_eq!(ToolKind::Write.arguments_label(), "File");
    assert_eq!(ToolKind::Edit.arguments_label(), "File");
    assert_eq!(ToolKind::Other.arguments_label(), "Details");
}
