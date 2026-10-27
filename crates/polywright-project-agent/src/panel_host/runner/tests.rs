use std::collections::BTreeMap;

use pipeui_core::host::CommandCategory;
use pipeui_core::path::ProjectPath;
use pipeui_core::payload::ContentHash;
use polywright_core::decision::AutonomyLevel;
use polywright_testkit::TempProject;

use super::*;

/// A service stand-in: fixed preferences, and every activity recorded.
struct FakeHost {
    autonomy: AutonomyLevel,
    activities: bool,
    started: Mutex<Vec<(String, String, RunId)>>,
    finished: Mutex<Vec<(ActivityId, ActivityOutcome)>>,
}

impl FakeHost {
    fn new(autonomy: AutonomyLevel, activities: bool) -> Arc<Self> {
        Arc::new(Self {
            autonomy,
            activities,
            started: Mutex::default(),
            finished: Mutex::default(),
        })
    }

    #[cfg(unix)]
    fn finished(&self) -> Vec<(ActivityId, ActivityOutcome)> {
        self.finished.lock().unwrap().clone()
    }
}

impl RunHost for FakeHost {
    fn preferences(&self) -> EffectivePreferences {
        EffectivePreferences {
            autonomy: self.autonomy,
            categories: BTreeMap::new(),
        }
    }

    fn started(&self, label: String, panel: &str, run: RunId) -> Option<ActivityId> {
        let mut started = self.started.lock().unwrap();
        started.push((label, panel.to_owned(), run));
        self.activities.then(|| ActivityId(started.len() as u64))
    }

    fn finished(&self, activity: ActivityId, outcome: ActivityOutcome) {
        self.finished.lock().unwrap().push((activity, outcome));
    }
}

struct Rig {
    temp: TempProject,
    host: Arc<FakeHost>,
    launched: Arc<Mutex<Vec<(RunId, u32)>>>,
    runner: PolyRunner,
    _runtime: tokio::runtime::Runtime,
}

fn rig(autonomy: AutonomyLevel, activities: bool) -> Rig {
    let temp = TempProject::named("t").with_dir("sub");
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let host = FakeHost::new(autonomy, activities);
    let launched: Arc<Mutex<Vec<(RunId, u32)>>> = Arc::default();
    let noted = Arc::clone(&launched);
    let runner = PolyRunner {
        root: temp.path().to_path_buf(),
        jobs: crate::pipeui::Jobs::untold(runtime.handle().clone()),
        host: host.clone(),
        approvals: Arc::new(Approvals::new(temp.path())),
        nodes: Arc::default(),
        launched: Arc::new(move |run, pid| noted.lock().unwrap().push((run, pid))),
    };
    Rig {
        temp,
        host,
        launched,
        runner,
        _runtime: runtime,
    }
}

fn command(argv: &[&str], category: CommandCategory) -> ResolvedCommand {
    ResolvedCommand {
        panel: "tests".to_owned(),
        node: "jest".to_owned(),
        title: "Run Jest".to_owned(),
        argv: argv.iter().map(|a| (*a).to_owned()).collect(),
        cwd: None,
        env: BTreeMap::new(),
        category,
        timeout_ms: None,
        template: ContentHash(7),
    }
}

fn request(run: u64, category: CommandCategory) -> ApprovalRequest {
    ApprovalRequest {
        run: RunId(run),
        command: command(&["true"], category),
    }
}

/// Everything a run sent, once it exited.
type Events = Arc<Mutex<Vec<StreamEvent>>>;

fn sink() -> (StreamSink, Events) {
    let events: Events = Arc::default();
    let seen = events.clone();
    (
        Arc::new(move |event| seen.lock().unwrap().push(event)),
        events,
    )
}

#[cfg(unix)]
fn exit_of(events: &Events) -> Exit {
    polywright_testkit::wait_until("the run exits", &mut || {
        matches!(events.lock().unwrap().last(), Some(StreamEvent::Exit(_)))
    });
    match events.lock().unwrap().last() {
        Some(StreamEvent::Exit(exit)) => exit.clone(),
        _ => unreachable!("waited for it"),
    }
}

#[cfg(unix)]
fn output(events: &Events, wanted: OutStream) -> String {
    let events = events.lock().unwrap();
    let bytes: Vec<u8> = events
        .iter()
        .filter_map(|event| match event {
            StreamEvent::Output { stream, data } if *stream == wanted => Some(data.to_vec()),
            _ => None,
        })
        .flatten()
        .collect();
    String::from_utf8(bytes).unwrap()
}

