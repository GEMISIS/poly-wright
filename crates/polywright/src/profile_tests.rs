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

fn sandbox(base: &Path) -> Profile {
    Profile::sandbox(dirs_in(base)).unwrap()
}

#[test]
fn the_flag_or_the_environment_asks_for_the_sandbox() {
    let base = Path::new("/os");
    let flagged = resolve(true, &Vars(Vec::new()), dirs_in(base)).unwrap();
    assert_eq!(flagged, sandbox(base));
    for yes in ["1", "true", "TRUE", " yes ", "On"] {
        let env = Vars(vec![(SANDBOX_ENV, yes)]);
        let from_env = resolve(false, &env, dirs_in(base)).unwrap();
        assert_eq!(from_env, sandbox(base), "{yes:?}");
    }
}

#[test]
fn without_either_it_is_the_real_installation() {
    let base = Path::new("/os");
    let real = Profile::real(dirs_in(base));
    assert_eq!(
        resolve(false, &Vars(Vec::new()), dirs_in(base)).unwrap(),
        real
    );
    for no in ["", "0", "false", "off", "sandbox"] {
        let env = Vars(vec![(SANDBOX_ENV, no)]);
        assert_eq!(resolve(false, &env, dirs_in(base)).unwrap(), real, "{no:?}");
    }
}

