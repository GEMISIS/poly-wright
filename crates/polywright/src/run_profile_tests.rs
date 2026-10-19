//! The sandbox on the command line: which profile a command runs in, what
//! it makes on disk, where its window logs, and `sandbox reset`.

use polywright_core::profile::BaseDirs;

use super::*;

/// Seams whose data folder is inside `temp`.
fn in_temp(temp: &Path) -> Seams {
    Seams {
        dirs: BaseDirs {
            home: Some(temp.join("home")),
            data: Some(temp.join("data")),
            ..BaseDirs::default()
        },
        ..Seams::default()
    }
}

fn root(temp: &Path) -> PathBuf {
    temp.join("data/dev.polywright.app/profiles/sandbox")
}

/// The environment with `POLYWRIGHT_SANDBOX` set to `value`.
fn sandbox_env(value: &str) -> FakeEnv {
    FakeEnv {
        sandbox: Some(value.to_string()),
        ..FakeEnv::default()
    }
}

#[test]
fn without_the_flag_everything_is_the_real_installation() {
    let outcome = run(&["--foreground"]);
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert_eq!(
        outcome.launches[0].profile,
        Profile::real(BaseDirs::default())
    );
}

#[test]
fn the_sandbox_makes_its_folders_and_the_window_runs_in_it() {
    let temp = tempfile::tempdir().unwrap();
    let outcome = run_seams(
        &["--sandbox", "--foreground"],
        &FakeEnv::default(),
        &in_temp(temp.path()),
        &mut io::sink(),
    );
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    let profile = &outcome.launches[0].profile;
    assert_eq!(profile.label(), Some("Sandbox"));
    assert!(!profile.uses_env_keys());
    for dir in ["config", "storage", "logs", "leviath", "Projects"] {
        assert!(root(temp.path()).join(dir).is_dir(), "{dir}");
    }
}

#[test]
fn the_flag_is_global() {
    let temp = tempfile::tempdir().unwrap();
    let project = TempProject::named("demo");
    let outcome = run_seams(
        &["open", path_arg(project.path()), "--wait", "--sandbox"],
        &FakeEnv::default(),
        &in_temp(temp.path()),
        &mut io::sink(),
    );
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert_eq!(outcome.launches[0].profile.label(), Some("Sandbox"));
    assert_eq!(
        outcome.recents.len(),
        1,
        "recorded in the sandbox's recents"
    );
}

#[test]
fn the_environment_asks_for_the_sandbox_when_the_flag_does_not() {
    let temp = tempfile::tempdir().unwrap();
    for (value, expected) in [
        ("1", Some("Sandbox")),
        ("true", Some("Sandbox")),
        ("0", None),
    ] {
        let outcome = run_seams(
            &["--wait"],
            &sandbox_env(value),
            &in_temp(temp.path()),
            &mut io::sink(),
        );
        assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
        assert_eq!(outcome.launches[0].profile.label(), expected, "{value:?}");
    }
}

#[test]
fn a_sandbox_needs_a_data_folder_it_can_write() {
    let outcome = run(&["--sandbox", "--wait"]);
    assert_eq!(outcome.code, EXIT_FAILURE);
    assert_eq!(
        outcome.err,
        "error: this system has no data folder to keep the sandbox in\n"
    );
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(temp.path().join("data"), b"a file").unwrap();
    let outcome = run_seams(
        &["--sandbox", "--wait"],
        &FakeEnv::default(),
        &in_temp(temp.path()),
        &mut io::sink(),
    );
    assert_eq!(outcome.code, EXIT_FAILURE);
    assert!(
        outcome
            .err
            .starts_with("error: could not make the sandbox's folders in "),
        "{}",
        outcome.err
    );
    assert!(outcome.launches.is_empty());
}

#[test]
fn the_sandbox_s_window_logs_in_the_sandbox() {
    let temp = tempfile::tempdir().unwrap();
    let outcome = run_seams(
        &["--detached", "--sandbox"],
        &FakeEnv::default(),
        &in_temp(temp.path()),
        &mut io::sink(),
    );
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert_eq!(
        outcome.targets,
        [LogTarget::File(
            root(temp.path()).join("logs/polywright.log")
        )]
    );
}

#[test]
fn the_window_s_own_process_gets_the_flag_too() {
    let temp = tempfile::tempdir().unwrap();
    let outcome = run_seams(
        &["--sandbox"],
        &FakeEnv::default(),
        &in_temp(temp.path()),
        &mut io::sink(),
    );
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert_eq!(
        outcome.detached,
        [vec![OsString::from("--detached"), "--sandbox".into()]]
    );
}

