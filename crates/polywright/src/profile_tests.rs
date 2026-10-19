use std::cell::RefCell;
use std::io;
use std::path::{Path, PathBuf};

use super::*;
use crate::fakes::ClosedPipe;

/// An environment with these variables.
struct Vars(Vec<(&'static str, &'static str)>);

impl Env for Vars {
    fn current_dir(&self) -> io::Result<PathBuf> {
        Err(io::Error::other("not used"))
    }

    fn var(&self, key: &str) -> Option<String> {
        self.0
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| (*value).to_string())
    }

    fn names(&self) -> Vec<String> {
        self.0.iter().map(|(name, _)| (*name).to_string()).collect()
    }
}

fn dirs_in(base: &Path) -> BaseDirs {
    BaseDirs {
        home: Some(base.join("home")),
        data: Some(base.join("data")),
        cache: Some(base.join("cache")),
        ..BaseDirs::default()
    }
}

fn name(text: &str) -> ProfileName {
    ProfileName::parse(text).unwrap()
}

fn sandbox(base: &Path, allow_env: bool) -> Profile {
    Profile::sandbox(name("try"), allow_env, dirs_in(base)).unwrap()
}

fn usage(result: anyhow::Result<Profile>) -> String {
    result
        .unwrap_err()
        .downcast::<UsageError>()
        .expect("a usage error")
        .0
}

#[test]
fn the_flag_wins_then_the_environment_then_the_real_installation() {
    let base = Path::new("/os");
    let env = Vars(vec![(PROFILE_ENV, "from-env")]);
    let flag = resolve(Some(name("flag")), false, &env, dirs_in(base)).unwrap();
    assert_eq!(flag.name(), Some("flag"));
    let from_env = resolve(None, true, &env, dirs_in(base)).unwrap();
    assert_eq!(from_env.name(), Some("from-env"));
    assert!(from_env.uses_env_keys());
    let real = resolve(None, false, &Vars(Vec::new()), dirs_in(base)).unwrap();
    assert_eq!(real, Profile::real(dirs_in(base)));
}

#[test]
fn bad_names_and_a_lone_profile_env_are_usage_errors() {
    let env = Vars(vec![(PROFILE_ENV, "No")]);
    assert_eq!(
        usage(resolve(None, false, &env, BaseDirs::default())),
        "POLYWRIGHT_PROFILE: a profile name has only lowercase letters, digits and dashes, not 'N'"
    );
    assert_eq!(
        usage(resolve(None, true, &Vars(Vec::new()), BaseDirs::default())),
        ENV_WITHOUT_PROFILE
    );
    let no_data = resolve(
        Some(name("try")),
        false,
        &Vars(Vec::new()),
        BaseDirs::default(),
    );
    assert!(no_data.unwrap_err().downcast_ref::<UsageError>().is_none());
}

#[test]
fn keys_and_tokens_are_secrets() {
    for secret in [
        "META_AI_API_KEY",
        "POLYWRIGHT_META_AI_API_KEY",
        "GITHUB_TOKEN",
    ] {
        assert!(is_secret_name(secret), "{secret}");
    }
    for plain in ["PATH", "HOME", "LEVIATH_HOME", "TOKENS"] {
        assert!(!is_secret_name(plain), "{plain}");
    }
}

#[test]
fn a_sandbox_runs_lev_in_its_own_home_without_the_environment_s_secrets() {
    let base = Path::new("/os");
    let env = Vars(vec![
        ("META_AI_API_KEY", "x"),
        ("HF_TOKEN", "y"),
        ("PATH", "/bin"),
    ]);
    let isolation = leviath_isolation(&sandbox(base, false), "linux", &env).unwrap();
    assert_eq!(
        isolation.home,
        base.join("data/dev.polywright.app/profiles/try/leviath")
    );
    assert_eq!(
        isolation.remove,
        vec![
            OsString::from("META_AI_API_KEY"),
            OsString::from("HF_TOKEN")
        ]
    );
    assert_eq!(
        isolation.sidecars,
        base.join("data/dev.polywright.app/profiles/try/sidecars")
    );
    let allowed = leviath_isolation(&sandbox(base, true), "linux", &env).unwrap();
    assert!(allowed.remove.is_empty());
    assert_eq!(
        leviath_isolation(&Profile::real(dirs_in(base)), "linux", &env),
        None
    );
}

