//! Sandbox profiles: a clean install that never touches the real one.
//!
//! `polywright --profile <name>` (or `POLYWRIGHT_PROFILE=<name>`) runs
//! PolyWright as a fresh installation would, beside the real one:
//!
//! - everything it saves lives under the profile's root
//!   ([`polywright_core::profile`]), and with no profile every path is the
//!   one PolyWright has always used;
//! - its own key is a keychain item of its own, and it never reads or writes
//!   Leviath's item; keys in the environment are ignored unless
//!   `--profile-env` is given ([`polywright_llm::KeyScope`]);
//! - every `lev` it runs gets the profile's own `LEVIATH_HOME`, so it has a
//!   daemon, config and credential store of its own and never contacts the
//!   user's daemon; the environment's API keys and tokens are kept from it
//!   too, unless `--profile-env` is given ([`leviath_isolation`]);
//! - its windows say `Sandbox · <name>`.
//!
//! `polywright --profile <name> profile` prints where the profile keeps
//! things, and `--reset` removes it ([`run`]): it stops the profile's daemon,
//! deletes its keychain item and removes its folders, so the next run is a
//! true first launch. `cargo xtask sandbox` builds and runs one.

use std::ffi::OsString;
use std::io::Write;

use anyhow::Context;
use polywright_core::profile::{BaseDirs, PROFILE_ENV, Profile, ProfileName, Sandbox};
use polywright_leviath::Isolation;
use polywright_llm::KeyScope;

use crate::{Env, UsageError};

/// What `--profile-env` without a profile is refused with.
pub const ENV_WITHOUT_PROFILE: &str =
    "--profile-env applies only to a sandbox profile; give --profile NAME too";

/// What the `profile` command is refused with outside a sandbox.
pub const NOT_A_SANDBOX: &str = "`profile` works on a sandbox profile only: give --profile NAME \
     (it never touches the real installation)";

/// The profile the command line asks for: the `--profile` flag, then
/// [`PROFILE_ENV`] when it is set and not blank, otherwise the real
/// installation, all in the folders `dirs` names.
///
/// A bad name in the environment, and `--profile-env` (`allow_env`) without
/// a profile, are [`UsageError`]s.
pub fn resolve(
    flag: Option<ProfileName>,
    allow_env: bool,
    env: &dyn Env,
    dirs: BaseDirs,
) -> anyhow::Result<Profile> {
    let name = match flag {
        Some(name) => Some(name),
        None => from_env(env)?,
    };
    match name {
        Some(name) => Ok(Profile::sandbox(name, allow_env, dirs)?),
        None if allow_env => Err(UsageError(ENV_WITHOUT_PROFILE.to_string()).into()),
        None => Ok(Profile::real(dirs)),
    }
}

/// The profile [`PROFILE_ENV`] names, if it is set and not blank.
fn from_env(env: &dyn Env) -> anyhow::Result<Option<ProfileName>> {
    let Some(text) = env.var(PROFILE_ENV).filter(|text| !text.trim().is_empty()) else {
        return Ok(None);
    };
    match ProfileName::parse(text.trim()) {
        Ok(name) => Ok(Some(name)),
        Err(error) => Err(UsageError(format!("{PROFILE_ENV}: {error}")).into()),
    }
}

/// Whether the variable `name` holds a secret a sandbox keeps from Leviath:
/// an API key or a token.
pub fn is_secret_name(name: &str) -> bool {
    name.ends_with("_API_KEY") || name.ends_with("_TOKEN")
}

/// How every `lev` runs in `profile` on the operating system named `os`:
/// in the sandbox's own Leviath home, without the environment's API keys and
/// tokens unless the sandbox allows them. `None` for the real installation,
/// whose `lev` runs as it always has.
pub fn leviath_isolation(profile: &Profile, os: &str, env: &dyn Env) -> Option<Isolation> {
    let sandbox = profile.as_sandbox()?;
    let remove = match sandbox.allows_env() {
        true => Vec::new(),
        false => env
            .names()
            .into_iter()
            .filter(|name| is_secret_name(name))
            .map(OsString::from)
            .collect(),
    };
    Some(Isolation {
        home: sandbox.leviath_home(os).home,
        remove,
        sidecars: sandbox.sidecars(),
    })
}

/// What resetting a sandbox needs from outside: its Leviath daemon and its
/// keychain item. A seam, so the `profile` command is tested without `lev`
/// or the OS credential store.
pub trait SandboxTools {
    /// Stop the sandbox's own Leviath daemon, and say what `lev` answered.
    fn stop_daemon(&self, profile: &Profile) -> Result<String, String>;
    /// Delete the sandbox's own keychain item; whether there was one.
    fn forget_key(&self, profile: &Profile) -> Result<bool, String>;
}

