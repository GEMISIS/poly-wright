//! A project's commands, as it gives them in words (`cargo test`,
//! `cd web && npm run build`), read into [`CommandSpec`]s: setup seeds a
//! `command` item from each, so a panel's Run button can run it.
//!
//! The text is split as a shell would split its words ([`parse`]: quotes,
//! backslashes, leading `NAME=value` variables, and one leading
//! `cd <folder> &&`), but nothing is ever run through a shell, so a command
//! that needs one (a pipe, `;` or `||`, a redirect, a `$VARIABLE`, a glob,
//! a `~`) is not read at all. Commands joined with `&&` need none: they
//! are one command's steps, run in order until one fails
//! ([`parse_steps`]). Its category comes from the words of its stage, then
//! of the command ([`category`]).

use std::collections::BTreeMap;

use serde_json::Map;

use super::{CommandCategory, CommandSpec};

/// A command's text, split into what it runs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Parsed {
    /// The program and its arguments.
    pub argv: Vec<String>,
    /// The folder a leading `cd <folder> &&` names.
    pub cwd: Option<String>,
    /// The variables its leading `NAME=value` words set.
    pub env: BTreeMap<String, String>,
}

/// One word of a command, or an operator between words.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    /// A word, its quotes and escapes taken away.
    Word(String),
    /// `&&`.
    And,
}

/// The characters that make an unquoted word need a shell.
const SHELL: [char; 13] = [
    '|', '&', ';', '<', '>', '$', '*', '?', '[', '(', ')', '`', '#',
];

/// `text`'s tokens, or `None` when it needs a shell to mean what it says.
fn tokens(text: &str) -> Option<Vec<Token>> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {
                if started {
                    out.push(Token::Word(std::mem::take(&mut word)));
                    started = false;
                }
            }
            '\'' => {
                started = true;
                loop {
                    match chars.next()? {
                        '\'' => break,
                        other => word.push(other),
                    }
                }
            }
            '"' => {
                started = true;
                loop {
                    match chars.next()? {
                        '"' => break,
                        '$' | '`' => return None,
                        '\\' => match chars.next()? {
                            next @ ('"' | '\\') => word.push(next),
                            next => {
                                word.push('\\');
                                word.push(next);
                            }
                        },
                        other => word.push(other),
                    }
                }
            }
            '\\' => {
                started = true;
                word.push(chars.next()?);
            }
            '&' if !started && chars.peek() == Some(&'&') => {
                chars.next();
                // `&&` must stand alone between words.
                if chars.peek().is_some_and(|next| !next.is_whitespace()) {
                    return None;
                }
                out.push(Token::And);
            }
            '~' if !started => return None,
            c if SHELL.contains(&c) => return None,
            other => {
                started = true;
                word.push(other);
            }
        }
    }
    if started {
        out.push(Token::Word(word));
    }
    Some(out)
}

/// Whether `word` sets a variable: `NAME=value`.
fn assignment(word: &str) -> Option<(&str, &str)> {
    let (name, value) = word.split_once('=')?;
    let mut chars = name.chars();
    let first = chars.next()?;
    let valid = (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_');
    valid.then_some((name, value))
}

/// A command's text that joins commands with `&&`, split into what it
/// runs: the last command, and each one before it, in order. A run does
/// them in that order and stops at the first that fails, as `&&` would.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Steps {
    /// The program and arguments of each command before the last.
    pub before: Vec<Vec<String>>,
    /// The last command, with the folder and the variables they all run
    /// in.
    pub last: Parsed,
}

/// One command's `words`, as its program with its arguments and the
/// variables its leading `NAME=value` words set; `None` when it names no
/// program.
fn step(mut words: Vec<String>) -> Option<(Vec<String>, BTreeMap<String, String>)> {
    let mut env = BTreeMap::new();
    while let Some((name, value)) = words.first().and_then(|word| assignment(word)) {
        env.insert(name.to_owned(), value.to_owned());
        words.remove(0);
    }
    words.first().filter(|program| !program.is_empty())?;
    Some((words, env))
}

/// `text` split into the commands it joins with `&&`, without a shell
/// ([`Steps`]; one command has none before it), or `None` when it needs
/// one, names nothing to run between two `&&`, or sets variables for one
/// of its commands the others don't have: the steps of a command run with
/// its variables.
pub fn parse_steps(text: &str) -> Option<Steps> {
    let tokens = tokens(text)?;
    let (cwd, rest) = match tokens.as_slice() {
        [Token::Word(cd), Token::Word(dir), Token::And, rest @ ..] if cd == "cd" => {
            (Some(dir.clone()), rest)
        }
        all => (None, all),
    };
    let mut earlier: Vec<Vec<String>> = Vec::new();
    let mut words: Vec<String> = Vec::new();
    for token in rest {
        match token {
            Token::Word(word) => words.push(word.clone()),
            Token::And => earlier.push(std::mem::take(&mut words)),
        }
    }
    let (argv, env) = step(words)?;
    let before = earlier
        .into_iter()
        .map(|words| step(words).and_then(|(argv, own)| (own == env).then_some(argv)))
        .collect::<Option<_>>()?;
    Some(Steps {
        before,
        last: Parsed {
            argv,
            cwd: cwd.filter(|dir| dir != "."),
            env,
        },
    })
}

