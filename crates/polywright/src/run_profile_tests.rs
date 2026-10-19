//! Sandbox profiles on the command line: which profile a command runs in,
//! what it makes on disk, where its window logs, and the `profile` command.

use polywright_core::profile::{BaseDirs, PROFILE_ENV};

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

fn root(temp: &Path, name: &str) -> PathBuf {
    temp.join("data/dev.polywright.app/profiles").join(name)
}

#[test]
fn without_a_profile_everything_is_the_real_installation() {
    let outcome = run(&["--foreground"]);
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert_eq!(
        outcome.launches[0].profile,
        Profile::real(BaseDirs::default())
    );
}

#[test]
fn a_profile_makes_its_folders_and_the_window_runs_in_it() {
    let temp = tempfile::tempdir().unwrap();
    let seams = in_temp(temp.path());
    let outcome = run_seams(
        &["--profile", "try", "--foreground"],
        &FakeEnv::default(),
        &seams,
        &mut io::sink(),
    );
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    let profile = &outcome.launches[0].profile;
    assert_eq!(profile.name(), Some("try"));
    assert!(!profile.uses_env_keys());
    for dir in ["config", "storage", "logs", "leviath", "Projects"] {
        assert!(root(temp.path(), "try").join(dir).is_dir(), "{dir}");
    }
}

#[test]
fn the_profile_flag_is_global_and_beats_the_environment() {
    let temp = tempfile::tempdir().unwrap();
    let project = TempProject::named("demo");
    let env = FakeEnv {
        profile: Some("from-env".to_string()),
        ..FakeEnv::default()
    };
    let outcome = run_seams(
        &[
            "open",
            path_arg(project.path()),
            "--wait",
            "--profile=flag",
            "--profile-env",
        ],
        &env,
        &in_temp(temp.path()),
        &mut io::sink(),
    );
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    let profile = &outcome.launches[0].profile;
    assert_eq!(profile.name(), Some("flag"));
    assert!(profile.uses_env_keys());
    assert_eq!(
        outcome.recents.len(),
        1,
        "recorded in the profile's recents"
    );
}

#[test]
fn the_environment_names_a_profile_when_the_flag_does_not() {
    let temp = tempfile::tempdir().unwrap();
    for (value, expected) in [(" from-env ", Some("from-env")), ("  ", None)] {
        let env = FakeEnv {
            profile: Some(value.to_string()),
            ..FakeEnv::default()
        };
        let outcome = run_seams(&["--wait"], &env, &in_temp(temp.path()), &mut io::sink());
        assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
        assert_eq!(outcome.launches[0].profile.name(), expected, "{value:?}");
    }
}

#[test]
fn a_bad_profile_name_is_a_usage_error_from_either_place() {
    let outcome = run(&["--profile", "Bad_Name"]);
    assert_eq!(outcome.code, EXIT_USAGE);
    assert!(outcome.err.contains("lowercase letters"), "{}", outcome.err);
    let env = FakeEnv {
        profile: Some("Bad".to_string()),
        ..FakeEnv::default()
    };
    let outcome = run_in(&["--wait"], &env);
    assert_eq!(outcome.code, EXIT_USAGE);
    assert_eq!(
        outcome.err,
        "error: POLYWRIGHT_PROFILE: a profile name has only lowercase letters, digits and \
         dashes, not 'B'\n"
    );
    assert!(outcome.launches.is_empty());
    assert_eq!(PROFILE_ENV, "POLYWRIGHT_PROFILE");
}

#[test]
fn profile_env_needs_a_profile() {
    let outcome = run(&["--profile-env", "--wait"]);
    assert_eq!(outcome.code, EXIT_USAGE);
    assert_eq!(
        outcome.err,
        format!("error: {}\n", crate::profile::ENV_WITHOUT_PROFILE)
    );
}

#[test]
fn a_profile_needs_a_data_folder_it_can_write() {
    let outcome = run(&["--profile", "try", "--wait"]);
    assert_eq!(outcome.code, EXIT_FAILURE);
    assert_eq!(
        outcome.err,
        "error: this system has no data folder to keep the sandbox profile in\n"
    );
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(temp.path().join("data"), b"a file").unwrap();
    let outcome = run_seams(
        &["--profile", "try", "--wait"],
        &FakeEnv::default(),
        &in_temp(temp.path()),
        &mut io::sink(),
    );
    assert_eq!(outcome.code, EXIT_FAILURE);
    assert!(
        outcome
            .err
            .starts_with("error: could not make the sandbox profile's folders in "),
        "{}",
        outcome.err
    );
    assert!(outcome.launches.is_empty());
}

