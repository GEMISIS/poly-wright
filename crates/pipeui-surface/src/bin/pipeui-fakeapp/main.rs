//! `pipeui-fakeapp`: the scripted fake client as a program of its own, for
//! trying `polywright surface-test -- pipeui-fakeapp` by hand. Test support
//! only (feature `test-support`); its arguments are `fake::run_cli`'s.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let env: Vec<(String, String)> = std::env::vars().collect();
    let code = pipeui_surface::fake::run_cli(&args, &env);
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}
