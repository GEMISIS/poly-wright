use pipeui_surface::fake::{FakeApp, Script, run_cli};

use super::*;

/// The fake app `surface-test`'s tests start: `missing-app` can't start,
/// anything else is a scripted client on a thread, echoing input when its
/// arguments say `--echo`.
pub(crate) fn fake_spawn(
    argv: &[String],
    env: &[(String, String)],
) -> io::Result<Box<dyn AppProcess>> {
    if argv.first().map(String::as_str) == Some("missing-app") {
        return Err(io::Error::new(io::ErrorKind::NotFound, "no such program"));
    }
    let script = Script {
        echo: argv.iter().any(|arg| arg == "--echo"),
        ..Script::default()
    };
    Ok(Box::new(FakeApp::launch(env, script)))
}

/// This test binary, run by [`a_real_app_passes_through_a_real_process`]
/// with the protocol's variables, is a fake app. Run normally, it does
/// nothing.
#[test]
fn fake_app_child() {
    let env: Vec<(String, String)> = std::env::vars().collect();
    if env.iter().any(|(name, _)| name == pipeui_surface::ENV_VIEW) {
        std::process::exit(run_cli(&["--echo".to_owned()], &env));
    }
}

fn request(argv: &[&str], png: Option<PathBuf>) -> Request {
    Request {
        size: ViewSize {
            width: 64,
            height: 48,
        },
        frames: 3,
        echo: true,
        limits: false,
        png,
        argv: argv.iter().map(|arg| (*arg).to_owned()).collect(),
    }
}

#[test]
fn sizes_are_width_by_height() {
    assert_eq!(
        ViewSize::parse("800x600"),
        Ok(ViewSize {
            width: 800,
            height: 600
        })
    );
    for bad in ["800", "0x600", "800xbig", "x"] {
        let why = ViewSize::parse(bad).unwrap_err();
        assert!(why.contains("WxH"), "{why}");
    }
}

#[test]
fn a_good_client_passes_and_its_last_frame_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let png = dir.path().join("last.png");
    let mut out = Vec::new();
    run(
        &request(&["fake", "--echo"], Some(png.clone())),
        &fake_spawn,
        &mut out,
    )
    .unwrap();
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("The last frame is in"), "{text}");
    assert!(std::fs::read(&png).unwrap().starts_with(b"\x89PNG"));
}

#[test]
fn an_app_that_cant_start_fails_with_nothing_to_save() {
    let dir = tempfile::tempdir().unwrap();
    let mut out = Vec::new();
    let png = Some(dir.path().join("last.png"));
    let error = run(&request(&["missing-app"], png), &fake_spawn, &mut out).unwrap_err();
    assert_eq!(
        error.to_string(),
        "missing-app failed the app view conformance test"
    );
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("No frame arrived"), "{text}");
    // A png that can't be written is an error too.
    let mut out = Vec::new();
    let nowhere = Some(dir.path().join("no/such/folder/last.png"));
    let request = request(&["fake", "--echo"], nowhere);
    assert!(run(&request, &fake_spawn, &mut out).is_err());
}

#[test]
fn a_real_app_passes_through_a_real_process() {
    let exe = std::env::current_exe().unwrap();
    let exe = exe.to_string_lossy();
    let argv = [
        exe.as_ref(),
        "--exact",
        "surface_test::tests::fake_app_child",
        "--nocapture",
    ];
    let mut out = Vec::new();
    let result = run(&request(&argv, None), &spawn_app, &mut out);
    let text = String::from_utf8(out).unwrap();
    assert!(result.is_ok(), "{text}");
}

#[test]
fn an_app_needs_a_program_that_exists() {
    let none = spawn_app(&[], &[]).err().unwrap();
    assert_eq!(none.kind(), io::ErrorKind::InvalidInput);
    let missing = ["/no/such/program/anywhere".to_owned()];
    assert!(spawn_app(&missing, &[]).is_err());
}

/// A writer that fails on any write containing its needle.
struct FailOn(&'static str);

impl Write for FailOn {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if String::from_utf8_lossy(buf).contains(self.0) {
            return Err(io::Error::other("the terminal went away"));
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_report_that_cant_be_printed_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let png = || Some(dir.path().join("last.png"));
    let good = request(&["fake", "--echo"], png());
    for needle in ["handshake", "The last frame"] {
        assert!(
            run(&good, &fake_spawn, &mut FailOn(needle)).is_err(),
            "{needle}"
        );
    }
    let missing = request(&["missing-app"], png());
    let error = run(&missing, &fake_spawn, &mut FailOn("No frame")).unwrap_err();
    assert_eq!(error.to_string(), "the terminal went away");
    assert!(FailOn("x").flush().is_ok());
}
