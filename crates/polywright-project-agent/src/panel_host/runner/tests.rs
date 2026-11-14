use std::sync::mpsc;
use std::time::Duration;

use polywright_core::command::CommandCategory;
use polywright_testkit::TempProject;

use super::*;

struct Rig {
    temp: TempProject,
    jobs: Jobs,
    _runtime: tokio::runtime::Runtime,
}

fn rig() -> Rig {
    let temp = TempProject::named("t").with_dir("sub");
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let jobs = Jobs::untold(runtime.handle().clone());
    Rig {
        temp,
        jobs,
        _runtime: runtime,
    }
}

fn spec(argv: &[&str]) -> CommandSpec {
    CommandSpec {
        title: "Run Jest".to_owned(),
        argv: argv.iter().map(|arg| (*arg).to_owned()).collect(),
        cwd: None,
        env: Default::default(),
        params: Default::default(),
        category: CommandCategory::Check,
        timeout_s: None,
        before: Vec::new(),
        fails_on: Vec::new(),
    }
}

/// What hears nothing a run says as it goes.
fn deaf() -> Hear {
    Box::new(|_| {})
}

/// Start `spec` and wait for how it ended.
fn run(rig: &Rig, spec: &CommandSpec) -> (Arc<Stop>, mpsc::Receiver<(Exit, Output)>) {
    let (stop, _, ended) = listened(rig, spec);
    (stop, ended)
}

/// Start `spec`, hearing what it says as it goes, and wait for how it
/// ended.
fn listened(
    rig: &Rig,
    spec: &CommandSpec,
) -> (
    Arc<Stop>,
    mpsc::Receiver<Heard>,
    mpsc::Receiver<(Exit, Output)>,
) {
    let (said, heard) = mpsc::channel();
    // A test that only waits for the end lets go of what it hears.
    let hear: Hear = Box::new(move |what| drop(said.send(what)));
    let (sent, ended) = mpsc::channel();
    let done: Done = Box::new(move |exit, output| sent.send((exit, output)).unwrap());
    let stop = start(rig.temp.path(), &[], spec, &rig.jobs, hear, done).unwrap();
    (stop, heard, ended)
}

#[cfg(unix)]
#[test]
fn a_run_says_each_step_as_it_starts_then_hands_over_its_log() {
    let rig = rig();
    let mut script = spec(&["sh", "-c", "echo game; echo oops >&2"]);
    script.before = vec![
        vec!["sh".into(), "-c".into(), "echo configured".into()],
        vec!["sh".into(), "-c".into(), "echo built >&2".into()],
    ];
    let (_, heard, done) = listened(&rig, &script);
    let (exit, output) = ended(&done);
    assert!(exit.success, "{output:?}");
    let heard: Vec<Heard> = heard.try_iter().collect();
    let steps: Vec<RunStep> = heard
        .iter()
        .filter_map(|said| match said {
            Heard::Step(step) => Some(step.clone()),
            Heard::Output(_) => None,
        })
        .collect();
    let step = |at, argv: &str| RunStep {
        at,
        of: 3,
        argv: argv.to_owned(),
    };
    assert_eq!(
        steps,
        [
            step(1, "sh -c echo configured"),
            step(2, "sh -c echo built >&2"),
            step(3, "sh -c echo game; echo oops >&2"),
        ]
    );
    // The last it handed over is the log it ended with, in the order its
    // lines came, both streams together.
    let Some(Heard::Output(last)) = heard.last() else {
        panic!("{heard:?}");
    };
    assert_eq!(*last, output.log);
    assert!(
        output.log.starts_with("configured\nbuilt\n"),
        "{}",
        output.log
    );
    assert!(output.log.contains("game") && output.log.contains("oops"));
    assert_eq!(output.stdout, "configured\ngame\n");
    assert_eq!(output.stderr, "built\noops\n");
}

#[cfg(unix)]
#[test]
fn a_command_with_no_steps_says_none_and_a_quiet_one_hands_nothing_over() {
    let rig = rig();
    let (_, heard, done) = listened(&rig, &spec(&["true"]));
    let (exit, output) = ended(&done);
    assert!(exit.success);
    assert_eq!(output.log, "");
    assert_eq!(heard.try_iter().count(), 0);
}

#[cfg(unix)]
#[test]
fn a_run_that_goes_on_hands_over_what_it_printed_while_it_runs() {
    let rig = rig();
    let script = spec(&["sh", "-c", "echo first; sleep 30"]);
    let (stop, heard, done) = listened(&rig, &script);
    let first = heard.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(first, Heard::Output("first".to_owned()));
    stop.cancel();
    let (exit, output) = ended(&done);
    assert!(exit.cancelled);
    assert_eq!(output.log, "first");
    assert_eq!(heard.try_iter().count(), 0, "nothing more was printed");
}

