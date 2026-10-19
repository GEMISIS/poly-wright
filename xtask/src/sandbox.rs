//! `cargo xtask sandbox`: try PolyWright as a clean install, beside the real
//! one, without touching it.
//!
//! ```text
//! cargo xtask sandbox [--name NAME] [--reset] [-- <polywright args>]
//! ```
//!
//! It builds `polywright`, then runs `polywright --profile NAME [args]`
//! (default name `sandbox`), which opens its window on its own as usual. A
//! profile keeps everything under its own folder, its own keychain item and
//! its own Leviath home, so the real installation's settings, recents, window
//! state, keys and Leviath daemon are never read or changed.
//!
//! `--reset` first runs `polywright --profile NAME profile --reset`, which
//! stops the profile's Leviath daemon (`LEVIATH_HOME=<profile>/leviath lev
//! daemon stop`), deletes the profile's own keychain item, and removes the
//! profile's folders after printing what it removes. The next run is then a
//! true first launch, onboarding and all.
//!
//! Every run is in a scrubbed environment: no variable ending in `_API_KEY`
//! or `_TOKEN` reaches PolyWright, so a key exported in the shell cannot make
//! the sandbox look set up. Before the window opens it prints where the
//! profile keeps things (`polywright --profile NAME profile`) and how to
//! reset it.

use anyhow::{Result, bail, ensure};

use crate::debug::{binary_path, build_args};
use crate::runner::{RealRunner, Runner};

/// The profile used when no `--name` is given.
pub const DEFAULT_NAME: &str = "sandbox";

/// The most characters a profile name may have, as PolyWright allows.
pub const MAX_NAME_CHARS: usize = 32;

/// What `cargo xtask sandbox` was asked to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxMode {
    /// The profile's name.
    pub name: String,
    /// Remove the profile first, so this run is a first launch.
    pub reset: bool,
    /// More arguments for `polywright`, everything after `--`.
    pub args: Vec<String>,
}

impl Default for SandboxMode {
    fn default() -> Self {
        Self {
            name: DEFAULT_NAME.to_owned(),
            reset: false,
            args: Vec::new(),
        }
    }
}

impl SandboxMode {
    /// Parse the arguments following `cargo xtask sandbox`.
    pub fn parse(args: &[String]) -> Result<Self> {
        let (flags, program_args) = match args.iter().position(|a| a == "--") {
            Some(at) => (&args[..at], &args[at + 1..]),
            None => (args, &[][..]),
        };
        let mut mode = Self {
            args: program_args.to_vec(),
            ..Self::default()
        };
        let mut flags = flags.iter();
        while let Some(flag) = flags.next() {
            match flag.as_str() {
                "--reset" => mode.reset = true,
                "--name" => match flags.next() {
                    Some(name) => mode.name = valid_name(name)?,
                    None => bail!("`--name` needs a profile name, e.g. `--name try-onboarding`"),
                },
                other => bail!(
                    "unknown `sandbox` argument `{other}` (expected `--name NAME`, `--reset`, \
                     or `-- <polywright args>`)"
                ),
            }
        }
        Ok(mode)
    }
}

/// `name` when PolyWright takes it as a profile name: lowercase letters,
/// digits and dashes, at most [`MAX_NAME_CHARS`].
pub fn valid_name(name: &str) -> Result<String> {
    let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    ensure!(
        !name.is_empty() && name.chars().count() <= MAX_NAME_CHARS && name.chars().all(allowed),
        "`{name}` is not a profile name: use lowercase letters, digits and dashes, at most \
         {MAX_NAME_CHARS} of them"
    );
    Ok(name.to_owned())
}

/// The variables a sandbox never sees: every one in `names` that ends in
/// `_API_KEY` or `_TOKEN`.
pub fn secret_names(names: impl IntoIterator<Item = String>) -> Vec<String> {
    names
        .into_iter()
        .filter(|name| name.ends_with("_API_KEY") || name.ends_with("_TOKEN"))
        .collect()
}

/// Build and run the sandbox with the real runner, scrubbing this process's
/// environment.
pub fn run(mode: SandboxMode) -> Result<()> {
    let names = std::env::vars_os().filter_map(|(name, _)| name.into_string().ok());
    run_with(&RealRunner, &mode, &secret_names(names))
}

