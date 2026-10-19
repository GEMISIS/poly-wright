//! Opening a window: in a process of its own by default, in this one when
//! asked to, where its log goes, and what a release build refuses.

use super::*;

fn release() -> Seams {
    Seams {
        dev_build: false,
        ..Seams::default()
    }
}

fn run_as(list: &[&str], seams: &Seams) -> Outcome {
    run_seams(list, &FakeEnv::default(), seams, &mut io::sink())
}

fn os(list: &[&str]) -> Vec<OsString> {
    list.iter().map(OsString::from).collect()
}

#[test]
fn the_bare_command_starts_the_window_on_its_own_and_returns() {
    let outcome = run(&[]);
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert!(outcome.launches.is_empty(), "this process opens no window");
    assert_eq!(outcome.detached, [os(&["--detached"])]);
    assert_eq!(outcome.out, "");
    assert_eq!(outcome.err, "", "the terminal is left quiet");
}

#[test]
fn open_checks_the_folder_then_hands_the_same_command_to_the_window() {
    let temp = TempProject::named("demo");
    let dir = path_arg(temp.path());
    let outcome = run(&["open", dir, "--log", "debug"]);
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert!(outcome.launches.is_empty());
    assert_eq!(
        outcome.detached,
        [os(&["--detached", "open", dir, "--log", "debug"])]
    );
    assert!(
        outcome.recents.is_empty(),
        "the window's own process records it"
    );
}

#[test]
fn a_missing_folder_is_reported_here_and_starts_nothing() {
    let temp = TempProject::new();
    let missing = temp.path().join("missing");
    let outcome = run(&["open", path_arg(&missing)]);
    assert_eq!(outcome.code, EXIT_FAILURE);
    assert!(outcome.err.ends_with("does not exist\n"), "{}", outcome.err);
    assert!(outcome.detached.is_empty());
}

#[test]
fn a_bad_flag_is_reported_here_and_starts_nothing() {
    let outcome = run(&["open", "--frames"]);
    assert_eq!(outcome.code, EXIT_USAGE);
    assert!(outcome.detached.is_empty());
}

#[test]
fn new_makes_the_folder_here_before_the_window_starts() {
    let temp = TempProject::new();
    let dir = temp.path().join("fresh");
    let outcome = run(&["new", path_arg(&dir)]);
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert!(dir.is_dir());
    assert_eq!(
        outcome.detached,
        [os(&["--detached", "new", path_arg(&dir)])]
    );
}

#[test]
fn foreground_wait_and_a_frame_budget_keep_the_window_here() {
    let temp = TempProject::named("demo");
    let dir = path_arg(temp.path());
    for list in [
        ["--foreground"].as_slice(),
        ["--wait"].as_slice(),
        ["open", dir, "--foreground"].as_slice(),
        ["--wait", "new", dir].as_slice(),
        ["--exit-after-frames", "120"].as_slice(),
        ["open", dir, "--exit-after-frames", "120"].as_slice(),
        ["--detached", "open", dir].as_slice(),
    ] {
        let outcome = run(list);
        assert_eq!(outcome.code, EXIT_OK, "{list:?}: {}", outcome.err);
        assert_eq!(outcome.launches.len(), 1, "{list:?}");
        assert!(outcome.detached.is_empty(), "{list:?}");
    }
}

#[test]
fn a_window_process_that_cannot_start_is_a_failure() {
    let seams = Seams {
        detach_fails: true,
        ..Seams::default()
    };
    let outcome = run_as(&[], &seams);
    assert_eq!(outcome.code, EXIT_FAILURE);
    assert_eq!(
        outcome.err,
        "error: could not open the window: no such program\n"
    );
}

#[test]
fn only_the_window_s_own_process_logs_to_the_file() {
    let file = LogTarget::File(PathBuf::from("/logs/polywright.log"));
    assert_eq!(run(&["--detached"]).targets, [file]);
    assert_eq!(run(&[]).targets, [LogTarget::Stderr], "the terminal's own");
    assert_eq!(run(&["--foreground"]).targets, [LogTarget::Stderr]);
    let nowhere = Seams {
        log_file: None,
        ..Seams::default()
    };
    assert_eq!(
        run_as(&["--detached"], &nowhere).targets,
        [LogTarget::Stderr],
        "no log folder on this system"
    );
}

#[test]
fn the_terminal_commands_take_foreground_and_ignore_it() {
    let temp = TempProject::named("demo");
    let outcome = run(&["info", path_arg(temp.path()), "--foreground"]);
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert!(outcome.out.starts_with("demo\n"), "{}", outcome.out);
    assert!(outcome.detached.is_empty() && outcome.launches.is_empty());
}

#[test]
fn help_offers_foreground_and_its_wait_alias_but_not_the_marker() {
    let help = run(&["--help"]).out;
    assert!(help.contains("--foreground"), "{help}");
    assert!(help.contains("wait"), "{help}");
    assert!(help.contains("returns at once"), "{help}");
    assert!(!help.contains("--detached"), "{help}");
}

#[test]
fn a_development_build_s_window_knows_it() {
    let outcome = run(&["--foreground"]);
    assert!(outcome.launches[0].dev_build);
    let outcome = run_as(&["--foreground"], &release());
    assert!(!outcome.launches[0].dev_build);
}

#[test]
fn a_release_build_refuses_debug_ui_wherever_it_is_given() {
    let temp = TempProject::named("demo");
    let dir = path_arg(temp.path());
    for list in [
        ["--debug-ui"].as_slice(),
        ["open", dir, "--debug-ui"].as_slice(),
        ["new", dir, "--debug-ui", "--foreground"].as_slice(),
    ] {
        let outcome = run_as(list, &release());
        assert_eq!(outcome.code, EXIT_USAGE, "{list:?}");
        assert!(
            outcome.err.starts_with(
                "error: --debug-ui is only in development builds; this is a release build"
            ),
            "{list:?}: {}",
            outcome.err
        );
        assert!(outcome.launches.is_empty() && outcome.detached.is_empty());
    }
}

#[test]
fn a_release_build_runs_the_terminal_commands_as_before() {
    let temp = TempProject::named("demo");
    let outcome = run_as(&["info", path_arg(temp.path())], &release());
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert!(outcome.out.starts_with("demo\n"), "{}", outcome.out);
}

#[test]
fn a_release_build_hides_debug_ui_from_help() {
    for list in [
        ["--help"].as_slice(),
        &["open", "--help"],
        &["new", "--help"],
    ] {
        let help = run_as(list, &release()).out;
        assert!(help.contains("--exit-after-frames"), "{list:?}: {help}");
        assert!(!help.contains("--debug-ui"), "{list:?}: {help}");
        let dev = run(list).out;
        assert!(dev.contains("--debug-ui"), "{list:?}: {dev}");
    }
}
