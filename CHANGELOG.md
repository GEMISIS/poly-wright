# Changelog

Notable changes to PolyWright. Versions follow [semver](https://semver.org); the workspace ships in lockstep, so one version covers every crate and the `polywright` binary.

Release binaries ship through the alpha, beta and stable channels described in [CONTRIBUTING.md](CONTRIBUTING.md#cutting-a-release). Each versioned GitHub release also carries auto-generated notes listing the pull requests merged since the previous version. A channel publishes only when the version below it has moved, so the headings here and the releases on GitHub are the same list.

## Unreleased

### Added

- A native shell built on egui that opens a project folder read-only. The top bar shows the project's name and path, and the Overview lists the folder's entries, loaded by a background worker so the window never waits on the disk. The scan can be cancelled mid-way, which matters for huge folders and slow network shares.
- An Activity indicator in the top bar, always visible: a spinner and a count while anything runs, a popover listing each operation with its kind, elapsed time, state and a Cancel button, and the latest finished operation's outcome ("Done: ...", "Failed: ...") for a few seconds after it ends.
- Sound and visual feedback: every control, including the debug shortcuts and the debug window's close button, animates and plays a cue synthesized in code. Cues are pre-rendered once on the audio thread, so a click never synthesizes or copies samples. A sound toggle mutes them and its popover sets the volume; both are saved within about two seconds and persist across restarts.
- A theme that follows the system's light or dark setting.
- A debug window (F12, Cmd/Ctrl+Shift+D, the Debug toggle or `--debug-ui`) with frame timings and a hitch count, build and platform details, "Debug on hover", egui's inspection panel, and a button for each sound cue. Frames over 50 ms log a warning, and the time to the first frame is logged.
- The `polywright` command line: `open [DIR]` opens a window (the default with no command), `info [DIR] [--json]` prints a project summary without one, `--log <FILTER>` and `POLYWRIGHT_LOG` choose the log filter, and `--exit-after-frames <N>` closes the window by itself. Log lines are written from a background thread, so a stalled stderr cannot freeze the window.
- `cargo xtask debug`, which runs PolyWright under `rust-lldb`, and `--batch`, which prints every thread's backtrace on a panic and quits, keeping the program's stdout clean for scripts.
- `cargo xtask hooks`, which installs the pre-commit hook where git expects it, including in worktrees.
- Quality gates: 100% line, function and region coverage for every gated package on Linux, macOS and Windows; clippy, rustdoc and formatting with warnings as errors; ast-grep rules against lint and coverage suppressions, blocking calls in the UI crate, and controls built outside the shared widgets; a 1,200-line cap per file; `cargo deny`; and a pre-commit hook that runs the fast checks.
- CI with a single required `ci-success` check, CodeQL with a zero-findings policy, Dependabot, and alpha, beta and stable release channels for Linux (x64 and arm64), macOS (arm64 and x64) and Windows (x64).