#[cfg(unix)]
#[test]
fn what_it_prints_past_its_time_limit_is_handed_over_as_it_comes() {
    // Past its limit its group is stopped. A process of its own outside
    // the group still holds the pipe: once its parent is gone (stopped at
    // the limit) it prints, and lets go only when the test, having heard
    // it, says so. Each wait has a bound of its own, so a failing run ends.
    let rig = rig();
    let script = "use POSIX; $| = 1; my $parent = $$; \
                  if (fork() == 0) { setsid(); my $n = 0; \
                  select(undef, undef, undef, 0.05) while kill(0, $parent) && $n++ < 400; \
                  print \"late\\n\"; $n = 0; \
                  select(undef, undef, undef, 0.05) until -e 'go' || $n++ > 400; \
                  exit 0 } sleep 30";
    let mut late = spec(&["perl", "-e", script]);
    late.timeout_s = Some(1);
    let (_, heard, done) = listened(&rig, &late);
    // Heard while the run still goes: it can't end before the file is
    // there.
    let first = heard.recv_timeout(Duration::from_secs(20)).unwrap();
    assert_eq!(first, Heard::Output("late".to_owned()));
    assert!(done.try_recv().is_err(), "it still goes");
    std::fs::write(rig.temp.path().join("go"), "").unwrap();
    let (exit, output) = ended(&done);
    assert!(exit.timed_out, "{exit:?}");
    assert_eq!(output.log, "late");
}

#[cfg(unix)]
#[test]
fn a_failed_step_says_so_in_the_log_it_hands_over() {
    let rig = rig();
    let mut script = spec(&["sh", "-c", "echo never"]);
    script.before = vec![vec!["sh".into(), "-c".into(), "printf half; exit 4".into()]];
    let (_, heard, done) = listened(&rig, &script);
    let (exit, output) = ended(&done);
    assert!(!exit.success);
    let said = "half\nerror: `sh -c printf half; exit 4`, run before the command, failed";
    assert_eq!(output.log, said);
    let last = heard.try_iter().last();
    assert_eq!(last, Some(Heard::Output(said.to_owned())));
}

#[test]
fn the_pacer_hands_over_only_what_changed_at_most_once_per_pace() {
    let start = Instant::now();
    let mut pacer = Pacer::default();
    assert!(!pacer.due(0, start), "nothing printed, nothing to send");
    assert!(pacer.due(1, start), "the first line goes at once");
    pacer.sent(1, start);
    assert!(!pacer.due(1, start + PACE * 4), "nothing changed");
    assert!(!pacer.due(2, start + PACE / 2), "too soon");
    assert!(pacer.due(2, start + PACE));
    // A burst of thousands of lines over a second, offered after every
    // line, is a handful of hand-overs.
    let mut pacer = Pacer::default();
    let mut log = RunOutput::new(&[]);
    let mut sent = 0;
    for n in 0..5_000u32 {
        log.push(Stream::Out, format!("line {n}\n").as_bytes());
        let now = start + Duration::from_micros(200) * n;
        if pacer.due(log.log().changes(), now) {
            pacer.sent(log.log().changes(), now);
            sent += 1;
        }
    }
    assert!((4..=5).contains(&sent), "{sent}");
    // The last of it always goes at the end.
    assert!(pacer.changed(log.log().changes()));
    pacer.sent(log.log().changes(), start);
    assert!(!pacer.changed(log.log().changes()));
}

fn ended(ended: &mpsc::Receiver<(Exit, Output)>) -> (Exit, Output) {
    ended.recv_timeout(Duration::from_secs(30)).unwrap()
}

#[cfg(unix)]
#[test]
fn a_run_keeps_its_output_and_how_it_exited() {
    let rig = rig();
    let script = spec(&["sh", "-c", "echo out; echo err >&2; exit 3"]);
    let (_, done) = run(&rig, &script);
    let (exit, output) = ended(&done);
    assert_eq!(
        (exit.code, exit.success, exit.cancelled),
        (Some(3), false, false)
    );
    assert_eq!(exit.status(), RunStatus::Failed);
    assert_eq!(output.stdout, "out\n");
    assert_eq!(output.stderr, "err\n");
    let message = "it exited with code 3".to_owned();
    assert_eq!(outcome(&exit), ActivityOutcome::Failed { message });
}

