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
        profile: "file".to_owned(),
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

#[test]
fn a_gpu_profile_must_be_this_platforms_and_needs_a_gpu() {
    let mut other = request(&["fake"], None);
    other.profile = if cfg!(windows) { "iosurface" } else { "dxgi" }.to_owned();
    let error = run(&other, &fake_spawn, &mut Vec::new()).unwrap_err();
    assert!(
        error.to_string().contains("isn't on this platform"),
        "{error}"
    );
    let platform = pipeui_sys::profiles(Settings { dxgi: true })[0].clone();
    let mut here = request(&["fake"], None);
    here.profile = platform;
    let error = run_on(&here, &fake_spawn, &mut Vec::new(), &|| None).unwrap_err();
    assert!(error.to_string().contains("no GPU adapter"), "{error}");
}

/// This test binary, run by [`a_real_iosurface_app_passes_through_a_real_process`],
/// is an app on the `iosurface` profile. Run normally, it does nothing.
#[cfg(target_os = "macos")]
#[test]
fn iosurface_app_child() {
    let env: Vec<(String, String)> = std::env::vars().collect();
    if env.iter().any(|(name, _)| name == pipeui_surface::ENV_VIEW) {
        pipeui_sys::producer::macos::serve(&env);
        std::process::exit(0);
    }
}

/// An app on the `iosurface` profile, on a thread of this process.
#[cfg(target_os = "macos")]
struct Served(Option<std::thread::JoinHandle<u64>>);

#[cfg(target_os = "macos")]
impl AppProcess for Served {
    fn kill(&mut self) {
        let sent = self.0.take().map(|thread| thread.join().unwrap());
        assert!(sent.is_some_and(|sent| sent > 3), "{sent:?}");
    }

    fn pid(&self) -> Option<u32> {
        Some(std::process::id())
    }
}

/// A request on `iosurface`, without the echo check.
#[cfg(target_os = "macos")]
fn on_iosurface(argv: &[&str], png: Option<PathBuf>) -> Request {
    Request {
        profile: "iosurface".to_owned(),
        echo: false,
        ..request(argv, png)
    }
}

#[cfg(target_os = "macos")]
#[test]
fn an_iosurface_app_passes_and_its_last_frame_is_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let png = dir.path().join("last.png");
    let spawn = |_: &[String], env: &[(String, String)]| -> io::Result<Box<dyn AppProcess>> {
        let env = env.to_vec();
        let thread = std::thread::spawn(move || pipeui_sys::producer::macos::serve(&env));
        Ok(Box::new(Served(Some(thread))))
    };
    let mut out = Vec::new();
    let result = run(
        &on_iosurface(&["served"], Some(png.clone())),
        &spawn,
        &mut out,
    );
    let text = String::from_utf8(out).unwrap();
    assert!(result.is_ok(), "{text}");
    assert!(text.contains("all checks passed"), "{text}");
    assert!(std::fs::read(&png).unwrap().starts_with(b"\x89PNG"));
    // A file-only app isn't welcomed on the profile.
    let mut out = Vec::new();
    assert!(run(&on_iosurface(&["fake"], None), &fake_spawn, &mut out).is_err());
    let text = String::from_utf8(out).unwrap();
    assert!(
        text.contains("welcomed on the file profile, not iosurface"),
        "{text}"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn a_real_iosurface_app_passes_through_a_real_process() {
    let exe = std::env::current_exe().unwrap();
    let exe = exe.to_string_lossy();
    let argv = [
        exe.as_ref(),
        "--exact",
        "surface_test::tests::iosurface_app_child",
        "--nocapture",
    ];
    let mut out = Vec::new();
    let result = run(&on_iosurface(&argv, None), &spawn_app, &mut out);
    let text = String::from_utf8(out).unwrap();
    assert!(result.is_ok(), "{text}");
    assert!(text.contains("all checks passed"), "{text}");
}
