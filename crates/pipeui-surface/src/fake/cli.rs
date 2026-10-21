//! [`run_cli`]: a [`FakeApp`] as a program of its own, for hosts' tests
//! that need a real child process (the `pipeui-fakeapp` binary, or a test
//! binary that runs itself as the app).

use std::time::Duration;

use super::app::FakeApp;
use super::client::Script;

/// How long a fake app runs at most when nothing stops it.
const LONGEST: Duration = Duration::from_secs(600);

/// The fake app's settings, from its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Args {
    /// What the client does.
    script: Script,
    /// When to exit as if it crashed.
    exit_after: Option<Duration>,
    /// The code it exits with then.
    exit_code: i32,
}

/// Parse `args` (without the program name).
fn parse(args: &[String]) -> Result<Args, String> {
    let mut parsed = Args {
        script: Script::default(),
        exit_after: None,
        exit_code: 1,
    };
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut number = || -> Result<u64, String> {
            args.next()
                .and_then(|value| value.parse().ok())
                .ok_or_else(|| format!("{arg} needs a number"))
        };
        match arg.as_str() {
            "--echo" => parsed.script.echo = true,
            "--frames" => parsed.script.max_frames = Some(number()?),
            "--exit-after-ms" => parsed.exit_after = Some(Duration::from_millis(number()?)),
            "--exit-code" => parsed.exit_code = i32::try_from(number()?).unwrap_or(1),
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    Ok(parsed)
}

/// Run a fake app with `args` from the launch environment `env`, and
/// return its exit code: `pipeui-fakeapp [--echo] [--frames N]
/// [--exit-after-ms MS] [--exit-code CODE]`.
///
/// - `--echo`: emit each input back on the `echo` out port.
/// - `--frames N`: send at most `N` frames.
/// - `--exit-after-ms MS`: exit after `MS` milliseconds, as a crash would,
///   with `--exit-code` (1 by default).
///
/// Otherwise it runs until the host says `bye`, then returns 0; a client
/// that couldn't connect, or broke the protocol, returns 2, and arguments
/// it doesn't know 64.
pub fn run_cli(args: &[String], env: &[(String, String)]) -> i32 {
    let args = match parse(args) {
        Ok(args) => args,
        Err(why) => {
            eprintln!("pipeui-fakeapp: {why}");
            return 64;
        }
    };
    let app = FakeApp::launch(env, args.script);
    match app.wait(args.exit_after.unwrap_or(LONGEST)) {
        Some(report) if report.errors.is_empty() => 0,
        Some(report) => {
            eprintln!("pipeui-fakeapp: {}", report.errors.join("; "));
            2
        }
        None => args.exit_code,
    }
}
