//! What a line typed into `polywright chat` means.

use polywright_core::worker::RunVerdict;

/// One line of input, parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// A blank line: show what has arrived, and prompt again.
    Empty,
    /// A message for the Project Agent.
    Message(String),
    /// `/answer N|TEXT`, with whatever followed the command.
    Answer(String),
    /// `/approve [NOTE]`: allow once.
    Approve(Option<String>),
    /// `/approve step`, `/approve task` or `/approve all`.
    ApproveFor(Scope),
    /// `/deny [NOTE]`.
    Deny(Option<String>),
    /// `/land [TASK]`.
    Land(Option<String>),
    /// `/discard [TASK]`.
    Discard(Option<String>),
    /// `/undo [TASK]`.
    Undo(Option<String>),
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
    /// `/requests`: list the open model requests.
    Requests,
    /// `/research [N] [key]`: let the provider scout search the web for
    /// request N (or the latest), with a Brave Search key from the next
    /// line when `key` is given.
    Research {
        /// The request's number.
        request: Option<usize>,
        /// Whether a Brave Search key follows on the next line.
        brave_key: bool,
    },
    /// `/connect [N]` or `/signin [N]`: connect the provider request N
    /// offers.
    Connect(Option<usize>),
    /// `/script approve [N]` or `/script decline [N]`.
    Script {
        /// The request's number.
        request: Option<usize>,
        /// Whether to run it.
        approve: bool,
    },
    /// `/accept [N]`: add the agent proposal N offers.
    Accept(Option<usize>),
    /// `/decline [N]`: say no to what request N asks.
    Decline(Option<usize>),
    /// `/dismiss [N]`: drop request N.
    Dismiss(Option<usize>),
    /// `/reject [N]`: drop inbox entry N.
    Reject(Option<usize>),
    /// `/retarget [N] KIND/ID`: point inbox entry N at another item.
    Retarget {
        /// The entry's number.
        entry: Option<usize>,
        /// The item it goes to now, as `kind/id`.
        target: String,
    },
    /// `/report send [N]` or `/report drop [N]`: bug report draft N.
    Report {
        /// The draft's number.
        draft: Option<usize>,
        /// Whether to build it and offer to send it, rather than drop it.
        send: bool,
    },
    /// `/retry [N]`: setup's Try again for the agent setup retry N names.
    Retry(Option<usize>),
    /// `/continue`: carry a paused setup on (the setup card's Continue
    /// setting up).
    Continue,
    /// `/decide [KIND]`: have a small model choose how the kind's pieces
    /// that nobody chose a component for are shown.
    Decide(String),
    /// `/resolve [N] mine` or `/resolve [N] theirs`: settle conflict N.
    Resolve {
        /// The conflict's number.
        conflict: Option<usize>,
        /// Whether to keep the user's version, rather than take the task's.
        mine: bool,
    },
    /// `/compare [N]`: show conflict N's two versions.
    Compare(Option<usize>),
    /// `/run once [N]`, `/run always [N]` or `/run deny [N]`: answer the
    /// approval of job N asked for in the conversation (the latest when
    /// N is left out), as its panel's Run once, Always allow and Deny do.
    RunJob {
        /// The job's number.
        job: Option<usize>,
        /// The answer.
        verdict: RunVerdict,
    },
    /// `/panel TEXT`: have a panel arranged for what TEXT asks.
    Panel(String),
    /// `/proposal TEXT`: tell the proposer what to change in the latest
    /// proposal.
    Proposal(String),
    /// `/build`: build the latest proposal's panel from its draft.
    Build,
    /// `/later`: set the latest proposal aside.
    Later,
    /// A command used wrongly: how to use it.
    Usage(&'static str),
    /// A slash command that does not exist, by name.
    Unknown(String),
}

/// How far `/approve` reaches beyond the one request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// `/approve step`: for the rest of the step the task is in.
    Step,
    /// `/approve task`: for the rest of the task.
    Task,
    /// `/approve all`: everything from now on, by letting agents run
    /// commands without asking (after a confirmation).
    All,
}

/// How `/research` is used.
pub const RESEARCH_USAGE: &str = "Use /research [N] [key]: N is the request's number, and key \
     reads a Brave Search key from the next line.\n";