#[cfg(unix)]
#[test]
fn a_run_gets_its_folder_and_variables_and_succeeds() {
    let rig = rig();
    let mut script = spec(&["sh", "-c", "echo $POLY_TEST; pwd"]);
    script.cwd = Some("sub".to_owned());
    script.env.insert("POLY_TEST".to_owned(), "bar".to_owned());
    let (_, done) = run(&rig, &script);
    let (exit, output) = ended(&done);
    assert!(exit.success);
    assert_eq!(exit.status(), RunStatus::Succeeded);
    assert_eq!(outcome(&exit), ActivityOutcome::Succeeded);
    assert!(
        output.stdout.starts_with("bar\n") && output.stdout.trim_end().ends_with("sub"),
        "{}",
        output.stdout
    );
}

#[cfg(unix)]
#[test]
fn a_run_past_its_time_limit_is_stopped() {
    let rig = rig();
    let mut script = spec(&["sleep", "30"]);
    script.timeout_s = Some(1);
    let (_, done) = run(&rig, &script);
    let (exit, _) = ended(&done);
    assert!(
        exit.timed_out && !exit.success && !exit.cancelled,
        "{exit:?}"
    );
    assert_eq!(exit.status(), RunStatus::TimedOut);
    let message = "it ran past its time limit".to_owned();
    assert_eq!(outcome(&exit), ActivityOutcome::Failed { message });
}

#[cfg(unix)]
#[test]
fn a_cancelled_run_stops_its_whole_group() {
    let rig = rig();
    let script = spec(&["sh", "-c", "sleep 30 & sleep 30"]);
    let (stop, done) = run(&rig, &script);
    std::thread::sleep(Duration::from_millis(100));
    stop.cancel();
    stop.cancel();
    let (exit, _) = ended(&done);
    assert!(exit.cancelled && !exit.success, "{exit:?}");
    assert_eq!(exit.status(), RunStatus::Cancelled);
    assert_eq!(outcome(&exit), ActivityOutcome::Cancelled);
}

#[cfg(unix)]
#[test]
fn a_run_a_signal_ends_says_so() {
    let rig = rig();
    let (_, done) = run(&rig, &spec(&["sh", "-c", "kill -9 $$"]));
    let (exit, _) = ended(&done);
    assert_eq!(exit.code, None);
    let message = "a signal ended it".to_owned();
    assert_eq!(outcome(&exit), ActivityOutcome::Failed { message });
}

#[test]
fn a_script_named_by_its_path_runs_through_its_interpreter() {
    let temp = TempProject::named("s")
        .with_file("scripts/stitch.sh", "#!/bin/sh -e\necho stitched\n")
        .with_file("scripts/env.sh", "#!/usr/bin/env bash\n")
        .with_file("scripts/blank.sh", "#!\n")
        .with_file("scripts/plain.txt", "no shebang\n");
    let argv = |args: &[&str]| -> Vec<String> { args.iter().map(|a| (*a).to_owned()).collect() };
    let run = |args: &[&str]| through_interpreter(temp.path(), &argv(args));
    assert_eq!(
        run(&["scripts/stitch.sh", "list.txt"]),
        argv(&["/bin/sh", "-e", "scripts/stitch.sh", "list.txt"])
    );
    assert_eq!(
        run(&["scripts/env.sh"]),
        argv(&["/usr/bin/env", "bash", "scripts/env.sh"])
    );
    for unchanged in [
        &["sh", "-c", "true"][..],
        &["scripts/blank.sh"],
        &["scripts/plain.txt"],
        &["scripts/missing.sh"],
        &[],
    ] {
        assert_eq!(run(unchanged), argv(unchanged));
    }
}

#[cfg(unix)]
#[test]
fn a_script_an_agent_wrote_runs_though_it_is_not_executable() {
    let rig = rig();
    std::fs::write(
        rig.temp.path().join("say.sh"),
        "#!/bin/sh\necho \"said $1\"\n",
    )
    .unwrap();
    let (_, done) = run(&rig, &spec(&["./say.sh", "hi"]));
    let (exit, output) = ended(&done);
    assert!(exit.success);
    assert_eq!(output.stdout, "said hi\n");
}

#[test]
fn a_run_that_cant_start_says_why() {
    let rig = rig();
    let done = || -> Done { Box::new(|_, _| panic!("nothing ran")) };
    let empty = spec(&[]);
    let error = start(rig.temp.path(), &[], &empty, &rig.jobs, deaf(), done()).unwrap_err();
    assert!(error.contains("names no program"), "{error}");
    let missing = spec(&["polywright-no-such-program"]);
    let error = start(rig.temp.path(), &[], &missing, &rig.jobs, deaf(), done()).unwrap_err();
    assert!(
        error.starts_with("polywright-no-such-program couldn't start"),
        "{error}"
    );
    let mut elsewhere = spec(&["true"]);
    elsewhere.cwd = Some("../outside".to_owned());
    assert!(start(rig.temp.path(), &[], &elsewhere, &rig.jobs, deaf(), done()).is_err());
}

