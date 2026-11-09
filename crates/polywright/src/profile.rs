//! The dev sandbox: a clean install that never touches the real one.
//!
//! `polywright --sandbox` (or `POLYWRIGHT_SANDBOX=1`) runs PolyWright as a
//! fresh installation would, beside the real one. It is one sandbox, with no
//! names, and it keeps its state between runs:
//!
//! - everything it saves lives under the sandbox's root
//!   ([`polywright_core::profile`]), and with no sandbox every path is the
//!   one PolyWright has always used;
//! - its own keys are keychain items of its own, it reads only its own
//!   Leviath home's settings, never Leviath's keychain, and keys in the
//!   environment are ignored
//!   ([`polywright_llm::CredsScope`]);
//! - every `lev` it runs gets the sandbox's own `LEVIATH_HOME`, so it has a
//!   daemon, config and credential store of its own and never contacts the
//!   user's daemon; the environment's API keys and tokens are kept from it
//!   too ([`leviath_isolation`]);
//! - its windows say `Sandbox`.
//!
//! `polywright sandbox reset` starts it over ([`reset`]): it stops the
//! sandbox's daemon, deletes its keychain item and removes its folders, so
//! the next run is a true first launch.

use std::ffi::OsString;
use std::io::Write;

use anyhow::Context;
use polywright_core::profile::{BaseDirs, Profile, SANDBOX_ENV, Sandbox};
use polywright_leviath::Isolation;
use polywright_llm::CredsScope;

use crate::Env;

/// Whether `POLYWRIGHT_SANDBOX` asks for the sandbox: `1`, `true`, `yes` or
/// `on`, in any case.
fn sandbox_env(env: &dyn Env) -> bool {
    env.var(SANDBOX_ENV).is_some_and(|text| {
        ["1", "true", "yes", "on"]
            .iter()
            .any(|yes| text.trim().eq_ignore_ascii_case(yes))
    })
}

/// The profile the command line asks for: the sandbox when `--sandbox`
/// (`flag`) or [`SANDBOX_ENV`] says so, otherwise the real installation, all
/// in the folders `dirs` names.
pub fn resolve(flag: bool, env: &dyn Env, dirs: BaseDirs) -> anyhow::Result<Profile> {
    match flag || sandbox_env(env) {
        true => Ok(Profile::sandbox(dirs)?),
        false => Ok(Profile::real(dirs)),
    }
}

/// Whether the variable `name` holds a secret a sandbox keeps from Leviath:
/// an API key or a token.
pub fn is_secret_name(name: &str) -> bool {
    name.ends_with("_API_KEY") || name.ends_with("_TOKEN")
}

/// How every `lev` runs in `profile` on the operating system named `os`:
/// in the sandbox's own Leviath home, without the environment's API keys and
/// tokens. `None` for the real installation, whose `lev` runs as it always
/// has.
pub fn leviath_isolation(profile: &Profile, os: &str, env: &dyn Env) -> Option<Isolation> {
    let sandbox = profile.as_sandbox()?;
    let remove = env
        .names()
        .into_iter()
        .filter(|name| is_secret_name(name))
        .map(OsString::from)
        .collect();
    Some(Isolation {
        home: sandbox.leviath_home(os).home,
        remove,
    })
}

/// What resetting the sandbox needs from outside: its Leviath daemon and its
/// keychain item. A seam, so `sandbox reset` is tested without `lev` or the
/// OS credential store.
pub trait SandboxTools {
    /// Stop the sandbox's own Leviath daemon, and say what `lev` answered.
    fn stop_daemon(&self, profile: &Profile) -> Result<String, String>;
    /// Delete the sandbox's own keychain item; whether there was one.
    fn forget_key(&self, profile: &Profile) -> Result<bool, String>;
}

/// What a reset says when the sandbox has nothing to remove.
pub const NOTHING_TO_REMOVE: &str = "Nothing to remove: the sandbox has no daemon, key or files.";

/// `polywright sandbox reset`: stop the sandbox's daemon, delete its key and
/// remove its folders, saying what each step removes. It is safe to run
/// again: with nothing left it says so.
///
/// A step that fails stops the reset, so nothing is removed from under a
/// daemon that still runs. `profile` is the sandbox: the command never runs
/// in the real installation.
pub fn reset(
    profile: &Profile,
    os: &str,
    tools: &dyn SandboxTools,
    out: &mut dyn Write,
) -> anyhow::Result<()> {
    let mut lines = Vec::new();
    let stopped = stop_and_forget(profile, os, tools, &mut lines);
    if lines.is_empty() && stopped.is_ok() {
        return writeln!(out, "{NOTHING_TO_REMOVE}").context("could not write the reset");
    }
    if !lines.is_empty() {
        writeln!(out, "Resetting the sandbox:\n{}", lines.join("\n"))
            .context("could not write the reset")?;
    }
    stopped?;
    let sandbox = sandbox_of(profile);
    sandbox
        .remove(os)
        .with_context(|| format!("could not remove {}", sandbox.root().display()))?;
    writeln!(
        out,
        "Done. The next --sandbox run starts like a first install."
    )
    .context("could not write the reset")
}

/// The sandbox in `profile`, which `sandbox reset` always runs in.
fn sandbox_of(profile: &Profile) -> &Sandbox {
    profile
        .as_sandbox()
        .expect("`sandbox reset` runs in the sandbox")
}

/// Stop the sandbox's daemon and delete its keychain item, then list what is
/// left to remove, each as a line in `lines`. A step with nothing to do adds
/// no line.
fn stop_and_forget(
    profile: &Profile,
    os: &str,
    tools: &dyn SandboxTools,
    lines: &mut Vec<String>,
) -> anyhow::Result<()> {
    let sandbox = sandbox_of(profile);
    let leviath = sandbox.leviath_home(os);
    if leviath.home.exists() {
        let said = tools.stop_daemon(profile).map_err(|error| {
            anyhow::anyhow!(
                "could not stop the sandbox's Leviath daemon, so nothing was removed: {error}"
            )
        })?;
        let home = leviath.home.display();
        lines.push(format!(
            "- stopped its Leviath daemon (LEVIATH_HOME={home}): {said}"
        ));
    }
    let service = CredsScope::for_profile(profile, os)
        .own_service()
        .to_string();
    let deleted = tools.forget_key(profile).map_err(|error| {
        anyhow::anyhow!("could not delete the sandbox's key, so its folders were kept: {error}")
    })?;
    if deleted {
        lines.push(format!(
            "- deleted its key in the OS credential store ({service})"
        ));
    }
    lines.extend(
        sandbox
            .existing(os)
            .iter()
            .map(|path| format!("- removing {}", path.display())),
    );
    Ok(())
}

#[cfg(test)]
#[path = "profile_tests.rs"]
mod tests;