/// How `/script` is used.
pub const SCRIPT_USAGE: &str = "Use /script approve [N] or /script decline [N].\n";

/// How a command that takes a request's number is used.
pub const NUMBER_USAGE: &str = "Name the request by its number, such as 2; /requests lists them.\n";

/// How `/retarget` is used.
pub const RETARGET_USAGE: &str = "Use /retarget [N] KIND/ID: N is the inbox entry's number, and \
     KIND/ID the item it goes to now.\n";

/// How `/run` is used.
pub const RUN_USAGE: &str = "Use /run once [N], /run always [N] or /run deny [N]: N is the \
     waiting job's number.\n";

/// How `/report` is used.
pub const REPORT_USAGE: &str = "Use /report send [N] or /report drop [N].\n";

/// How `/resolve` is used.
pub const RESOLVE_USAGE: &str = "Use /resolve [N] mine or /resolve [N] theirs: N is the \
     conflict's number.\n";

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
        "approve" => match rest {
            "step" => Input::ApproveFor(Scope::Step),
            "task" => Input::ApproveFor(Scope::Task),
            "all" => Input::ApproveFor(Scope::All),
            _ => Input::Approve(arg),
        },
        "deny" => Input::Deny(arg),
        "land" => Input::Land(arg),
        "discard" => Input::Discard(arg),
        "undo" => Input::Undo(arg),
        "tasks" => Input::Tasks,
        "decisions" => Input::Decisions,
        "keep" => Input::Keep,
        "stop" => Input::Stop,
        "quit" | "exit" => Input::Quit,
        "help" | "?" => Input::Help,
        "requests" => Input::Requests,
        "research" => research(rest),
        "connect" | "signin" => numbered(rest).map_or(Input::Usage(NUMBER_USAGE), Input::Connect),
        "script" => script(rest),
        "accept" => numbered(rest).map_or(Input::Usage(NUMBER_USAGE), Input::Accept),
        "decline" => numbered(rest).map_or(Input::Usage(NUMBER_USAGE), Input::Decline),
        "dismiss" => numbered(rest).map_or(Input::Usage(NUMBER_USAGE), Input::Dismiss),
        "reject" => numbered(rest).map_or(Input::Usage(NUMBER_USAGE), Input::Reject),
        "retry" => numbered(rest).map_or(Input::Usage(NUMBER_USAGE), Input::Retry),
        "continue" => Input::Continue,
        "decide" => Input::Decide(rest.to_string()),
        "retarget" => retarget(rest),
        "resolve" => resolve(rest),
        "compare" => numbered(rest).map_or(Input::Usage(NUMBER_USAGE), Input::Compare),
        "report" => report(rest),
        "run" => run_job(rest),
        "panel" => Input::Panel(rest.to_string()),
        "proposal" => Input::Proposal(rest.to_string()),
        "build" => Input::Build,
        "later" => Input::Later,
        other => Input::Unknown(other.to_string()),
    }
}

/// `/run once [N]`, `/run always [N]` or `/run deny [N]`.
fn run_job(rest: &str) -> Input {
    let (verb, rest) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    let verdict = match verb {
        "once" => RunVerdict::Once,
        "always" => RunVerdict::Always,
        "deny" => RunVerdict::Deny,
        _ => return Input::Usage(RUN_USAGE),
    };
    match numbered(rest) {
        Some(job) => Input::RunJob { job, verdict },
        None => Input::Usage(RUN_USAGE),
    }
}

/// A request's number, such as `2` or `#2`.
fn number(word: &str) -> Option<usize> {
    word.trim_start_matches('#').parse().ok()
}

/// Nothing, or one request number: `None` for anything else.
fn numbered(rest: &str) -> Option<Option<usize>> {
    let mut words = rest.split_whitespace();
    match (words.next(), words.next()) {
        (None, _) => Some(None),
        (Some(word), None) => number(word).map(Some),
        _ => None,
    }
}