/// Scripted answers for the sandbox's daemon and keychain item.
#[derive(Default)]
struct Tools {
    daemon: Option<String>,
    key: Option<String>,
    deleted: bool,
    calls: RefCell<Vec<&'static str>>,
}

impl SandboxTools for Tools {
    fn stop_daemon(&self, _profile: &Profile) -> Result<String, String> {
        self.calls.borrow_mut().push("stop");
        self.daemon
            .clone()
            .map_or(Ok("daemon stopped".to_string()), Err)
    }

    fn forget_key(&self, _profile: &Profile) -> Result<bool, String> {
        self.calls.borrow_mut().push("forget");
        self.key.clone().map_or(Ok(self.deleted), Err)
    }
}

fn run_text(profile: &Profile, reset: bool, tools: &Tools) -> (anyhow::Result<()>, String) {
    let mut out = Vec::new();
    let result = run(profile, reset, "windows", tools, &mut out);
    (result, String::from_utf8(out).unwrap())
}

#[test]
fn showing_a_sandbox_says_where_everything_is() {
    let base = Path::new("/os");
    let (result, text) = run_text(&sandbox(base, false), false, &Tools::default());
    result.unwrap();
    let root = base.join("data/dev.polywright.app/profiles/try");
    let expected = [
        "Sandbox profile \"try\"".to_string(),
        format!("  root:      {}", root.display()),
        format!(
            "  settings:  {}",
            root.join("config/settings.toml").display()
        ),
        format!(
            "  recents:   {}",
            root.join("config/recents.toml").display()
        ),
        format!("  storage:   {}", root.join("storage/app.ron").display()),
        format!("  logs:      {}", root.join("logs").display()),
        format!(
            "  leviath:   LEVIATH_HOME={}",
            root.join("leviath").display()
        ),
        format!("  projects:  {}", root.join("Projects").display()),
        "  keychain:  dev.polywright.app.profile.try (provider/meta)".to_string(),
        "  env keys:  ignored".to_string(),
        "Reset it with `polywright --profile try profile --reset` (or `cargo xtask sandbox \
         --name try --reset`)."
            .to_string(),
    ];
    assert_eq!(text, format!("{}\n", expected.join("\n")));
}

#[test]
fn showing_says_when_lev_goes_through_a_link_and_env_keys_are_used() {
    let base = PathBuf::from(format!("/{}", "u".repeat(80)));
    let mut out = Vec::new();
    run(
        &sandbox(&base, true),
        false,
        "macos",
        &Tools::default(),
        &mut out,
    )
    .unwrap();
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("(a short link to "), "{text}");
    assert!(text.contains("  env keys:  used (--profile-env)"), "{text}");
}

#[test]
fn showing_to_a_closed_stdout_fails() {
    let profile = sandbox(Path::new("/os"), false);
    let error = run(&profile, false, "linux", &Tools::default(), &mut ClosedPipe).unwrap_err();
    assert_eq!(
        format!("{error:#}"),
        "could not write the profile: broken pipe"
    );
}

#[test]
fn neither_showing_nor_resetting_touches_the_real_installation() {
    let tools = Tools::default();
    for reset in [false, true] {
        let (result, text) = run_text(&Profile::real(BaseDirs::default()), reset, &tools);
        let error = result.unwrap_err().downcast::<UsageError>().unwrap();
        assert_eq!(error.0, NOT_A_SANDBOX);
        assert_eq!(text, "");
    }
    assert!(tools.calls.borrow().is_empty());
}

#[test]
fn resetting_stops_the_daemon_forgets_the_key_and_removes_the_folders() {
    let temp = tempfile::tempdir().unwrap();
    let profile = sandbox(temp.path(), false);
    let root = profile.as_sandbox().unwrap().root().to_path_buf();
    profile.as_sandbox().unwrap().prepare("windows").unwrap();
    let tools = Tools {
        deleted: true,
        ..Tools::default()
    };
    let (result, text) = run_text(&profile, true, &tools);
    result.unwrap();
    assert_eq!(*tools.calls.borrow(), ["stop", "forget"]);
    assert!(!root.exists());
    let expected = [
        "Resetting sandbox profile \"try\"".to_string(),
        format!(
            "- stopped its Leviath daemon (LEVIATH_HOME={}): daemon stopped",
            root.join("leviath").display()
        ),
        "- deleted its key in the OS credential store (dev.polywright.app.profile.try)".to_string(),
        format!("- removing {}", root.display()),
        "Done. The next run starts like a first install.".to_string(),
    ];
    assert_eq!(text, format!("{}\n", expected.join("\n")));
}