/// `polywright --profile <name> profile [--reset]`: print where the sandbox
/// keeps things, or, with `reset`, remove it. Refused for the real
/// installation, which this never touches.
pub fn run(
    profile: &Profile,
    reset: bool,
    os: &str,
    tools: &dyn SandboxTools,
    out: &mut dyn Write,
) -> anyhow::Result<()> {
    let Some(sandbox) = profile.as_sandbox() else {
        return Err(UsageError(NOT_A_SANDBOX.to_string()).into());
    };
    match reset {
        false => describe(profile, sandbox, os, out),
        true => remove(profile, sandbox, os, tools, out),
    }
}

/// Print where `sandbox` keeps everything.
fn describe(
    profile: &Profile,
    sandbox: &Sandbox,
    os: &str,
    out: &mut dyn Write,
) -> anyhow::Result<()> {
    let name = sandbox.name();
    let shown = |path: Option<std::path::PathBuf>| path.map(|path| path.display().to_string());
    let leviath = sandbox.leviath_home(os);
    let lev_home = match leviath.linked() {
        true => format!(
            "LEVIATH_HOME={} (a short link to {})",
            leviath.home.display(),
            leviath.dir.display()
        ),
        false => format!("LEVIATH_HOME={}", leviath.home.display()),
    };
    let env_keys = match sandbox.allows_env() {
        true => "used (--profile-env)",
        false => "ignored",
    };
    let lines = [
        format!("Sandbox profile \"{name}\""),
        format!("  root:      {}", sandbox.root().display()),
        format!(
            "  settings:  {}",
            shown(profile.settings_path()).unwrap_or_default()
        ),
        format!(
            "  recents:   {}",
            shown(profile.recents_path()).unwrap_or_default()
        ),
        format!(
            "  storage:   {}",
            shown(profile.storage_file()).unwrap_or_default()
        ),
        format!(
            "  logs:      {}",
            shown(profile.log_dir()).unwrap_or_default()
        ),
        format!("  leviath:   {lev_home}"),
        format!("  projects:  {}", profile.projects_folder().display()),
        format!(
            "  keychain:  {} (provider/meta)",
            KeyScope::for_profile(profile).own_service()
        ),
        format!("  env keys:  {env_keys}"),
        format!(
            "Reset it with `polywright --profile {name} profile --reset` (or `cargo xtask sandbox \
             --name {name} --reset`)."
        ),
    ];
    writeln!(out, "{}", lines.join("\n")).context("could not write the profile")
}

/// Stop `sandbox`'s daemon, delete its keychain item and remove its folders,
/// saying what each step did, and what it removes before removing it. A step
/// that fails stops the reset, so nothing is removed from under a daemon
/// that still runs.
fn remove(
    profile: &Profile,
    sandbox: &Sandbox,
    os: &str,
    tools: &dyn SandboxTools,
    out: &mut dyn Write,
) -> anyhow::Result<()> {
    let mut lines = vec![format!("Resetting sandbox profile \"{}\"", sandbox.name())];
    let stopped = stop_and_forget(profile, sandbox, os, tools, &mut lines);
    writeln!(out, "{}", lines.join("\n")).context("could not write the reset")?;
    stopped?;
    sandbox
        .remove(os)
        .with_context(|| format!("could not remove {}", sandbox.root().display()))?;
    writeln!(out, "Done. The next run starts like a first install.")
        .context("could not write the reset")
}

/// Stop `sandbox`'s daemon and delete its keychain item, then list what is
/// left to remove, each as a line in `lines`.
fn stop_and_forget(
    profile: &Profile,
    sandbox: &Sandbox,
    os: &str,
    tools: &dyn SandboxTools,
    lines: &mut Vec<String>,
) -> anyhow::Result<()> {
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
    } else {
        lines.push("- it has no Leviath home, so no daemon to stop".to_string());
    }
    let service = KeyScope::for_profile(profile).own_service().to_string();
    let deleted = tools.forget_key(profile).map_err(|error| {
        anyhow::anyhow!("could not delete the sandbox's key, so its folders were kept: {error}")
    })?;
    lines.push(match deleted {
        true => format!("- deleted its key in the OS credential store ({service})"),
        false => format!("- it had no key in the OS credential store ({service})"),
    });
    let existing = sandbox.existing(os);
    if existing.is_empty() {
        lines.push("- nothing of it is on disk".to_string());
    }
    lines.extend(
        existing
            .iter()
            .map(|path| format!("- removing {}", path.display())),
    );
    Ok(())
}

#[cfg(test)]
#[path = "profile_tests.rs"]
mod tests;