#[test]
fn approval_follows_the_autonomy_level_and_what_was_remembered() {
    let autonomous = rig(AutonomyLevel::Autonomous, true);
    let runner = &autonomous.runner;
    assert_eq!(
        runner.approve(&request(1, CommandCategory::Check)),
        Approval::Allow
    );
    assert_eq!(
        runner.approve(&request(2, CommandCategory::External)),
        Approval::Ask
    );
    assert_eq!(
        runner.nodes.node("tests", RunId(1)),
        Some("jest".to_owned())
    );
    assert_eq!(runner.nodes.node("other", RunId(1)), None);
    runner.nodes.forget(RunId(1));
    assert_eq!(runner.nodes.node("tests", RunId(1)), None);
    let balanced = rig(AutonomyLevel::Balanced, true);
    let runner = &balanced.runner;
    let testing = request(3, CommandCategory::Check);
    assert_eq!(runner.approve(&testing), Approval::Ask);
    runner.remember(&testing).unwrap();
    assert_eq!(runner.approve(&testing), Approval::Allow, "always allowed");
    let deploy = request(4, CommandCategory::Spending);
    let refused = runner.remember(&deploy).unwrap_err();
    assert_eq!(refused.kind, PortErrorKind::Denied);
    assert!(
        refused.message.starts_with("spending commands"),
        "{refused}"
    );
    assert_eq!(runner.approve(&deploy), Approval::Ask);
}

#[cfg(unix)]
#[test]
fn a_run_streams_its_output_and_reports_its_exit_as_an_activity() {
    let rig = rig(AutonomyLevel::Autonomous, true);
    let (sink, events) = sink();
    let script = command(
        &["sh", "-c", "echo out; echo err >&2; exit 3"],
        CommandCategory::Check,
    );
    rig.runner.spawn(RunId(9), &script, sink).unwrap();
    let exit = exit_of(&events);
    assert_eq!(
        (exit.code, exit.success, exit.cancelled),
        (Some(3), false, false)
    );
    assert_eq!(output(&events, OutStream::Stdout), "out\n");
    assert_eq!(output(&events, OutStream::Stderr), "err\n");
    let started = rig.host.started.lock().unwrap().clone();
    assert_eq!(
        started,
        [("Run Jest".to_owned(), "tests".to_owned(), RunId(9))]
    );
    let launched = rig.launched.lock().unwrap().clone();
    assert!(
        matches!(launched[..], [(RunId(9), pid)] if pid > 0),
        "{launched:?}"
    );
    polywright_testkit::wait_until("the activity ends", &mut || !rig.host.finished().is_empty());
    let message = "it exited with code 3".to_owned();
    assert_eq!(
        rig.host.finished(),
        [(ActivityId(1), ActivityOutcome::Failed { message })]
    );
}

#[cfg(unix)]
#[test]
fn a_run_gets_its_folder_and_variables_and_succeeds() {
    let rig = rig(AutonomyLevel::Autonomous, true);
    let (sink, events) = sink();
    let mut script = command(&["sh", "-c", "echo $POLY_TEST; pwd"], CommandCategory::Make);
    script.cwd = Some(ProjectPath::new("sub").unwrap());
    script.env.insert("POLY_TEST".to_owned(), "bar".to_owned());
    rig.runner.spawn(RunId(1), &script, sink).unwrap();
    assert!(exit_of(&events).success);
    let text = output(&events, OutStream::Stdout);
    assert!(
        text.starts_with("bar\n") && text.trim_end().ends_with("sub"),
        "{text}"
    );
    polywright_testkit::wait_until("the activity ends", &mut || !rig.host.finished().is_empty());
    assert_eq!(rig.host.finished()[0].1, ActivityOutcome::Succeeded);
}

#[cfg(unix)]
#[test]
fn a_run_past_its_time_limit_is_stopped() {
    let rig = rig(AutonomyLevel::Autonomous, true);
    let (sink, events) = sink();
    let mut script = command(&["sleep", "30"], CommandCategory::Check);
    script.timeout_ms = Some(100);
    rig.runner.spawn(RunId(1), &script, sink).unwrap();
    let exit = exit_of(&events);
    assert!(
        exit.timed_out && !exit.success && !exit.cancelled,
        "{exit:?}"
    );
    polywright_testkit::wait_until("the activity ends", &mut || !rig.host.finished().is_empty());
    let message = "it ran past its time limit".to_owned();
    assert_eq!(
        rig.host.finished()[0].1,
        ActivityOutcome::Failed { message }
    );
}