#[test]
fn a_headless_service_runs_in_the_sandbox() {
    let temp = tempfile::tempdir().unwrap();
    let project = TempProject::named("demo");
    let seams = Seams {
        service: reporting(),
        ..in_temp(temp.path())
    };
    let outcome = run_seams(
        &["--sandbox", "setup", path_arg(project.path()), "--json"],
        &FakeEnv::default(),
        &seams,
        &mut io::sink(),
    );
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert_eq!(outcome.profiles[0].label(), Some("Sandbox"));
}

#[test]
fn reset_removes_the_sandbox_with_or_without_the_flag() {
    let temp = tempfile::tempdir().unwrap();
    let seams = in_temp(temp.path());
    for flag in [None, Some("--sandbox")] {
        let made = run_seams(
            &["--sandbox", "--wait"],
            &FakeEnv::default(),
            &seams,
            &mut io::sink(),
        );
        assert_eq!(made.code, EXIT_OK, "{}", made.err);
        assert!(root(temp.path()).is_dir());
        let args: Vec<&str> = flag.into_iter().chain(["sandbox", "reset"]).collect();
        let outcome = run_seams(&args, &FakeEnv::default(), &seams, &mut io::sink());
        assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
        assert_eq!(outcome.tools, ["stop Sandbox", "forget Sandbox"]);
        assert!(!root(temp.path()).exists());
        assert!(outcome.out.contains("- removing "), "{}", outcome.out);
        assert!(
            outcome.out.ends_with("starts like a first install.\n"),
            "{}",
            outcome.out
        );
    }
}

#[test]
fn reset_makes_nothing_and_a_clean_machine_has_nothing_to_remove() {
    let temp = tempfile::tempdir().unwrap();
    for _ in 0..2 {
        let outcome = run_seams(
            &["sandbox", "reset"],
            &FakeEnv::default(),
            &in_temp(temp.path()),
            &mut io::sink(),
        );
        assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
        assert_eq!(
            outcome.out,
            format!("{}\n", crate::profile::NOTHING_TO_REMOVE)
        );
        assert_eq!(outcome.tools, ["forget Sandbox"]);
        assert!(!root(temp.path()).exists(), "a reset makes nothing");
    }
}

#[test]
fn reset_needs_a_data_folder() {
    let outcome = run(&["sandbox", "reset"]);
    assert_eq!(outcome.code, EXIT_FAILURE);
    assert_eq!(
        outcome.err,
        "error: this system has no data folder to keep the sandbox in\n"
    );
    assert!(outcome.tools.is_empty());
}

#[test]
fn the_sandbox_command_needs_something_to_do() {
    let outcome = run(&["sandbox"]);
    assert_eq!(outcome.code, EXIT_USAGE);
    assert!(outcome.err.contains("reset"), "{}", outcome.err);
}

#[test]
fn the_removed_profile_options_are_refused() {
    for gone in [
        &["--profile", "try"][..],
        &["--profile=try"],
        &["--profile-env"],
        &["profile", "--reset"],
    ] {
        let outcome = run(gone);
        assert_eq!(outcome.code, EXIT_USAGE, "{gone:?}");
    }
    // POLYWRIGHT_PROFILE is no longer read.
    let env = FakeEnv::default();
    assert_eq!(run_in(&["--wait"], &env).launches[0].profile.label(), None);
}

#[test]
fn a_release_build_hides_the_sandbox_but_takes_it() {
    let release = Seams {
        dev_build: false,
        ..Seams::default()
    };
    let help = run_seams(&["--help"], &FakeEnv::default(), &release, &mut io::sink());
    assert!(!help.out.contains("--sandbox"), "{}", help.out);
    assert!(!help.out.contains("  sandbox"), "{}", help.out);
    let dev = run(&["--help"]);
    assert!(dev.out.contains("--sandbox"), "{}", dev.out);
    assert!(dev.out.contains("  sandbox"), "{}", dev.out);

    let temp = tempfile::tempdir().unwrap();
    let seams = Seams {
        dev_build: false,
        ..in_temp(temp.path())
    };
    let outcome = run_seams(
        &["--sandbox", "--wait"],
        &FakeEnv::default(),
        &seams,
        &mut io::sink(),
    );
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert_eq!(outcome.launches[0].profile.label(), Some("Sandbox"));
    let reset = run_seams(
        &["sandbox", "reset"],
        &FakeEnv::default(),
        &seams,
        &mut io::sink(),
    );
    assert_eq!(reset.code, EXIT_OK, "{}", reset.err);
    assert!(!root(temp.path()).exists());
}