#[test]
fn the_sandbox_needs_a_data_folder() {
    let error = resolve(true, &Vars(Vec::new()), BaseDirs::default()).unwrap_err();
    assert_eq!(
        error.to_string(),
        "this system has no data folder to keep the sandbox in"
    );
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
fn the_sandbox_runs_lev_in_its_own_home_without_the_environment_s_secrets() {
    let base = Path::new("/os");
    let env = Vars(vec![
        ("META_AI_API_KEY", "x"),
        ("HF_TOKEN", "y"),
        ("PATH", "/bin"),
    ]);
    let isolation = leviath_isolation(&sandbox(base), "linux", &env).unwrap();
    assert_eq!(
        isolation.home,
        base.join("data/dev.polywright.app/profiles/sandbox/leviath")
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
        base.join("data/dev.polywright.app/profiles/sandbox/sidecars")
    );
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

fn reset_text(profile: &Profile, tools: &Tools) -> (anyhow::Result<()>, String) {
    let mut out = Vec::new();
    let result = reset(profile, "windows", tools, &mut out);
    (result, String::from_utf8(out).unwrap())
}

#[test]
fn resetting_stops_the_daemon_forgets_the_key_and_removes_the_folders() {
    let temp = tempfile::tempdir().unwrap();
    let profile = sandbox(temp.path());
    let root = profile.as_sandbox().unwrap().root().to_path_buf();
    profile.as_sandbox().unwrap().prepare("windows").unwrap();
    let tools = Tools {
        deleted: true,
        ..Tools::default()
    };
    let (result, text) = reset_text(&profile, &tools);
    result.unwrap();
    assert_eq!(*tools.calls.borrow(), ["stop", "forget"]);
    assert!(!root.exists());
    let expected = [
        "Resetting the sandbox:".to_string(),
        format!(
            "- stopped its Leviath daemon (LEVIATH_HOME={}): daemon stopped",
            root.join("leviath").display()
        ),
        "- deleted its key in the OS credential store (dev.polywright.app.profile.sandbox)"
            .to_string(),
        format!("- removing {}", root.display()),
        "Done. The next --sandbox run starts like a first install.".to_string(),
    ];
    assert_eq!(text, format!("{}\n", expected.join("\n")));
}

#[test]
fn resetting_a_clean_machine_says_there_was_nothing_to_remove() {
    let temp = tempfile::tempdir().unwrap();
    let profile = sandbox(temp.path());
    let tools = Tools::default();
    for _ in 0..2 {
        let (result, text) = reset_text(&profile, &tools);
        result.unwrap();
        assert_eq!(text, format!("{NOTHING_TO_REMOVE}\n"));
    }
    // No Leviath home, so no daemon to stop; the key is still looked for.
    assert_eq!(*tools.calls.borrow(), ["forget", "forget"]);
}

#[test]
fn resetting_twice_removes_it_once() {
    let temp = tempfile::tempdir().unwrap();
    let profile = sandbox(temp.path());
    profile.as_sandbox().unwrap().prepare("windows").unwrap();
    let tools = Tools::default();
    let (first, text) = reset_text(&profile, &tools);
    first.unwrap();
    assert!(text.contains("- removing "), "{text}");
    assert!(
        !text.contains("deleted its key"),
        "no key was there: {text}"
    );
    let (second, text) = reset_text(&profile, &tools);
    second.unwrap();
    assert_eq!(text, format!("{NOTHING_TO_REMOVE}\n"));
}

#[test]
fn a_key_alone_is_still_something_to_remove() {
    let temp = tempfile::tempdir().unwrap();
    let tools = Tools {
        deleted: true,
        ..Tools::default()
    };
    let (result, text) = reset_text(&sandbox(temp.path()), &tools);
    result.unwrap();
    assert_eq!(
        text,
        "Resetting the sandbox:\n\
         - deleted its key in the OS credential store (dev.polywright.app.profile.sandbox)\n\
         Done. The next --sandbox run starts like a first install.\n"
    );
}

#[test]
fn a_daemon_that_will_not_stop_keeps_everything() {
    let temp = tempfile::tempdir().unwrap();
    let profile = sandbox(temp.path());
    let sandbox = profile.as_sandbox().unwrap();
    sandbox.prepare("windows").unwrap();
    let tools = Tools {
        daemon: Some("lev is stuck".to_string()),
        ..Tools::default()
    };
    let (result, text) = reset_text(&profile, &tools);
    assert_eq!(
        result.unwrap_err().to_string(),
        "could not stop the sandbox's Leviath daemon, so nothing was removed: lev is stuck"
    );
    assert_eq!(text, "", "it did not claim there was nothing to remove");
    assert!(sandbox.root().exists());
    assert_eq!(*tools.calls.borrow(), ["stop"]);
}

#[test]
fn a_key_that_cannot_be_deleted_keeps_the_folders() {
    let temp = tempfile::tempdir().unwrap();
    let profile = sandbox(temp.path());
    let sandbox = profile.as_sandbox().unwrap();
    sandbox.prepare("windows").unwrap();
    let tools = Tools {
        key: Some("locked".to_string()),
        ..Tools::default()
    };
    let (result, _) = reset_text(&profile, &tools);
    assert_eq!(
        result.unwrap_err().to_string(),
        "could not delete the sandbox's key, so its folders were kept: locked"
    );
    assert!(sandbox.root().exists());
}

#[test]
fn a_root_that_cannot_be_removed_is_reported() {
    let temp = tempfile::tempdir().unwrap();
    let profile = sandbox(temp.path());
    let sandbox = profile.as_sandbox().unwrap();
    std::fs::create_dir_all(sandbox.root().parent().unwrap()).unwrap();
    std::fs::write(sandbox.root(), b"not a folder").unwrap();
    let (result, _) = reset_text(&profile, &Tools::default());
    assert!(
        format!("{:#}", result.unwrap_err()).starts_with("could not remove "),
        "removing a file as a folder fails"
    );
}

#[test]
fn a_reset_to_a_closed_stdout_fails_before_removing_anything() {
    let temp = tempfile::tempdir().unwrap();
    let profile = sandbox(temp.path());
    let sandbox = profile.as_sandbox().unwrap();
    sandbox.prepare("windows").unwrap();
    let error = reset(&profile, "linux", &Tools::default(), &mut ClosedPipe).unwrap_err();
    assert_eq!(
        format!("{error:#}"),
        "could not write the reset: broken pipe"
    );
    assert!(sandbox.root().exists());
}

#[test]
fn a_reset_that_cannot_say_there_was_nothing_fails() {
    let temp = tempfile::tempdir().unwrap();
    let profile = sandbox(temp.path());
    let error = reset(&profile, "linux", &Tools::default(), &mut ClosedPipe).unwrap_err();
    assert_eq!(
        format!("{error:#}"),
        "could not write the reset: broken pipe"
    );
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
    let profile = sandbox(temp.path());
    profile.as_sandbox().unwrap().prepare("windows").unwrap();
    let error = reset(&profile, "linux", &Tools::default(), &mut RefusesDone).unwrap_err();
    assert_eq!(
        format!("{error:#}"),
        "could not write the reset: broken pipe"
    );
    assert!(!profile.as_sandbox().unwrap().root().exists());
    assert!(io::Write::flush(&mut RefusesDone).is_ok());
}

#[test]
#[should_panic(expected = "`sandbox reset` runs in the sandbox")]
fn the_real_installation_is_never_reset() {
    let _ = reset_text(&Profile::real(BaseDirs::default()), &Tools::default());
}
