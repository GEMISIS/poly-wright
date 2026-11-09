//! Reading a shell command an agent wants to run: which [`CommandCategory`]
//! it falls in, and so whether its effects stay in the task's workspace.
//!
//! Pure functions, no I/O. The reading is deliberately cautious: whatever it
//! cannot follow (a substitution, `eval`, `sh -c`) is external, so it asks.
//! The one-way categories are the same ones a panel's commands use
//! ([`CommandCategory::is_one_way`]), so there is one set of doors.
//!
//! * External: publishes, deploys or pushes (`git push`, `npm publish`,
//!   `cargo publish`, `gh`, `scp`, `rsync` to a host, a `curl` that sends
//!   data to a host other than this machine), and installs software outside
//!   the project (`brew`, `apt`, `pip install`, `npm -g`, `cargo install`).
//! * Spending: provisioning that bills (`terraform apply`, a cloud CLI
//!   creating or deploying something).
//! * Destructive: `sudo`, and deleting or modifying a path outside the
//!   workspace (a redirect included).
//!
//! Everything else stays in the workspace: `Check` for a test or lint run,
//! `Edit` for a command that changes files there, `Make` for the rest.

use std::path::{Component, Path, PathBuf};

use polywright_core::command::CommandCategory;

/// The category of the shell `command`, run in the workspace `workdir`.
pub fn classify(command: &str, workdir: &Path) -> CommandCategory {
    if command.contains("$(") || command.contains('`') {
        return CommandCategory::External;
    }
    let mut cwd = workdir.to_path_buf();
    let mut found = CommandCategory::Make;
    let mut piped = false;
    for segment in segments(command) {
        let category = segment_category(&segment.words, piped, workdir, &mut cwd);
        piped = segment.piped_on;
        if rank(category) > rank(found) {
            found = category;
        }
    }
    found
}

/// How worrying a category is; the most worrying one in a command wins.
fn rank(category: CommandCategory) -> u8 {
    match category {
        CommandCategory::Spending => 6,
        CommandCategory::Destructive => 5,
        CommandCategory::External => 4,
        CommandCategory::Edit => 3,
        CommandCategory::Check => 1,
        CommandCategory::Run | CommandCategory::Make => 0,
    }
}

/// One simple command of a line, as words with quotes taken off.
struct Segment {
    words: Vec<String>,
    /// Whether the next segment reads this one's output (`|`).
    piped_on: bool,
}

/// Split `command` into simple commands at `;`, `&`, `|` and newlines,
/// outside quotes.
fn segments(command: &str) -> Vec<Segment> {
    let mut out = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut has_word = false;
    let mut quote: Option<char> = None;
    let flush = |words: &mut Vec<String>, word: &mut String, has_word: &mut bool| {
        if *has_word {
            words.push(std::mem::take(word));
            *has_word = false;
        }
    };
    let mut chars = command.chars().peekable();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => word.push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                has_word = true;
            }
            (None, '\\') => {
                if let Some(next) = chars.next() {
                    word.push(next);
                    has_word = true;
                }
            }
            (None, c) if c.is_whitespace() && c != '\n' => {
                flush(&mut words, &mut word, &mut has_word);
            }
            // `2>&1` and `&>file` are redirects, not separators.
            (None, '&') if word.ends_with('>') || chars.peek() == Some(&'>') => {
                word.push(c);
                has_word = true;
            }
            (None, ';' | '\n' | '&' | '|') => {
                flush(&mut words, &mut word, &mut has_word);
                let piped_on = c == '|';
                // `&&`, `||` and `|&` are one separator.
                if matches!(c, '&' | '|') && chars.peek() == Some(&c) {
                    chars.next();
                }
                if !words.is_empty() {
                    out.push(Segment {
                        words: std::mem::take(&mut words),
                        piped_on,
                    });
                }
            }
            (None, c) => {
                word.push(c);
                has_word = true;
            }
        }
    }
    flush(&mut words, &mut word, &mut has_word);
    if !words.is_empty() {
        out.push(Segment {
            words,
            piped_on: false,
        });
    }
    out
}