#[test]
fn a_profile_s_window_logs_in_the_profile() {
    let temp = tempfile::tempdir().unwrap();
    let outcome = run_seams(
        &["--detached", "--profile", "try"],
        &FakeEnv::default(),
        &in_temp(temp.path()),
        &mut io::sink(),
    );
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert_eq!(
        outcome.targets,
        [LogTarget::File(
            root(temp.path(), "try").join("logs/polywright.log")
        )]
    );
}

#[test]
fn the_window_s_own_process_gets_the_profile_too() {
    let temp = tempfile::tempdir().unwrap();
    let outcome = run_seams(
        &["--profile", "try"],
        &FakeEnv::default(),
        &in_temp(temp.path()),
        &mut io::sink(),
    );
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert_eq!(
        outcome.detached,
        [vec![
            OsString::from("--detached"),
            "--profile".into(),
            "try".into()
        ]]
    );
}

#[test]
fn a_headless_service_runs_in_the_profile() {
    let temp = tempfile::tempdir().unwrap();
    let project = TempProject::named("demo");
    let seams = Seams {
        service: reporting(),
        ..in_temp(temp.path())
    };
    let outcome = run_seams(
        &[
            "--profile",
            "try",
            "setup",
            path_arg(project.path()),
            "--json",
        ],
        &FakeEnv::default(),
        &seams,
        &mut io::sink(),
    );
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert_eq!(outcome.profiles[0].name(), Some("try"));
}

#[test]
fn the_profile_command_shows_a_sandbox_without_making_it() {
    let temp = tempfile::tempdir().unwrap();
    let outcome = run_seams(
        &["--profile", "try", "profile"],
        &FakeEnv::default(),
        &in_temp(temp.path()),
        &mut io::sink(),
    );
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert!(
        outcome.out.starts_with("Sandbox profile \"try\"\n"),
        "{}",
        outcome.out
    );
    assert!(!root(temp.path(), "try").exists(), "showing makes nothing");
    assert!(outcome.tools.is_empty());
}

#[test]
fn the_profile_command_resets_a_sandbox() {
    let temp = tempfile::tempdir().unwrap();
    let seams = in_temp(temp.path());
    let made = run_seams(
        &["--profile", "try", "--wait"],
        &FakeEnv::default(),
        &seams,
        &mut io::sink(),
    );
    assert_eq!(made.code, EXIT_OK, "{}", made.err);
    let outcome = run_seams(
        &["--profile", "try", "profile", "--reset"],
        &FakeEnv::default(),
        &seams,
        &mut io::sink(),
    );
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert_eq!(outcome.tools, ["stop try", "forget try"]);
    assert!(!root(temp.path(), "try").exists());
}

#[test]
fn the_profile_command_never_touches_the_real_installation() {
    let outcome = run(&["profile", "--reset"]);
    assert_eq!(outcome.code, EXIT_USAGE);
    assert_eq!(
        outcome.err,
        format!("error: {}\n", crate::profile::NOT_A_SANDBOX)
    );
    assert!(outcome.tools.is_empty());
}

#[test]
fn a_release_build_hides_the_profile_options_but_takes_them() {
    let release = Seams {
        dev_build: false,
        ..Seams::default()
    };
    let help = run_seams(&["--help"], &FakeEnv::default(), &release, &mut io::sink());
    assert!(!help.out.contains("--profile"), "{}", help.out);
    assert!(!help.out.contains("  profile"), "{}", help.out);
    let dev = run(&["--help"]);
    assert!(dev.out.contains("--profile <NAME>"), "{}", dev.out);
    assert!(dev.out.contains("--profile-env"), "{}", dev.out);
    assert!(dev.out.contains("profile"), "{}", dev.out);

    let temp = tempfile::tempdir().unwrap();
    let seams = Seams {
        dev_build: false,
        ..in_temp(temp.path())
    };
    let outcome = run_seams(
        &["--profile", "try", "--wait"],
        &FakeEnv::default(),
        &seams,
        &mut io::sink(),
    );
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert_eq!(outcome.launches[0].profile.name(), Some("try"));
}