/// `text` split into the one command it runs, without a shell, or `None`
/// when it needs one, names nothing to run, or joins several
/// ([`parse_steps`] reads those).
pub fn parse(text: &str) -> Option<Parsed> {
    let steps = parse_steps(text)?;
    steps.before.is_empty().then_some(steps.last)
}

/// The words that put a command in each category, the first match winning.
const CATEGORY_WORDS: [(CommandCategory, &[&str]); 6] = [
    (
        CommandCategory::External,
        &["deploy", "publish", "release", "upload", "push"],
    ),
    (
        CommandCategory::Destructive,
        &["clean", "reset", "wipe", "drop"],
    ),
    (
        CommandCategory::Check,
        &[
            "test",
            "tests",
            "lint",
            "check",
            "typecheck",
            "verify",
            "clippy",
        ],
    ),
    (
        CommandCategory::Make,
        &["build", "export", "package", "render", "compile", "bundle"],
    ),
    (
        CommandCategory::Edit,
        &["format", "fmt", "generate", "codegen"],
    ),
    (
        CommandCategory::Run,
        &["run", "start", "serve", "dev", "play", "launch", "preview"],
    ),
];

/// The category `text`'s words name, if any.
fn named(text: &str) -> Option<CommandCategory> {
    let words: Vec<String> = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    CATEGORY_WORDS
        .iter()
        .find(|(_, names)| words.iter().any(|word| names.contains(&word.as_str())))
        .map(|(category, _)| *category)
}

/// The category of a command of `stage` running `argv`: by its stage's
/// words, else its own (past its program), else `run`.
pub fn category(stage: &str, argv: &[String]) -> CommandCategory {
    let args = argv.get(1..).unwrap_or_default().join(" ");
    named(stage)
        .or_else(|| named(&args))
        .unwrap_or(CommandCategory::Run)
}

/// What a command of `stage` is called: `Run tests`, `Build`; its words
/// when it has no stage.
pub fn title(stage: &str, argv: &[String]) -> String {
    let stage = stage.trim();
    match stage.to_ascii_lowercase().as_str() {
        "" => argv.join(" "),
        "test" | "tests" => "Run tests".to_owned(),
        _ => {
            let mut chars = stage.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(chars).collect()
            })
        }
    }
}

/// The `command` item a project's command `text` of `stage` declares, or
/// `None` when it can't be run without a shell. Commands it joins with
/// `&&` are its last one, with the ones before it as its `before` steps.
pub fn from_text(stage: &str, text: &str) -> Option<CommandSpec> {
    let Steps {
        before,
        last: parsed,
    } = parse_steps(text)?;
    Some(CommandSpec {
        title: title(stage, &parsed.argv),
        category: category(stage, &parsed.argv),
        argv: parsed.argv,
        cwd: parsed.cwd,
        env: parsed.env,
        params: Map::new(),
        timeout_s: None,
        before,
        fails_on: Vec::new(),
    })
}