/// Build `polywright` with `runner`, reset the profile when asked, show it,
/// and run it, every run without the variables named in `remove`.
pub fn run_with(runner: &dyn Runner, mode: &SandboxMode, remove: &[String]) -> Result<()> {
    let build = build_args(false);
    ensure!(runner.cargo(&build)?, "`cargo {}` failed", build.join(" "));
    let bin = binary_path(&runner.cargo_metadata()?, std::env::consts::EXE_SUFFIX)?;
    let bin = bin.to_string_lossy();
    let name = mode.name.as_str();
    let profile = ["--profile", name];
    if mode.reset {
        let reset = [&profile[..], &["profile", "--reset"]].concat();
        ensure!(
            runner.run_scrubbed(&bin, &reset, remove)?,
            "resetting the sandbox profile `{name}` failed"
        );
    }
    let show = [&profile[..], &["profile"]].concat();
    ensure!(
        runner.run_scrubbed(&bin, &show, remove)?,
        "`polywright --profile {name} profile` failed"
    );
    println!("[xtask sandbox] reset it with: cargo xtask sandbox --name {name} --reset");
    let extra: Vec<&str> = mode.args.iter().map(String::as_str).collect();
    let open = [&profile[..], &extra].concat();
    ensure!(
        runner.run_scrubbed(&bin, &open, remove)?,
        "`polywright --profile {name}` failed"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::mock::MockRunner;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    fn meta() -> serde_json::Value {
        serde_json::json!({ "target_directory": "/t" })
    }

    fn bin() -> String {
        let exe = format!("polywright{}", std::env::consts::EXE_SUFFIX);
        std::path::Path::new("/t")
            .join("debug")
            .join(exe)
            .to_string_lossy()
            .into_owned()
    }

    #[test]
    fn the_default_is_a_profile_named_sandbox() {
        assert_eq!(SandboxMode::parse(&[]).unwrap(), SandboxMode::default());
        assert_eq!(SandboxMode::default().name, "sandbox");
    }

    #[test]
    fn a_name_a_reset_and_polywright_s_arguments_are_parsed() {
        assert_eq!(
            SandboxMode::parse(&args(&[
                "--reset",
                "--name",
                "smoke",
                "--",
                "--foreground",
                "--name"
            ]))
            .unwrap(),
            SandboxMode {
                name: "smoke".to_owned(),
                reset: true,
                args: args(&["--foreground", "--name"]),
            }
        );
    }

    #[test]
    fn bad_arguments_and_names_are_refused() {
        let err = SandboxMode::parse(&args(&["--name"])).unwrap_err();
        assert!(err.to_string().contains("needs a profile name"), "{err}");
        let err = SandboxMode::parse(&args(&["--bogus"])).unwrap_err();
        assert!(err.to_string().contains("`--bogus`"), "{err}");
        for bad in ["", "Caps", "a_b", &"a".repeat(33)] {
            let err = SandboxMode::parse(&args(&["--name", bad])).unwrap_err();
            assert!(
                err.to_string().contains("is not a profile name"),
                "{bad}: {err}"
            );
        }
        assert_eq!(valid_name(&"a".repeat(32)).unwrap(), "a".repeat(32));
    }

    #[test]
    fn only_keys_and_tokens_are_scrubbed() {
        assert_eq!(
            secret_names(args(&[
                "META_AI_API_KEY",
                "PATH",
                "GITHUB_TOKEN",
                "HOME",
                "POLYWRIGHT_META_AI_API_KEY"
            ])),
            args(&[
                "META_AI_API_KEY",
                "GITHUB_TOKEN",
                "POLYWRIGHT_META_AI_API_KEY"
            ])
        );
    }

    #[test]
    fn a_run_builds_shows_the_profile_and_opens_it_scrubbed() {
        let mock = MockRunner::new().with_metadata(Some(meta()));
        let mode = SandboxMode {
            args: args(&["--foreground"]),
            ..SandboxMode::default()
        };
        let remove = args(&["META_AI_API_KEY"]);
        run_with(&mock, &mode, &remove).unwrap();
        let calls = mock.calls.borrow();
        assert_eq!(calls[0].program, "cargo");
        assert_eq!(
            calls[0].args,
            args(&["build", "-p", "polywright", "--bin", "polywright"])
        );
        assert_eq!(calls[1].program, bin());
        assert_eq!(calls[1].args, args(&["--profile", "sandbox", "profile"]));
        assert_eq!(
            calls[2].args,
            args(&["--profile", "sandbox", "--foreground"])
        );
        assert_eq!(calls.len(), 3, "no reset");
        for call in &calls[1..] {
            assert_eq!(call.removed, remove);
        }
    }

    #[test]
    fn a_reset_comes_first() {
        let mock = MockRunner::new().with_metadata(Some(meta()));
        let mode = SandboxMode {
            name: "smoke".to_owned(),
            reset: true,
            args: Vec::new(),
        };
        run_with(&mock, &mode, &[]).unwrap();
        assert_eq!(
            mock.arg_lists()[1..],
            [
                args(&["--profile", "smoke", "profile", "--reset"]),
                args(&["--profile", "smoke", "profile"]),
                args(&["--profile", "smoke"]),
            ]
        );
    }

    #[test]
    fn each_failure_stops_the_run() {
        let mode = SandboxMode {
            reset: true,
            ..SandboxMode::default()
        };
        let expected = [
            "`cargo build -p polywright --bin polywright` failed",
            "resetting the sandbox profile `sandbox` failed",
            "`polywright --profile sandbox profile` failed",
            "`polywright --profile sandbox` failed",
        ];
        for (failing, message) in expected.iter().enumerate() {
            let mut outcomes = vec![Ok(true); failing];
            outcomes.push(Ok(false));
            let mock = MockRunner::new()
                .with_metadata(Some(meta()))
                .with_outcomes(outcomes);
            let err = run_with(&mock, &mode, &[]).unwrap_err();
            assert_eq!(err.to_string(), *message);
        }
        let no_meta = MockRunner::new().with_metadata(None);
        assert!(run_with(&no_meta, &mode, &[]).is_err());
    }
}