#[test]
fn resetting_what_is_not_there_stops_no_daemon() {
    let temp = tempfile::tempdir().unwrap();
    let profile = sandbox(temp.path(), false);
    let tools = Tools::default();
    let (result, text) = run_text(&profile, true, &tools);
    result.unwrap();
    assert_eq!(*tools.calls.borrow(), ["forget"]);
    assert!(
        text.contains("- it has no Leviath home, so no daemon to stop\n"),
        "{text}"
    );
    assert!(
        text.contains(
            "- it had no key in the OS credential store (dev.polywright.app.profile.try)\n"
        ),
        "{text}"
    );
    assert!(text.contains("- nothing of it is on disk\n"), "{text}");
}

#[test]
fn a_daemon_that_will_not_stop_keeps_everything() {
    let temp = tempfile::tempdir().unwrap();
    let profile = sandbox(temp.path(), false);
    let sandbox = profile.as_sandbox().unwrap();
    sandbox.prepare("windows").unwrap();
    let tools = Tools {
        daemon: Some("lev is stuck".to_string()),
        ..Tools::default()
    };
    let (result, text) = run_text(&profile, true, &tools);
    assert_eq!(
        result.unwrap_err().to_string(),
        "could not stop the sandbox's Leviath daemon, so nothing was removed: lev is stuck"
    );
    assert_eq!(text, "Resetting sandbox profile \"try\"\n");
    assert!(sandbox.root().exists());
    assert_eq!(*tools.calls.borrow(), ["stop"]);
}

#[test]
fn a_key_that_cannot_be_deleted_keeps_the_folders() {
    let temp = tempfile::tempdir().unwrap();
    let profile = sandbox(temp.path(), false);
    let sandbox = profile.as_sandbox().unwrap();
    sandbox.prepare("windows").unwrap();
    let tools = Tools {
        key: Some("locked".to_string()),
        ..Tools::default()
    };
    let (result, _) = run_text(&profile, true, &tools);
    assert_eq!(
        result.unwrap_err().to_string(),
        "could not delete the sandbox's key, so its folders were kept: locked"
    );
    assert!(sandbox.root().exists());
}

#[cfg(unix)]
#[test]
fn a_root_that_cannot_be_removed_is_reported() {
    let temp = tempfile::tempdir().unwrap();
    let profile = sandbox(temp.path(), false);
    let sandbox = profile.as_sandbox().unwrap();
    std::fs::create_dir_all(sandbox.root().parent().unwrap()).unwrap();
    std::fs::write(sandbox.root(), b"not a folder").unwrap();
    let (result, _) = run_text(&profile, true, &Tools::default());
    assert!(
        format!("{:#}", result.unwrap_err()).starts_with("could not remove "),
        "removing a file as a folder fails"
    );
}

#[test]
fn a_reset_to_a_closed_stdout_fails_before_removing_anything() {
    let temp = tempfile::tempdir().unwrap();
    let profile = sandbox(temp.path(), false);
    let sandbox = profile.as_sandbox().unwrap();
    sandbox.prepare("windows").unwrap();
    let error = run(&profile, true, "linux", &Tools::default(), &mut ClosedPipe).unwrap_err();
    assert_eq!(
        format!("{error:#}"),
        "could not write the reset: broken pipe"
    );
    assert!(sandbox.root().exists());
}

/// Refuses the closing line, and takes everything else.
struct RefusesDone;

impl io::Write for RefusesDone {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match buf.starts_with(b"Done") {
            true => Err(io::Error::new(io::ErrorKind::BrokenPipe, "broken pipe")),
            false => Ok(buf.len()),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_reset_whose_last_line_cannot_be_written_fails_after_removing() {
    let temp = tempfile::tempdir().unwrap();
    let profile = sandbox(temp.path(), false);
    let error = run(&profile, true, "linux", &Tools::default(), &mut RefusesDone).unwrap_err();
    assert_eq!(
        format!("{error:#}"),
        "could not write the reset: broken pipe"
    );
    assert!(io::Write::flush(&mut RefusesDone).is_ok());
}