/// The category of one simple command. `piped` is whether it reads the
/// previous command's output.
fn segment_category(
    words: &[String],
    piped: bool,
    workdir: &Path,
    cwd: &mut PathBuf,
) -> CommandCategory {
    let words = strip_prefixes(words);
    let Some(program) = words.first() else {
        return CommandCategory::Make;
    };
    let name = program.rsplit('/').next().unwrap_or(program);
    let args: Vec<&str> = words[1..].iter().map(String::as_str).collect();
    let mut category = program_category(name, &args, piped);
    if let Some(escaped) = writes_outside(name, words, workdir, cwd) {
        let effect = if escaped {
            CommandCategory::Destructive
        } else {
            CommandCategory::Edit
        };
        category = rank_max(category, effect);
    }
    category
}

/// The more worrying of two categories.
fn rank_max(a: CommandCategory, b: CommandCategory) -> CommandCategory {
    if rank(b) > rank(a) { b } else { a }
}

/// `words` without leading `VAR=value` assignments and the wrappers that
/// only run what follows.
fn strip_prefixes(words: &[String]) -> &[String] {
    let mut at = 0;
    while let Some(word) = words.get(at) {
        let assignment = word
            .split_once('=')
            .is_some_and(|(key, _)| !key.is_empty() && key.chars().all(is_name_char));
        let wrapper = matches!(word.as_str(), "env" | "time" | "nohup" | "command" | "exec");
        if !(assignment || wrapper) {
            break;
        }
        at += 1;
    }
    &words[at..]
}

/// Whether `c` can be in a variable's name.
fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Whether any of `args` is exactly one of `flags`.
fn has_flag(args: &[&str], flags: &[&str]) -> bool {
    args.iter().any(|arg| flags.contains(arg))
}

/// The first argument that is not an option.
fn first_word<'a>(args: &[&'a str]) -> Option<&'a str> {
    args.iter().copied().find(|arg| !arg.starts_with('-'))
}

/// The category of program `name` run with `args`, whatever it touches.
fn program_category(name: &str, args: &[&str], piped: bool) -> CommandCategory {
    use CommandCategory::{Check, External, Make};
    let sub = first_word(args).unwrap_or_default();
    match name {
        "sudo" | "doas" | "su" => CommandCategory::Destructive,
        "eval" | "source" | "." => External,
        "sh" | "bash" | "zsh" | "dash" | "fish" => {
            if piped || has_flag(args, &["-c"]) {
                External
            } else {
                Make
            }
        }
        "git" => {
            let verb = git_verb(args);
            if matches!(verb, "push" | "send-email" | "svn") {
                External
            } else {
                Make
            }
        }
        "npm" | "pnpm" | "yarn" | "bun" => {
            if matches!(
                sub,
                "publish" | "login" | "adduser" | "deploy" | "unpublish"
            ) || has_flag(args, &["-g", "--global", "--location=global"])
            {
                External
            } else if sub == "test" {
                Check
            } else {
                Make
            }
        }
        "cargo" => match sub {
            "publish" | "install" | "login" | "yank" | "owner" => External,
            "test" | "check" | "clippy" | "fmt" | "nextest" => Check,
            _ => Make,
        },
        "gh" => {
            let reads = args.iter().any(|arg| {
                matches!(
                    *arg,
                    "view" | "list" | "status" | "diff" | "checks" | "browse"
                )
            });
            if reads { Make } else { External }
        }
        "brew" | "apt" | "apt-get" | "dnf" | "yum" | "pacman" | "apk" | "choco" | "winget"
        | "port" | "snap" | "pipx" | "gem" | "go" | "rustup" | "nix" | "nix-env"
            if installs(name, sub) =>
        {
            External
        }
        "pip" | "pip3" if sub == "install" => {
            if has_flag(args, &["-t", "--target"]) {
                Make
            } else {
                External
            }
        }
        "uv" if matches!(sub, "tool") || has_flag(args, &["--system"]) => External,
        "scp" | "sftp" | "ssh" | "ftp" | "rclone" | "twine" | "wrangler" | "firebase"
        | "vercel" | "netlify" | "heroku" | "flyctl" | "fly" | "kubectl" | "helm" | "doctl"
        | "pulumi" | "terraform" | "aws" | "gcloud" | "az" | "stripe" => cloud(name, args, sub),
        "docker" | "podman" => {
            if matches!(sub, "push" | "login") {
                External
            } else {
                Make
            }
        }
        "rsync" => {
            if args.iter().any(|arg| is_remote(arg)) {
                External
            } else {
                Make
            }
        }
        "curl" | "wget" | "http" | "https" => {
            if sends(name, args) && args.iter().any(|arg| leaves_machine(arg)) {
                External
            } else {
                Make
            }
        }
        "pytest" | "jest" | "vitest" | "ctest" | "tox" | "eslint" | "ruff" | "mypy"
        | "shellcheck" | "tsc" => Check,
        _ => {
            if args
                .iter()
                .any(|arg| matches!(*arg, "test" | "check" | "lint"))
            {
                Check
            } else {
                Make
            }
        }
    }
}

