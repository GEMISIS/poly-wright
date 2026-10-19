# Changelog

Notable changes to PolyWright. Versions follow [semver](https://semver.org); the workspace ships in lockstep, so one version covers every crate and the `polywright` binary.

Release binaries ship through the alpha, beta and stable channels described in [CONTRIBUTING.md](CONTRIBUTING.md#cutting-a-release). Each versioned GitHub release also carries auto-generated notes listing the pull requests merged since the previous version. A channel publishes only when the version below it has moved, so the headings here and the releases on GitHub are the same list.

## Unreleased

### Added

- **Setting up in the background.**
  - **Leaving never stops it.** Going back while a project is being set up keeps it going in the same window's background, with a word that it continues. Recent shows "Setting up · Scaffolding" with a small progress ring, and opening the project again shows its progress while it runs, or the project once it's ready. Leaving an interview asks first, and the interview waits in the background where you left it.
  - **It picks up after a quit or a crash.** Each step, the tasks it started and the panels that landed are recorded in `.polywright/local/creation.json`. The next time the project opens, setting up carries on from there: it follows the tasks still running, finishes what ended meanwhile, starts what comes next, and never repeats a finished step.
  - **Notifications.** A desktop notification says when setting up finishes ("“web demo” is ready", with how its panels came out), and when a task finishes, fails or needs you while PolyWright is in the background. Clicking one brings the window forward on that project and task. Settings > Notifications turns them off. Without notifications, a brief note in the window says the same.
  - **Progress says as much as you watch.** Every progress row, task card and activity follows the "While agents work" preference: Results says "Working", Progress names the stage ("Building"), and Everything adds what the agent is doing ("Building · writing files", "Reading the project"). Tool names such as `read_files` are never shown.
- **No default recommendations.** The Project Creator looks at how you work before it recommends anything: whether the folder (or one around it) is under version control, what your other projects use, whether git knows who you are, and which tools are installed. It decides whether the project needs version control at all, and asks only then, showing what it found, as a decision for you to make. Setting a project up never makes the folder a git repository on its own, and Setup lists version control as optional. Stacks, package managers and test runners follow the same rule, and no question recommends an option unless your own evidence points to it.
- **Panels that show the project.**
  - **Richer panels.** Panels can show documents (Markdown), diagrams, tables, bar and line charts, progress bars, badges and tabs, as well as text, buttons and lists. A Markdown document's `mermaid` blocks draw as diagrams.
  - **Native diagrams from Mermaid flowcharts.** Node cards on a dotted canvas, with hairline connectors and subgraph frames. Drag to pan, ⌘-scroll or pinch to zoom, and Fit. Clicking a node shows its details, with Open file (it shows the file in Finder), Open panel, and Ask the Project Agent about this. A diagram with an error says where.
  - **Panels are files.** Each panel is `.polywright/panels/<id>.json`, committed with the project, or `.polywright/local/panels/` to keep it on this Mac only. Settings > Workspace sets the default, and a panel's ⋯ menu moves it, asking before it moves the files the panel shows. Projects with panels in `workspace.toml` move them to files on their next save.
  - **Panels stay current.** A panel can show project files, such as `docs/architecture.md`, and redraws when they change. Specialists are told which files panels show, and update them when their change alters what those describe. A task that changes them shows "Changed by … · Preview · Review in Changes" on the panel until you apply or discard it.
  - **A panel designer.** New projects get their first panels from the panel designer, a specialist that plans the panels and builds them in parallel, one builder each. It shows in the agent count. It starts from proven recipes (architecture, roadmap, test health, API surface, dependencies, decisions). It may only change the panels it was asked for, and may only write `docs/` and panel files: anything else is put back and listed on the task.
  - **3D models and web views, until a native component exists.** A `Model3D` component shows a project's `.glb`, `.gltf`, `.obj` or `.stl` in PolyWright's own viewer: orbit, zoom, Reset view, Wireframe and Background, and clicking a part shows its details. For what nothing native can show yet, a `WebView` component shows a page from the panel's own folder, with a "Web panel" tag and a note on why. Both run in the system's web view (WebKit on macOS, WebView2 on Windows) with WebGL2. They're served only from the panel's folder and the files they declare, with three.js bundled and no network unless you allow an origin for that panel. Their bridge offers the theme, reads of declared files, the panel's own data, asking the Project Agent, and opening a file or panel, and nothing else. A web view hides while a menu, popover or dialog covers it, and pauses while it's out of sight. Not available on Linux yet.
  - **The first scaffold lands directly.** A new project's scaffold is applied as soon as it succeeds, since you accepted the project; later tasks still wait in Changes. If it can't be applied, it waits in Changes and the setup step says why.
- **Bug reports and crash reports.**
  - **Report a problem** (Help > Report a Bug…, or About > Report a Bug) lists exactly what can go in a report, with sizes: system info, the last 3 days of logs, crash reports and settings start chosen; the project's configuration, the task runner's diagnostics and recent tasks' runs are there to add. Conversations are never chosen for you: each is marked, and needs a confirmation before it goes in.
  - **Create report** saves a zip to your Downloads folder with an index of what's inside and what was left out, then offers a prefilled GitHub issue (with the zip shown, ready to drag in), Show in Finder, and Copy summary.
  - **Redaction is always on.** API keys and tokens, `*_KEY`/`*_TOKEN`/`*_SECRET`/password values and long random strings beside key words become `[redacted]`, your home folder becomes `~`, and keychain items are never read.
  - **Crash capture.** A panic writes a crash report (message, thread, backtrace, the log's last 200 lines, redacted) beside the log; a window that didn't exit cleanly is noticed on the next launch. That launch asks to report it: Create crash report, Not now, or Don't ask for this crash. Nothing is uploaded for you.
  - **Filing from PolyWright.** With a GitHub MCP server in the task runner, the dialog's button reads File on GitHub: it makes the report, shows the exact title and body, and files only once you confirm, falling back to the browser with a plain note when it can't. A Project Agent draft opens the dialog filled in; a conversation it proposes shows a warning with a one-click Exclude conversation.
- **Installers.** Each release now carries an installer for every platform beside the bare binaries. The installers are unsigned for now; README's Install section has the first-launch steps.
  - **macOS:** a `.dmg` per architecture, holding `PolyWright.app` and an Applications link.
  - **Windows:** a per-user `.msi`. It installs to `%LOCALAPPDATA%\Programs\PolyWright`, adds a Start Menu shortcut and the user PATH entry, and uninstalls from Settings > Apps.
  - **Linux:** an AppImage per architecture, with its desktop entry and icons.
  - **Opened from Finder, the Start Menu or a desktop entry,** PolyWright opens its start page in the same process, with no console window.
  - **The app icon** is the Building blocks mark, rendered from the same painter code the app draws it with. The window, the Dock and the taskbar use it.
  - **`cargo xtask install`** installs from source exactly where the installer would, replacing an installed copy; `--dest` installs into a test folder instead. `cargo xtask package` builds this machine's installer, and `cargo xtask icons` regenerates the icons.
- **A redesigned app.**
  - PolyWright opens on a start page: start a new project with the Project Creator, open a folder, or pick a recent project.
  - Opening a folder with no PolyWright configuration sets it up in place. The Project Creator reads the code, proposes the project's details, and saves them in `.polywright/` to commit with the code. Nothing else in the project changes.
  - New projects and set-up folders get their first panels generated, and show each step's progress as it runs.
  - The project window shows the project's own panels, which you can rename, reorder and remove. Each panel has an "Ask the agent" bar, and the Project Agent lives in a drawer beside any panel, with Chat and Tasks tabs.
  - The toolbar counts the agents at work, specialists' sub-agents included, and the status bar shows actions per minute.
  - Settings is a dialog, opened from the menu bar. It includes the project's own settings, saved with the code.
  - Setup is one plain-language checklist, with technical details tucked away.
  - A native macOS menu bar, and a menu strip on Windows and Linux. An About dialog with a Report a Bug button.
  - About and Settings close with the platform's own close control: the traffic lights on macOS, the title bar's × on Windows, and GNOME's round button on Linux.
  - Opening a window from the terminal (`polywright`, `open`, `new`) returns at once, like `code .`, and the window logs to a file. `--foreground` (or `--wait`) keeps it attached instead.
  - The debug window, its shortcuts and `--debug-ui` are in development builds only.
  - A new look: the Watermelon palette in light and dark, the Building blocks mark, and Inter and JetBrains Mono, which are bundled.
- **A dev sandbox for testing a clean install.** `polywright --sandbox` (or `POLYWRIGHT_SANDBOX=1`) runs PolyWright as a first install would, beside your real one: its settings, recents, onboarding state, window state, logs, default projects folder and Leviath home all live under `<data dir>/dev.polywright.app/profiles/sandbox/`, its key is its own keychain item, and it never reads Leviath's keychain item or keys in the environment. It keeps its state between runs, and its windows say "Sandbox". `polywright sandbox reset` starts it over: it stops the sandbox's Leviath daemon, deletes its key and removes its folders, and says what it removed. Without `--sandbox`, PolyWright uses your normal settings. A release build accepts both but doesn't list them in `--help`. Install from source with `cargo xtask install`.
- **Run without asking.** A setting, off by default, that lets specialists run commands without stopping for your OK. It's fastest, but a mistaken command runs too, so it's flagged wherever it's on.
  - First-run setup asks no new question: "Just get it done, and show me what changed" turns it on and says so with a warning, and the summary shows it as a warning row.
  - Settings > Decisions & autonomy has the switch, tagged Risky. Turning it on asks you to confirm; turning it off doesn't. It's in the start page's Settings too.
  - It applies to tasks started afterwards. The Project Agent still asks before any one-way door, and every task's changes still wait in Changes for Apply.
- **More ways to answer an agent's request.** The permission dialog and the task cards answer a request the same way, and stay quiet at rest: just **Deny** and **Allow once**.
  - Allow's menu allows the same kind of call **for the rest of this step** or **for the rest of this task**, showing only what the request offers. Deny's menu holds **Deny and tell it why**, which opens a note for the agent.
  - **Allow everything from now on** turns on run without asking, after the same confirmation Settings asks for. It allows this request, and every command already waiting, for the rest of their tasks. While it's on, tasks that are already running get their commands allowed as they ask, with no pop-up. Each one is listed quietly on the task's card and details and in its activity. Turning the setting off makes them ask again. Questions and the Project Agent's own one-way decisions (project proposals, git init, data-sharing models, provider scripts) still always ask.
  - A one-way door shows as one quiet line: "Can't be undone automatically".
  - When a request arrives while PolyWright is in the background or minimized, the window comes forward and asks for your attention (the Dock bounces, or the taskbar flashes), once per request. It doesn't while run without asking is on.
  - `polywright chat` has `/approve step`, `/approve task` and `/approve all`, which confirms first. `/approve` still allows once.
- **View all settings in first-run setup.** The summary's View all settings saves your answers and opens Settings over setup, so you can see and fine-tune exactly how PolyWright will be set up before you continue. The summary picks up what you change there.
- **Settings always shows what's set.** Decisions & autonomy shows your default level chosen wherever Settings opens (a project window, the start page or first-run setup), even when a project has its own level.
- **Quieter.** Clicks and other everyday actions make no sound. An optional chime, off by default, plays when long work finishes while the window is in the background.

- **The Project Agent.**
  - A conversation that understands the project and streams its replies from Meta's Model API.
  - It reads, lists and searches the project itself: confined to the folder, never `.git/` or `.polywright/`.
  - It asks focused questions with options and a recommendation, and dispatches bounded tasks to specialists.
- **A decision policy.**
  - One-way doors (architecture, data, destructive work, anything external, spending or data sharing, credentials, licensing, your tools' setup) always come to you.
  - Two-way doors follow your autonomy level: Guide me, Balanced (the default) or Autonomous. It can be set for you and overridden per project.
  - Every assumption is shown in the conversation and recorded in a decision ledger you can review.
- **Specialists on Leviath.**
  - `coder`, `investigator` and `scaffolder` run as inline graphs on a `lev serve` sidecar that PolyWright starts per window. The sidecar listens on loopback only and gets a random token through the environment.
  - It never replaces or stops your Leviath daemon.
  - They run on whichever provider you prefer in Leviath. Each stage names models, Meta's `muse-spark-1.3` first, and never a provider.
  - Each task works on its own git branch and worktree. It may edit files there; every shell command comes back to you as an approval.
  - Tasks keep running when the window closes and are followed again on the next open.
- **Changes.** Each task's diff from where it started, with Apply (`git merge --no-ff` into your branch) and Discard. Apply refuses mid-merge, mid-rebase or on a detached HEAD.
- **Generated views.** The Project Agent can propose project-specific views in a validated subset of A2UI v0.9, drawn natively, which you accept or remove.
- **The Project Creator.** `polywright new <dir>` interviews you about the product, pushes back on technology that is hard for agents to work with, then sets up the project and scaffolds it.
- **One API key.**
  - PolyWright shares Leviath's Meta key through the OS credential store by default, or keeps its own.
  - A key you store is PolyWright's own; sharing it gives it to Leviath through Leviath's own settings (`updateConfig`), which works in both of Leviath's credential stores, instead of writing Leviath's keychain item.
  - Sharing the key into a Leviath with no other provider set up, no provider order and no usable default makes Meta its default provider, so specialists run on it ("Specialists will use Meta, your only provider"). A provider preference you already have is never changed: while it leaves Meta out, the setup checklist and first-run setup say "Specialists can't use your Meta key yet" and offer **Let specialists use Meta**, which, once you confirm, adds Meta at the end of your provider order so your own order still comes first.
  - Keys are read off the UI thread and never logged or written to project files.
  - `-contributor` models need explicit consent to data sharing.
- **Project state.** It lives in `.polywright/`, created only after you agree: the manifest, views and decision ledger are meant to be committed; transcripts, task records and worktrees are git-ignored.
- **New commands.** `polywright chat` (the Project Agent in a terminal), `polywright setup [--json]`, `polywright key [--share]` and `polywright new`, plus `cargo xtask demo` (a committed copy of the todo-web sample to try it on).
- **The window.** The window gains the Conversation, Changes, Decisions and Settings views, consent and setup banners, and live agent activity in the Activity indicator.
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
