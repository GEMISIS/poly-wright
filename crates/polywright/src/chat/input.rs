//! What a line typed into `polywright chat` means.

/// One line of input, parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// A blank line: show what has arrived, and prompt again.
    Empty,
    /// A message for the Project Agent.
    Message(String),
    /// `/answer N|TEXT`, with whatever followed the command.
    Answer(String),
    /// `/approve [NOTE]`.
    Approve(Option<String>),
    /// `/deny [NOTE]`.
    Deny(Option<String>),
    /// `/apply [TASK]`.
    Apply(Option<String>),
    /// `/discard [TASK]`.
    Discard(Option<String>),
    /// `/tasks`.
    Tasks,
    /// `/decisions`.
    Decisions,
    /// `/keep`: consent to `.polywright/`.
    Keep,
    /// `/stop`.
    Stop,
    /// `/quit` or `/exit`.
    Quit,
    /// `/help` or `/?`.
    Help,
    /// A slash command that does not exist, by name.
    Unknown(String),
}

/// Parse `line`. Surrounding whitespace is ignored; a line starting with
/// `//` is a message starting with `/`.
pub fn parse(line: &str) -> Input {
    let line = line.trim();
    if line.is_empty() {
        return Input::Empty;
    }
    if let Some(escaped) = line.strip_prefix("//") {
        return Input::Message(format!("/{escaped}"));
    }
    let Some(command) = line.strip_prefix('/') else {
        return Input::Message(line.to_string());
    };
    let (name, rest) = command
        .split_once(char::is_whitespace)
        .unwrap_or((command, ""));
    let rest = rest.trim();
    let arg = if rest.is_empty() {
        None
    } else {
        Some(rest.to_string())
    };
    match name {
        "answer" => Input::Answer(rest.to_string()),
        "approve" => Input::Approve(arg),
        "deny" => Input::Deny(arg),
        "apply" => Input::Apply(arg),
        "discard" => Input::Discard(arg),
        "tasks" => Input::Tasks,
        "decisions" => Input::Decisions,
        "keep" => Input::Keep,
        "stop" => Input::Stop,
        "quit" | "exit" => Input::Quit,
        "help" | "?" => Input::Help,
        other => Input::Unknown(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_is_a_message_and_blank_is_empty() {
        assert_eq!(
            parse("  add due dates \n"),
            Input::Message("add due dates".into())
        );
        assert_eq!(parse(" \n"), Input::Empty);
        assert_eq!(parse("//etc/hosts"), Input::Message("/etc/hosts".into()));
    }

    #[test]
    fn every_command_parses_with_and_without_an_argument() {
        let cases = [
            ("/answer 2", Input::Answer("2".into())),
            ("/answer", Input::Answer(String::new())),
            ("/answer  use   tabs ", Input::Answer("use   tabs".into())),
            ("/approve", Input::Approve(None)),
            (
                "/approve looks fine",
                Input::Approve(Some("looks fine".into())),
            ),
            ("/deny\tno network", Input::Deny(Some("no network".into()))),
            ("/apply", Input::Apply(None)),
            ("/apply #abc123", Input::Apply(Some("#abc123".into()))),
            ("/discard", Input::Discard(None)),
            ("/tasks", Input::Tasks),
            ("/decisions", Input::Decisions),
            ("/keep", Input::Keep),
            ("/stop", Input::Stop),
            ("/quit", Input::Quit),
            ("/exit", Input::Quit),
            ("/help", Input::Help),
            ("/?", Input::Help),
            ("/frobnicate now", Input::Unknown("frobnicate".into())),
        ];
        for (line, expected) in cases {
            assert_eq!(parse(line), expected, "{line:?}");
        }
    }
}