/// The git subcommand in `args`, past its global options.
fn git_verb<'a>(args: &[&'a str]) -> &'a str {
    let mut at = 0;
    while let Some(arg) = args.get(at) {
        match *arg {
            "-C" | "-c" | "--git-dir" | "--work-tree" | "--namespace" => at += 2,
            other if other.starts_with('-') => at += 1,
            other => return other,
        }
    }
    ""
}

/// Whether package manager `name` is asked to install or change software.
fn installs(name: &str, sub: &str) -> bool {
    match name {
        "go" => sub == "install",
        "rustup" => matches!(sub, "install" | "update" | "toolchain"),
        "nix" | "nix-env" => true,
        _ => {
            matches!(
                sub,
                "install" | "upgrade" | "update" | "remove" | "uninstall" | "reinstall" | "add"
            )
        }
    }
}

/// A cloud, deploy or remote tool: external, and spending when what it
/// does bills.
fn cloud(name: &str, args: &[&str], sub: &str) -> CommandCategory {
    let bills = match name {
        "terraform" => matches!(sub, "apply"),
        "pulumi" => sub == "up",
        "aws" | "gcloud" | "az" | "doctl" | "flyctl" | "fly" => args.iter().any(|arg| {
            matches!(
                *arg,
                "create" | "run-instances" | "deploy" | "launch" | "provision" | "scale"
            )
        }),
        _ => false,
    };
    if bills {
        CommandCategory::Spending
    } else {
        CommandCategory::External
    }
}

/// Whether a `curl`-like call sends data or changes something remotely.
fn sends(name: &str, args: &[&str]) -> bool {
    let mut previous = "";
    for arg in args {
        let writing_method = matches!(previous, "-X" | "--request" | "--method")
            && matches!(
                arg.to_ascii_uppercase().as_str(),
                "POST" | "PUT" | "PATCH" | "DELETE"
            );
        let method = arg
            .strip_prefix("--request=")
            .or_else(|| arg.strip_prefix("--method="))
            .or_else(|| arg.strip_prefix("-X"))
            .is_some_and(|method| {
                matches!(
                    method.to_ascii_uppercase().as_str(),
                    "POST" | "PUT" | "PATCH" | "DELETE"
                )
            });
        let data = arg.starts_with("--data")
            || arg.starts_with("--form")
            || arg.starts_with("--upload-file")
            || arg.starts_with("--post-")
            || arg.starts_with("--json")
            || matches!(*arg, "-d" | "-F" | "-T");
        // `http`/`https` (HTTPie) name the method as a word.
        let word =
            matches!(name, "http" | "https") && matches!(*arg, "POST" | "PUT" | "PATCH" | "DELETE");
        if writing_method || method || data || word {
            return true;
        }
        previous = arg;
    }
    false
}