/// An id for a command item of `stage` running `argv`: its stage (or its
/// program) as lowercase words joined by dashes, `command` when there are
/// none.
pub fn slug(stage: &str, argv: &[String]) -> String {
    let from = match stage.trim() {
        "" => argv
            .first()
            .map_or("", |program| program.rsplit('/').next().unwrap_or(program)),
        stage => stage,
    };
    let words: Vec<String> = from
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    match words.is_empty() {
        true => "command".to_owned(),
        false => words.join("-"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(parsed: &Parsed) -> Vec<&str> {
        parsed.argv.iter().map(String::as_str).collect()
    }

    #[test]
    fn plain_and_quoted_words_split_as_a_shell_would() {
        let plain = parse("  cargo test --workspace ").unwrap();
        assert_eq!(words(&plain), ["cargo", "test", "--workspace"]);
        assert_eq!(plain.cwd, None);
        let quoted = parse(r#"godot --path . 'my game' "a \"b\" \\ \c" x\ y ''"#).unwrap();
        assert_eq!(
            words(&quoted),
            [
                "godot",
                "--path",
                ".",
                "my game",
                r#"a "b" \ \c"#,
                "x y",
                ""
            ]
        );
        let set = parse("RUST_LOG=info _X=1 cargo run").unwrap();
        assert_eq!(words(&set), ["cargo", "run"]);
        assert_eq!(set.env["RUST_LOG"], "info");
        assert_eq!(set.env["_X"], "1");
        // `=` past the first word is an argument.
        assert_eq!(words(&parse("make A=1").unwrap()), ["make", "A=1"]);
        assert_eq!(words(&parse("9x=1 run").unwrap()), ["9x=1", "run"]);
        assert_eq!(words(&parse("=x run").unwrap()), ["=x", "run"]);
    }

    #[test]
    fn a_leading_cd_becomes_the_folder() {
        let web = parse("cd web && npm run build").unwrap();
        assert_eq!(web.cwd.as_deref(), Some("web"));
        assert_eq!(words(&web), ["npm", "run", "build"]);
        assert_eq!(parse("cd . && make").unwrap().cwd, None);
    }

    #[test]
    fn commands_joined_with_and_are_steps_in_order() {
        let build = parse_steps("cmake -S . -B build && cmake --build build").unwrap();
        assert_eq!(build.before, [["cmake", "-S", ".", "-B", "build"]]);
        assert_eq!(words(&build.last), ["cmake", "--build", "build"]);
        assert_eq!(build.last.cwd, None);
        // A leading `cd` is the folder of them all, and variables they all
        // set are the command's.
        let web = parse_steps("cd web && A=1 npm ci && A=1 npm run build && A=1 npm test").unwrap();
        assert_eq!(web.before, [vec!["npm", "ci"], vec!["npm", "run", "build"]]);
        assert_eq!(words(&web.last), ["npm", "test"]);
        assert_eq!(web.last.cwd.as_deref(), Some("web"));
        assert_eq!(web.last.env["A"], "1");
        // One command has no step before it.
        assert_eq!(
            parse_steps("make").unwrap().before,
            Vec::<Vec<String>>::new()
        );
        // Several are not one command, but they make one item.
        assert_eq!(parse("a && b"), None);
        assert_eq!(parse("cd x && a && b"), None);
        let spec = from_text("build", "cmake -S . -B build && cmake --build build").unwrap();
        assert_eq!(spec.title, "Build");
        assert_eq!(spec.category, CommandCategory::Make);
        assert_eq!(spec.argv, ["cmake", "--build", "build"]);
        assert_eq!(spec.before, [["cmake", "-S", ".", "-B", "build"]]);
        // Nothing between two `&&`, or after the last; variables only one
        // of them has.
        for text in [
            "a && && b",
            "a &&",
            "&& a",
            "A=1 a && b",
            "a && A=1 b",
            "a && A=1",
        ] {
            assert_eq!(parse_steps(text), None, "{text:?}");
        }
    }

    #[test]
    fn what_needs_a_shell_is_not_read() {
        for text in [
            "a | b",
            "a || b",
            "a; b",
            "a > out",
            "echo $HOME",
            r#"echo "$HOME""#,
            "echo \"`x`\"",
            "rm *.o",
            "ls ~/x",
            "a &&b",
            "a & b",
            "'open",
            "\"open",
            "\"esc\\",
            "trailing\\",
            "",
            "   ",
            "A=1",
            "a # note",
        ] {
            assert_eq!(parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn categories_come_from_the_stage_then_the_command() {
        let argv = |text: &str| parse(text).unwrap().argv;
        let cases = [
            ("test", "cargo test", CommandCategory::Check),
            ("lint", "npm run lint", CommandCategory::Check),
            ("build", "npm run build", CommandCategory::Make),
            ("export", "godot --export-release", CommandCategory::Make),
            ("format", "cargo fmt", CommandCategory::Edit),
            ("dev", "npm run dev", CommandCategory::Run),
            ("deploy", "npm run deploy", CommandCategory::External),
            ("clean", "cargo clean", CommandCategory::Destructive),
            ("", "cargo test", CommandCategory::Check),
            ("", "npm publish", CommandCategory::External),
            ("other", "godot --path .", CommandCategory::Run),
            ("", "test", CommandCategory::Run),
        ];
        for (stage, text, want) in cases {
            assert_eq!(category(stage, &argv(text)), want, "{stage} {text}");
        }
        assert_eq!(category("", &[]), CommandCategory::Run);
    }

    #[test]
    fn titles_and_ids() {
        let argv = vec!["godot".to_owned(), "--path".to_owned(), ".".to_owned()];
        assert_eq!(title("test", &argv), "Run tests");
        assert_eq!(title(" build ", &argv), "Build");
        assert_eq!(title("", &argv), "godot --path .");
        assert_eq!(slug("Run tests", &argv), "run-tests");
        assert_eq!(slug("", &argv), "godot");
        assert_eq!(slug("", &["./bin/play.sh".to_owned()]), "play-sh");
        assert_eq!(slug("", &[]), "command");
        assert_eq!(slug("!!", &argv), "command");
        let spec = from_text("build", "cd web && NODE_ENV=prod npm run build").unwrap();
        assert_eq!(spec.title, "Build");
        assert_eq!(spec.category, CommandCategory::Make);
        assert_eq!(spec.cwd.as_deref(), Some("web"));
        assert_eq!(spec.env["NODE_ENV"], "prod");
        assert_eq!(spec.argv, ["npm", "run", "build"]);
        assert_eq!(from_text("build", "a | b"), None);
    }
}