#[cfg(unix)]
#[test]
fn a_cancelled_run_stops_its_whole_group() {
    let rig = rig(AutonomyLevel::Autonomous, false);
    let (sink, events) = sink();
    let script = command(&["sh", "-c", "sleep 30 & sleep 30"], CommandCategory::Check);
    let handle = rig.runner.spawn(RunId(1), &script, sink).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    handle.cancel();
    handle.cancel();
    let exit = exit_of(&events);
    assert!(exit.cancelled && !exit.success, "{exit:?}");
    std::thread::sleep(Duration::from_millis(100));
    assert!(rig.host.finished().is_empty(), "no activity was shown");
}

#[cfg(unix)]
#[test]
fn a_run_a_signal_ends_says_so() {
    let rig = rig(AutonomyLevel::Autonomous, true);
    let (sink, events) = sink();
    let script = command(&["sh", "-c", "kill -9 $$"], CommandCategory::Check);
    rig.runner.spawn(RunId(1), &script, sink).unwrap();
    assert_eq!(exit_of(&events).code, None);
    polywright_testkit::wait_until("the activity ends", &mut || !rig.host.finished().is_empty());
    let message = "a signal ended it".to_owned();
    assert_eq!(
        rig.host.finished()[0].1,
        ActivityOutcome::Failed { message }
    );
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
        run(&["scripts/stitch.sh", "list.txt", "out.mp4"]),
        argv(&["/bin/sh", "-e", "scripts/stitch.sh", "list.txt", "out.mp4"])
    );
    assert_eq!(
        run(&["scripts/env.sh"]),
        argv(&["/usr/bin/env", "bash", "scripts/env.sh"])
    );
    // Anything else runs as it is.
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
    let rig = rig(AutonomyLevel::Autonomous, true);
    let script = rig.temp.path().join("say.sh");
    std::fs::write(&script, "#!/bin/sh\necho \"said $1\"\n").unwrap();
    let (sink, events) = sink();
    let command = command(&["./say.sh", "hi"], CommandCategory::Make);
    rig.runner.spawn(RunId(1), &command, sink).unwrap();
    assert!(exit_of(&events).success);
    assert_eq!(output(&events, OutStream::Stdout), "said hi\n");
}

#[test]
fn a_run_that_cant_start_says_why() {
    let rig = rig(AutonomyLevel::Autonomous, true);
    let (sink, _) = sink();
    let empty = command(&[], CommandCategory::Check);
    let error = rig
        .runner
        .spawn(RunId(1), &empty, sink.clone())
        .err()
        .unwrap();
    assert_eq!(error.kind, PortErrorKind::Invalid);
    let missing = command(&["polywright-no-such-program"], CommandCategory::Check);
    let error = rig
        .runner
        .spawn(RunId(2), &missing, sink.clone())
        .err()
        .unwrap();
    assert!(
        error
            .message
            .starts_with("polywright-no-such-program couldn't start")
    );
    let mut elsewhere = command(&["true"], CommandCategory::Check);
    elsewhere.cwd = Some(ProjectPath::new("no-such-folder").unwrap());
    let error = rig.runner.spawn(RunId(3), &elsewhere, sink).err().unwrap();
    assert_eq!(error.kind, PortErrorKind::Denied);
    assert!(rig.temp.path().exists());
    assert!(
        rig.host.started.lock().unwrap().is_empty(),
        "nothing started, so no activity"
    );
    assert!(rig.launched.lock().unwrap().is_empty(), "and no process");
}

#[test]
fn outcomes_read_as_words() {
    let exit = |code, success, cancelled, timed_out| Exit {
        code,
        success,
        cancelled,
        timed_out,
        duration_ms: 0,
    };
    assert_eq!(
        outcome(&exit(Some(0), true, false, false)),
        ActivityOutcome::Succeeded
    );
    assert_eq!(
        outcome(&exit(None, false, true, false)),
        ActivityOutcome::Cancelled
    );
}