#[cfg(unix)]
#[test]
fn a_program_installed_as_an_app_is_there_and_runs_from_its_bundle() {
    use std::os::unix::fs::PermissionsExt;
    // Live run 12: Godot in /Applications, on no PATH; its Run button said
    // "godot isn't installed".
    let rig = rig();
    let apps = rig.temp.path().join("Applications");
    let macos = apps.join("Godot.app/Contents/MacOS");
    std::fs::create_dir_all(&macos).unwrap();
    std::fs::write(
        macos.join("Godot"),
        "#!/bin/sh\necho \"from the app: $1\"\n",
    )
    .unwrap();
    let mode = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(macos.join("Godot"), mode).unwrap();
    let mut godot = spec(&["godot", "--path"]);
    godot
        .env
        .insert("PATH".to_owned(), "/usr/bin:/bin".to_owned());
    let root = rig.temp.path();
    assert_eq!(unavailable(root, std::slice::from_ref(&apps), &godot), None);
    assert_eq!(
        unavailable(root, &[], &godot).as_deref(),
        Some("godot isn't installed")
    );
    let (sent, done) = mpsc::channel();
    let told: Done = Box::new(move |exit, output| sent.send((exit, output)).unwrap());
    start(root, &[apps], &godot, &rig.jobs, deaf(), told).unwrap();
    let (exit, output) = ended(&done);
    assert!(exit.success, "{output:?}");
    assert_eq!(output.stdout, "from the app: --path\n");
}

#[cfg(unix)]
#[test]
fn a_command_whose_program_is_missing_says_so_without_running_it() {
    use std::os::unix::fs::PermissionsExt;
    let temp = TempProject::named("m")
        .with_file("sub/tool", "#!/bin/sh\ntouch ran\n")
        .with_file("sub/plain", "not a program\n")
        .with_file("bin/godot", "#!/bin/sh\ntouch ran\n");
    let root = temp.path();
    let mode = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(root.join("bin/godot"), mode).unwrap();
    let why = |spec: &CommandSpec| unavailable(root, &[], spec);
    assert_eq!(
        why(&spec(&["polywright-no-such-program", "--path", "."])).as_deref(),
        Some("polywright-no-such-program isn't installed")
    );
    // On PolyWright's PATH.
    assert_eq!(why(&spec(&["sh", "-c", "true"])), None);
    // Its own PATH is the one it runs with.
    let mut own = spec(&["godot", "--path", "."]);
    own.env
        .insert("PATH".to_owned(), root.join("bin").display().to_string());
    assert_eq!(why(&own), None);
    own.env.insert("PATH".to_owned(), "/nowhere".to_owned());
    assert_eq!(why(&own).as_deref(), Some("godot isn't installed"));
    own.env
        .insert("PATH".to_owned(), root.join("sub").display().to_string());
    let mut plain = own.clone();
    plain.argv = vec!["plain".to_owned()];
    assert_eq!(
        why(&plain).as_deref(),
        Some("plain isn't installed"),
        "not executable"
    );
    // Named by its path, from the folder it runs in.
    let mut script = spec(&["./tool"]);
    script.cwd = Some("sub".to_owned());
    assert_eq!(why(&script), None, "a script runs through its interpreter");
    script.argv = vec!["./missing.sh".to_owned()];
    assert_eq!(
        why(&script).as_deref(),
        Some("./missing.sh isn't there yet")
    );
    assert_eq!(
        why(&spec(&["./tool"])).as_deref(),
        Some("./tool isn't there yet")
    );
    // What can't start at all says why.
    assert!(why(&spec(&[])).unwrap().contains("names no program"));
    let mut elsewhere = spec(&["true"]);
    elsewhere.cwd = Some("../outside".to_owned());
    assert!(why(&elsewhere).is_some());
    assert!(!root.join("sub/ran").exists() && !root.join("ran").exists());
}

#[cfg(unix)]
#[test]
fn a_step_that_starts_after_its_run_was_stopped_stops_at_once() {
    let mut child = std::process::Command::new("sleep");
    child.arg("30");
    process::group(&mut child);
    let mut child = child.spawn().unwrap();
    let stop = Stop {
        cancelled: AtomicBool::new(true),
        pid: AtomicU32::new(0),
    };
    stop.going(child.id());
    let status = child.wait().unwrap();
    assert!(!status.success());
}
