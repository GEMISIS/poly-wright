# PolyWright

An agentic environment that builds the workspace around your product.

**Status: pre-alpha.** This is the foundation: a native shell that opens a project folder, stays responsive, and shows everything it is doing. No agents or model calls are wired up yet.

## Quick start

You need [rustup](https://rustup.rs). `rust-toolchain.toml` pins the compiler, and rustup installs it on the first build. On Linux, install the ALSA headers first (see [Linux](#linux)).

```bash
cargo run -p polywright -- open samples/todo-web
```

What to look for:

- the window appears promptly, and its theme follows the system light or dark setting;
- every control animates on hover and press and plays a sound cue;
- the sound toggle mutes, its popover sets the volume, and both survive a restart;
- the top bar's Activity indicator reports the folder scan: a small folder scans in well under a frame, so you will mostly see "Done: Scanning todo-web" for a few seconds before it returns to "Idle", while a slow scan shows a spinner and a Cancel button in the Activity popover; the Overview then lists the folder's entries;
- F12, or Cmd+Shift+D (Ctrl+Shift+D on Linux and Windows), opens the debug window, with frame stats and a button for each sound cue. On a Mac keyboard whose top row is media keys, F12 needs `fn`.

## Command line

One binary, `polywright`, is both the GUI and the CLI.

| Command | What it does |
|---|---|
| `polywright` | Open the current directory in a window |
| `polywright open [DIR]` | Open `DIR` in a window |
| `polywright info [DIR] [--json]` | Print a project summary without a window |
| `polywright -V`, `polywright -h` | Version and help |

Options:

- `--log <FILTER>`: the log filter, in `tracing`'s env-filter syntax (`debug`, `polywright_ui=trace`). It is accepted anywhere on the command line and wins over `POLYWRIGHT_LOG`. Logs go to stderr from a background thread, so a stalled terminal can never freeze the window: if stderr stops draining, lines are dropped and the next one that gets through says how many.
- `--debug-ui`: open the debug window from the first frame.
- `--exit-after-frames <N>`: close the window by itself after `N` frames, for automation and the debugger.

Exit codes: `0` success, `1` failure, `2` usage error. Opening a project is read-only: PolyWright never writes to the folder.

## Debugging

```bash
cargo xtask debug -- open samples/todo-web          # interactive rust-lldb session
cargo xtask debug --batch -- info samples/todo-web  # run, print every thread's backtrace on a panic, quit
POLYWRIGHT_LOG=debug cargo run -p polywright        # more log lines (or --log debug)
RUST_BACKTRACE=1 cargo run -p polywright            # a backtrace on panic
```

- `cargo xtask debug` builds the binary and starts it under `rust-lldb`. Everything after `--` is passed to `polywright`.
- `--batch` is for scripts and agents: it runs the program with a breakpoint on panic, prints every thread's backtrace (`thread backtrace all`) if it panics or crashes, and quits. The program's own stdout comes out on stdout untouched, so `cargo xtask debug --batch -- info samples/todo-web --json | jq .` works; lldb's transcript and the program's stderr go to stderr. A failing program makes the command fail. CI runs it on every change.
- In the app, **F12** or **Cmd/Ctrl+Shift+D** (or the Debug toggle, or `--debug-ui`) opens the debug window: frame timings (p50, p95, max and hitches over 16.7 ms), build profile and platform, "Debug on hover", egui's inspection panel, and a button to play each sound cue.
- Dev builds keep full debug info for workspace crates and optimize dependencies, so the debug app stays smooth under the debugger.

## Testing

```bash
cargo test --workspace --all-features     # every test
cargo xtask coverage                      # the 100% gate on every gated package
cargo xtask coverage --package polywright-ui
cargo xtask structure                     # file-length cap, lint inheritance, UI dependency ban
cargo xtask hooks                         # (re)install the pre-commit hook
```

`cargo xtask coverage` needs `cargo install cargo-llvm-cov`. The gate is 100% of lines, functions and regions for each gated package, on Linux, macOS and Windows. UI tests run headless through `egui_kittest`, with no GPU and no display. [CONTRIBUTING.md](CONTRIBUTING.md) has the full policy and the rest of the CI checks.

## Crates

| Crate | What it holds | Coverage |
|---|---|---|
| `polywright-core` | `Project`, `Command` and `Event`, `Activity`, and the background `Worker` | gated |
| `polywright-audio` | Sound cues synthesized in code, pre-rendered into a `CueBank` | gated |
| `polywright-ui` | The egui shell: widgets, theme, Activity indicator, Overview, debug window | gated |
| `polywright` | The CLI and the binary; `main.rs` wires in the real window, audio device and I/O | gated, except `main.rs` |
| `polywright-testkit` | Test helpers shared by the suites | ungated |
| `xtask` | `cargo xtask` automation: coverage, structure, version, debug | ungated |

## Linux

To build, install the ALSA headers and `pkg-config`:

```bash
sudo apt-get install libasound2-dev pkg-config   # Debian and Ubuntu
```

To run, PolyWright needs:

- libxkbcommon;
- a Wayland compositor or X11 (libX11, libXcursor, libXrandr, libXi);
- Vulkan or OpenGL drivers (Mesa on most systems);
- libasound2 (ALSA) for sound.

The window libraries are loaded at run time, so a missing one is reported when the window opens rather than at build time.

## License

[MIT](LICENSE)