/// `/research [N] [key]`, in either order.
fn research(rest: &str) -> Input {
    let (mut request, mut brave_key) = (None, false);
    for word in rest.split_whitespace() {
        match (word, number(word)) {
            ("key", _) if !brave_key => brave_key = true,
            (_, Some(n)) if request.is_none() => request = Some(n),
            _ => return Input::Usage(RESEARCH_USAGE),
        }
    }
    Input::Research { request, brave_key }
}

/// `/script approve [N]` or `/script decline [N]`.
fn script(rest: &str) -> Input {
    let (verb, rest) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    let approve = match verb {
        "approve" | "yes" => true,
        "decline" | "no" => false,
        _ => return Input::Usage(SCRIPT_USAGE),
    };
    match numbered(rest) {
        Some(request) => Input::Script { request, approve },
        None => Input::Usage(SCRIPT_USAGE),
    }
}

/// `/retarget [N] KIND/ID`.
fn retarget(rest: &str) -> Input {
    let words: Vec<&str> = rest.split_whitespace().collect();
    let (entry, target) = match words[..] {
        [target] if number(target).is_none() => (None, target),
        [entry, target] => match number(entry) {
            Some(entry) => (Some(entry), target),
            None => return Input::Usage(RETARGET_USAGE),
        },
        _ => return Input::Usage(RETARGET_USAGE),
    };
    Input::Retarget {
        entry,
        target: target.to_string(),
    }
}

/// `/resolve [N] mine` or `/resolve [N] theirs`.
fn resolve(rest: &str) -> Input {
    let words: Vec<&str> = rest.split_whitespace().collect();
    let (conflict, choice) = match words[..] {
        [choice] => (None, choice),
        [conflict, choice] => match number(conflict) {
            Some(conflict) => (Some(conflict), choice),
            None => return Input::Usage(RESOLVE_USAGE),
        },
        _ => return Input::Usage(RESOLVE_USAGE),
    };
    let mine = match choice {
        "mine" => true,
        "theirs" => false,
        _ => return Input::Usage(RESOLVE_USAGE),
    };
    Input::Resolve { conflict, mine }
}