/// Whether `arg` is an address on another machine: a URL whose host is not
/// this one, or a bare host name.
fn leaves_machine(arg: &str) -> bool {
    let Some((scheme, rest)) = arg.split_once("://") else {
        return false;
    };
    if scheme.is_empty() || !scheme.chars().all(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default();
    let host = match host.strip_prefix('[') {
        Some(inner) => inner.split(']').next().unwrap_or_default(),
        None => host.split(':').next().unwrap_or_default(),
    };
    !matches!(host, "localhost" | "127.0.0.1" | "::1" | "0.0.0.0")
}

/// Whether `arg` names a path on another host, `user@host:path` or
/// `host:path`, as `scp` and `rsync` do.
fn is_remote(arg: &str) -> bool {
    if arg.starts_with('-') || arg.starts_with('/') || arg.starts_with('.') {
        return false;
    }
    match arg.split_once(':') {
        Some((host, _)) => !host.is_empty() && !host.contains('/') && host.len() > 1,
        None => false,
    }
}

/// Whether the command changes files: `Some(true)` when one is outside
/// `workdir`, `Some(false)` when they are all inside, `None` when it
/// changes none. Moves `cwd` for `cd`.
fn writes_outside(name: &str, words: &[String], workdir: &Path, cwd: &mut PathBuf) -> Option<bool> {
    let args = &words[1..];
    if name == "cd" || name == "pushd" {
        let target = first_word(&args.iter().map(String::as_str).collect::<Vec<_>>())
            .unwrap_or("~")
            .to_string();
        *cwd = resolve(cwd, &target);
        return None;
    }
    let mut targets: Vec<&str> = redirects(words);
    let flagged: Vec<&str> = args.iter().map(String::as_str).collect();
    let mutating = match name {
        "rm" | "rmdir" | "mv" | "cp" | "chmod" | "chown" | "chgrp" | "ln" | "mkdir" | "touch"
        | "tee" | "shred" | "truncate" | "install" | "mkfs" | "unlink" => true,
        "sed" => args
            .iter()
            .any(|arg| arg.starts_with("-i") || arg == "--in-place"),
        "find" => has_flag(&flagged, &["-delete", "-exec", "-execdir"]),
        "dd" | "rsync" => true,
        _ => false,
    };
    if mutating {
        targets.extend(
            flagged
                .iter()
                .filter(|arg| !arg.starts_with('-') && !arg.contains('=')),
        );
        targets.extend(flagged.iter().filter_map(|arg| arg.strip_prefix("of=")));
    }
    if !mutating && targets.is_empty() {
        return None;
    }
    let outside = targets.iter().any(|target| !inside(cwd, target, workdir));
    // `cd` outside the workspace puts every later relative path outside.
    let moved = !cwd.starts_with(workdir) && mutating;
    Some(outside || moved)
}

/// The targets of the redirects in `words` (`>`, `>>`, `2>`, `&>`).
fn redirects(words: &[String]) -> Vec<&str> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(word) = words.get(at) {
        at += 1;
        let Some((_, after)) = word.split_once('>') else {
            continue;
        };
        let rest = after.trim_start_matches('>');
        let target = match rest.is_empty() {
            true => {
                let next = words.get(at).map(String::as_str).unwrap_or_default();
                at += 1;
                next
            }
            false => rest,
        };
        // `2>&1` duplicates a descriptor.
        if !target.starts_with('&') && target != "/dev/null" && !target.is_empty() {
            out.push(target);
        }
    }
    out
}

/// Whether `path`, from `cwd`, is inside `workdir`.
pub(crate) fn inside(cwd: &Path, path: &str, workdir: &Path) -> bool {
    resolve(cwd, path).starts_with(workdir)
}

/// `path` from `cwd`, lexically, with `.` and `..` folded. A home or
/// variable path resolves to the filesystem root's `~`, never inside.
fn resolve(cwd: &Path, path: &str) -> PathBuf {
    if path.starts_with('~') || path.starts_with('$') {
        return PathBuf::from("/~");
    }
    let mut out = PathBuf::new();
    for part in cwd.join(path).components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// The approval prompt's `tool` text (`shell: npm test`) as its command, or
/// `None` for any tool other than the shell.
pub fn shell_of(tool: &str) -> Option<&str> {
    let (name, command) = tool.split_once(':')?;
    matches!(name.trim(), "shell" | "bash").then(|| command.trim())
}

#[cfg(test)]
mod tests;