/// `/report send [N]` or `/report drop [N]`.
fn report(rest: &str) -> Input {
    let (verb, rest) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    let send = match verb {
        "send" => true,
        "drop" => false,
        _ => return Input::Usage(REPORT_USAGE),
    };
    match numbered(rest) {
        Some(draft) => Input::Report { draft, send },
        None => Input::Usage(REPORT_USAGE),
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
            ("/approve step", Input::ApproveFor(Scope::Step)),
            ("/approve task", Input::ApproveFor(Scope::Task)),
            ("/approve  all ", Input::ApproveFor(Scope::All)),
            (
                "/approve all of it",
                Input::Approve(Some("all of it".into())),
            ),
            ("/land", Input::Land(None)),
            ("/land #abc123", Input::Land(Some("#abc123".into()))),
            ("/discard", Input::Discard(None)),
            ("/undo #abc123", Input::Undo(Some("#abc123".into()))),
            ("/tasks", Input::Tasks),
            ("/decisions", Input::Decisions),
            ("/keep", Input::Keep),
            ("/stop", Input::Stop),
            ("/quit", Input::Quit),
            ("/exit", Input::Quit),
            ("/help", Input::Help),
            ("/?", Input::Help),
            ("/frobnicate now", Input::Unknown("frobnicate".into())),
            ("/requests", Input::Requests),
            (
                "/research",
                Input::Research {
                    request: None,
                    brave_key: false,
                },
            ),
            (
                "/research #2 key",
                Input::Research {
                    request: Some(2),
                    brave_key: true,
                },
            ),
            (
                "/research key 3",
                Input::Research {
                    request: Some(3),
                    brave_key: true,
                },
            ),
            ("/research key key", Input::Usage(RESEARCH_USAGE)),
            ("/research 1 2", Input::Usage(RESEARCH_USAGE)),
            ("/research now", Input::Usage(RESEARCH_USAGE)),
            ("/connect", Input::Connect(None)),
            ("/signin 2", Input::Connect(Some(2))),
            ("/connect two", Input::Usage(NUMBER_USAGE)),
            ("/connect 1 2", Input::Usage(NUMBER_USAGE)),
            (
                "/script approve",
                Input::Script {
                    request: None,
                    approve: true,
                },
            ),
            (
                "/script yes 2",
                Input::Script {
                    request: Some(2),
                    approve: true,
                },
            ),
            (
                "/script decline #3",
                Input::Script {
                    request: Some(3),
                    approve: false,
                },
            ),
            (
                "/script no",
                Input::Script {
                    request: None,
                    approve: false,
                },
            ),
            ("/script", Input::Usage(SCRIPT_USAGE)),
            ("/script approve x", Input::Usage(SCRIPT_USAGE)),
            (
                "/run once",
                Input::RunJob {
                    job: None,
                    verdict: RunVerdict::Once,
                },
            ),
            (
                "/run always #2",
                Input::RunJob {
                    job: Some(2),
                    verdict: RunVerdict::Always,
                },
            ),
            (
                "/run deny 3",
                Input::RunJob {
                    job: Some(3),
                    verdict: RunVerdict::Deny,
                },
            ),
            ("/run", Input::Usage(RUN_USAGE)),
            ("/run the game", Input::Usage(RUN_USAGE)),
            ("/run once x", Input::Usage(RUN_USAGE)),
            ("/accept", Input::Accept(None)),
            ("/accept #3", Input::Accept(Some(3))),
            ("/accept x", Input::Usage(NUMBER_USAGE)),
            ("/decline", Input::Decline(None)),
            ("/decline 4", Input::Decline(Some(4))),
            ("/decline x", Input::Usage(NUMBER_USAGE)),
            ("/dismiss #1", Input::Dismiss(Some(1))),
            ("/dismiss x", Input::Usage(NUMBER_USAGE)),
            ("/reject", Input::Reject(None)),
            ("/reject #2", Input::Reject(Some(2))),
            ("/reject x", Input::Usage(NUMBER_USAGE)),
            ("/retry", Input::Retry(None)),
            ("/retry 3", Input::Retry(Some(3))),
            ("/retry x", Input::Usage(NUMBER_USAGE)),
            ("/continue", Input::Continue),
            ("/decide", Input::Decide(String::new())),
            ("/decide beat", Input::Decide("beat".into())),
            (
                "/panel a place to tune",
                Input::Panel("a place to tune".into()),
            ),
            ("/panel", Input::Panel(String::new())),
            ("/proposal bigger map", Input::Proposal("bigger map".into())),
            ("/build", Input::Build),
            ("/later", Input::Later),
            (
                "/retarget notes/a",
                Input::Retarget {
                    entry: None,
                    target: "notes/a".into(),
                },
            ),
            (
                "/retarget #2 notes/a",
                Input::Retarget {
                    entry: Some(2),
                    target: "notes/a".into(),
                },
            ),
            ("/retarget", Input::Usage(RETARGET_USAGE)),
            ("/retarget 2", Input::Usage(RETARGET_USAGE)),
            ("/retarget a b", Input::Usage(RETARGET_USAGE)),
            ("/retarget 1 a b", Input::Usage(RETARGET_USAGE)),
            (
                "/report send",
                Input::Report {
                    draft: None,
                    send: true,
                },
            ),
            (
                "/report drop #4",
                Input::Report {
                    draft: Some(4),
                    send: false,
                },
            ),
            ("/report", Input::Usage(REPORT_USAGE)),
            (
                "/resolve mine",
                Input::Resolve {
                    conflict: None,
                    mine: true,
                },
            ),
            (
                "/resolve #2 theirs",
                Input::Resolve {
                    conflict: Some(2),
                    mine: false,
                },
            ),
            ("/resolve", Input::Usage(RESOLVE_USAGE)),
            ("/resolve 2", Input::Usage(RESOLVE_USAGE)),
            ("/resolve x mine", Input::Usage(RESOLVE_USAGE)),
            ("/resolve 1 2 3", Input::Usage(RESOLVE_USAGE)),
            ("/compare", Input::Compare(None)),
            ("/compare 3", Input::Compare(Some(3))),
            ("/compare x", Input::Usage(NUMBER_USAGE)),
            ("/report send x", Input::Usage(REPORT_USAGE)),
        ];
        for (line, expected) in cases {
            assert_eq!(parse(line), expected, "{line:?}");
        }
    }
}
