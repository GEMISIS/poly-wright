# PolyWright

PolyWright helps you work on a project through **agent workflows**, **purpose-built panels** and a shared **project context**. It is designed to feel like a polished native app: clear, calm and direct, with the complexity kept out of your way until you need it.

Setup should feel like a short conversation, not a configuration form. PolyWright learns what you are making and what you want to accomplish, reads an existing project before asking about it, and asks only for decisions that materially affect the result. It should use sensible defaults, explain consequential choices in plain language, and let you change those choices later. A non-code project should not be forced to choose a programming language, framework or test runner.

The workspace has three connected parts:

- **Projects** keep the work, its decisions and its history together, even when it spans different tools or kinds of work. The Project Agent can help start something new or pick up existing work with that shared context.
- **Agent workflows** break a goal into stages with explicit inputs, outputs and media types. Each stage should use a model suited to its task; plans can be reviewed and revised before execution, and a workflow must have a working way to deliver its final result.
- **Panels** give each kind of work a fitting, high-density interface. They can combine text, images, structured data and live project views. Direct actions such as editing pixels or building a preview should update the project directly; an agent is used when its judgment or generation is useful.

The aim is for these pieces to fit together without making users learn the machinery underneath them.

**Status: pre-alpha.** The v1 loop works end to end:
1. You describe a change to the Project Agent.
2. It reads the project and asks focused questions when something is unclear.
3. It hands one bounded task to a specialist agent running on [Leviath](https://leviath.dev).
4. It shows the task live, then reports the result and the exact diff. You apply or discard it.

## What it does

- **Project Agent.**
  - The judgment layer of every project. It runs on Leviath's provider implementations, in-process, and streams its replies.
  - Before asking you anything, it reads and searches the project itself: confined to the project folder, never `.git/` or `.polywright/`.
  - It dispatches specialists for the work.
- **Decisions you control.**
  - **One-way doors always come to you.** These are decisions that are hard to reverse: architecture, data, deleting work, anything that leaves your machine, spending or data sharing, credentials, licensing, and your tools' setup.
  - **Two-way doors follow your autonomy level:**
    - *Guide me* asks about them too, and asks before starting any task.
    - *Balanced* (the default) asks about high-impact ones.
    - *Autonomous* proceeds and shows its assumptions.
  - **Every decision and assumption is recorded** in the Decisions view. You can change an assumption from the conversation.
- **Specialists on Leviath.**
  - There are three: `coder` (one bounded change, with tests), `investigator` (read-only questions about the code) and `scaffolder` (a new project's first structure).
  - **Installed in your Leviath as blueprints.** Each built-in specialist ships as a versioned Leviath blueprint (`polywright-coder`, `polywright-investigator` and so on), installed over Leviath's GraphQL API the first time it runs. Nothing is replaced without you: when a newer PolyWright changes an agent (a new version alone changes nothing), or the copy in Leviath was changed outside PolyWright, the task asks first on its card (or in `polywright chat`: `/approve`, `/approve keep`, `/deny` cancels), once for every task of that agent, and can update every out-of-date agent at once; a "keep" is remembered until either side changes. A run whose graph is exactly the installed blueprint's starts by its name; one that PolyWright adjusts for the task (a review re-ordered for your connected providers, the context tools server bound to one task) is sent inline, and each task records which it was. Settings > Advanced > PolyWright's agents in Leviath checks them and installs, updates or replaces each. A Leviath without the blueprint API runs everything inline. Your project's own agents stay inline.
  - Each graph is the source of truth for its stages, ordered model choices, tools and user questions. PolyWright designs and validates the blueprint, supplies its declared project inputs and required integration schemas/tools, then Leviath runs the graph as written; PolyWright does not silently reroute a stage to another model.
  - Each task works on its own git branch in its own worktree. It may edit files there without asking. **Every shell command it wants to run comes back to you** as an approval.
  - **Run without asking** (off by default) lets specialists run commands and use tools without stopping for approval. It's fastest, but a mistaken command runs too. Answering "Just get it done" in first-run setup turns it on, and Settings > Decisions & autonomy has the switch, marked Risky, which asks you to confirm before turning it on. It applies to tasks started afterwards. One-way doors still come to you, and every task's changes still wait for you to apply them.
- **Changes.**
  - Each finished task's diff is shown against the commit it started from.
  - **Apply** merges the branch into your current branch (`git merge --no-ff`; undo with `git revert -m 1 <merge>`). **Discard** throws the branch away.
  - Apply refuses to run mid-merge, mid-rebase or on a detached HEAD.
- **You can always see what's running.** The toolbar counts the agents at work, specialists' sub-agents included. The status bar shows every Project Agent turn, task and background operation, and how many actions per minute they're taking, with Cancel where possible.
- **Generated panels.**
  - The Project Agent can propose project-specific panels: small YAML specs whose native views are bound to the project's items, with controller packs that turn input into typed changes and, where nothing native fits, web surfaces.
  - You accept or remove them. Under Autonomous they are accepted, and the assumption is recorded.
- **Start in the workspace.** A project opens on its workspace at once. A new one is asked "What are you making?" in the Project Agent's chat; an existing folder is looked through (no model reads it) and the chat suggests panels worth adding. **Plan it with me** runs the Project Creator's interview in that chat: it asks about the product, the outcome and the work to be done, proposes a plan for you to review, then has the scaffolder create the accepted starting structure. `polywright new <dir> --cli` runs the same interview in the terminal.
- **A responsive, pleasant native shell.** It is egui on wgpu. The UI thread never blocks: all I/O runs on a background worker. Every control responds in the same frame. Clicks make no sound; an optional chime, off by default, plays when long work finishes while the window is in the background. The theme follows the system, or you can choose one in Settings.

## Install

Download the installer for your machine from the [releases](https://github.com/GEMISIS/poly-wright/releases) (`latest` is the stable channel; `beta` and `alpha` are newer):

| OS | Installer | What it does |
|---|---|---|
| macOS | `polywright-macos-arm64.dmg` (Apple silicon) or `polywright-macos-x64.dmg` (Intel) | Open it and drag PolyWright to Applications. |
| Windows | `polywright-windows-x64.msi` | Installs for you alone in `%LOCALAPPDATA%\Programs\PolyWright`, with no administrator prompt. Adds PolyWright to the Start Menu and `polywright` to your PATH. Uninstall it from Settings > Apps. |
| Linux | `polywright-linux-x64.AppImage` or `polywright-linux-arm64.AppImage` | `chmod +x` it and run it. |

The installers aren't signed yet, so the first launch asks you once:
- **macOS** says Apple can't check PolyWright for malicious software. Right-click PolyWright in Applications and choose **Open**, or open it once and then choose **Open Anyway** in System Settings > Privacy & Security.
- **Windows** SmartScreen says it protected your PC. Choose **More info**, then **Run anyway**.

Opened from Finder, the Start Menu or a desktop entry, PolyWright opens its start page. On macOS, `polywright` isn't on your PATH yet after a `.dmg` install. Link it yourself with `ln -s /Applications/PolyWright.app/Contents/MacOS/polywright ~/.local/bin/polywright`, or install from source (below), which does it for you. Each release also carries the bare `polywright` binary as an archive, for the command line alone, and a `SHA256SUMS` to check any download with.

## Requirements

- **To build from source:** [rustup](https://rustup.rs). `rust-toolchain.toml` pins the compiler. On Linux, see [Linux](#linux).
- **git.** Tasks run on branches, so a project folder must be the root of its own repository. PolyWright offers to run `git init` when it isn't; it asks first, since that is a one-way door.
- **[Leviath](https://leviath.dev)** (`lev`) on your PATH. It runs the specialists. PolyWright's first-run setup shows how to install it and hands it your provider key.
  - PolyWright starts its own `lev serve` for each window: loopback only, with a random token passed in the environment.
  - It never replaces or stops your Leviath daemon. If your daemon is a different build from `lev`, Setup tells you to restart it yourself.
  - A task keeps running in Leviath if you close the window, and is followed again the next time you open the project.
- **A model provider.** The default is [OpenRouter](https://openrouter.ai) (an API key from <https://openrouter.ai/keys>); you can instead sign in with ChatGPT through Leviath's `codex` provider, and any other provider you have set up in Leviath keeps working through Leviath's provider order. See [Providers and keys](#providers-and-keys).
  - Each stage of a specialist blueprint names a model role, and each role is a ranked list of models (see [Models by role](#models-by-role)). Models are bare names; Leviath's provider order picks the route.
- Node.js, only to run the sample's tests (`node --test`).

## Quick start

```bash
cargo run -p polywright                           # the start page: a new project, a folder, or a recent one
cargo run -p polywright -- --sandbox              # the same, in an isolated sandbox that leaves your setup alone
cargo xtask demo                                  # a fresh, committed copy of samples/todo-web
cargo run -p polywright -- open /path/it/printed  # or: chat /path/it/printed
```

`--sandbox` runs a clean, separate install with its own settings, key, projects and Leviath, so you can try the first-run setup without touching your real one; `cargo run -p polywright -- sandbox reset` starts it over. See [Running from source](#running-from-source).

Like `code .`, a window command returns to the shell at once and the window carries on by itself. Add `--foreground` (or `--wait`) to keep it attached to the terminal until it closes. Started with no terminal, from Finder, the Start Menu or a desktop entry, PolyWright opens its window in the same process and logs to its log file.

Then:
1. The project opens on its workspace. The Project Agent's chat says what it found in the folder and suggests panels: add the ones you want, or choose Look deeper to have the project read first. PolyWright's configuration is saved with the project the first time you add something or send a message.
2. If the toolbar says Needs setup, open Settings (⌘, on a Mac, Ctrl+, elsewhere) and follow Setup.
3. Ask for something vague on purpose, such as "Let people clean up their list". Watch it ask, dispatch the `coder`, count the agents in the toolbar, and report the diff in Changes.

## Providers and keys

PolyWright does not assume one provider or one key. **OpenRouter** is the default: create a key at <https://openrouter.ai/keys> and paste it into first-run setup or Settings, pipe it to `polywright key`, or set `OPENROUTER_API_KEY`; `polywright key --forget` removes it from Leviath and PolyWright again. **ChatGPT sign-in** is offered through Leviath's `codex` provider. Any other provider you configured in Leviath keeps working, in the order Leviath's provider order gives: a provider you connect from PolyWright that is not in that order yet is added at the end (or alone, into an empty order), so your own providers stay first, and PolyWright never moves an entry already there.

PolyWright reads your Leviath credentials the way Leviath is configured: its config file, the environment, or the OS credential store (Keychain, Credential Manager or Secret Service). It can also keep its own keychain item (`dev.polywright.app`) as a fallback. A key stored from PolyWright goes to Leviath whenever Leviath is installed and can start, even a fresh one with no provider yet, so specialists can use it too; otherwise it stays in PolyWright's own item, and PolyWright gives it to Leviath the next time you press Check again, run `polywright setup` or `polywright key`, or change a provider (never the old key of a provider you are replacing). `polywright key` says where the key went.

| To | Do |
|---|---|
| Store an OpenRouter key | `polywright key < keyfile`, or Settings |
| Store another provider's key | `polywright key --provider ID < keyfile`, for a provider the catalog shows |
| Remove a key | `polywright key --forget [--provider ID]`, or Settings |

Keys are read only off the UI thread, never logged, and never written to project files. On macOS, the first read of Leviath's item may ask you to "Always Allow" PolyWright.

`-contributor` models (the maker trains on what you send) are refused unless you confirm data sharing in Settings, because that is a one-way door.

### Models by role

Agents do not hard-code a model. Each stage in a built-in agent graph declares a `model_role`: `defined` (well-specified work), `open` (open-ended investigation), `review`, `design`, `vision` or `fast`; the Project Agent uses `chat`. PolyWright's own small choices, such as which component shows a piece of a kind, use `decide`. `crates/polywright-core/src/capability/roles.toml` holds a ranked list of models for each role. An adversarial review stage (one that `reviews` another stage) is re-ordered when it is dispatched so its model family differs from the author's. A list falls back across models, and across providers, when one is unavailable. A model you set in Settings still wins.

## Command line

One binary, `polywright`, is both the GUI and the CLI.

| Command | What it does |
|---|---|
| `polywright` | Open the start page: create a project, open a folder, or pick a recent one |
| `polywright open [DIR]` | Open a project in a window (the current directory by default) |
| `polywright new <DIR>` | Create `DIR` if needed and open it as a new project, on its workspace |
| `polywright new <DIR> --cli` | Run the same new-project interview in the terminal and print its questions and messages |
| `polywright … --foreground` | Any of the three above, holding the terminal until the window closes (alias `--wait`) |
| `polywright chat [DIR]` | Talk to the Project Agent in the terminal. Commands include `/answer N`, `/approve` (once, or `step`, `task` or `all`), `/deny`, `/apply`, `/discard`, `/tasks`, `/stop`, `/keep` (consent to `.polywright/`) and `/quit`; `/help` lists them all. |
| `polywright setup [DIR] [--json]` | What is ready and what is missing: key, Leviath, git, project state, autonomy |
| `polywright key [--provider ID] [--forget]` | Store a provider's API key read from stdin (default `openrouter`), or with `--forget` remove it from Leviath and PolyWright and say what could not be removed |
| `polywright info [DIR] [--json]` | A project summary, with no window and no services |
| `polywright -V`, `polywright -h` | Version and help |

The three window commands check their arguments in the terminal, so a missing folder or a bad flag is still reported there with its exit code. They then start the window as a process of its own and return, leaving the terminal free; closing the terminal or pressing Ctrl-C does not close the window.

Options:
- `--foreground` (or `--wait`): keeps the window in this process, attached to the terminal, until it closes. `--exit-after-frames` and `cargo xtask debug` imply it.
- `--log <FILTER>` (or `POLYWRIGHT_LOG`): sets the log filter. Logs go to stderr from a background thread, so a stalled terminal never freezes the window. A window running on its own appends them to `~/Library/Logs/PolyWright/polywright.log` on macOS, or `logs/polywright.log` in the `dev.polywright.app` folder of your local data directory elsewhere; the file starts over at 5 MB, keeping the last one as `polywright.1.log`.
- `--debug-ui`: opens the debug window from the first frame. Development builds only; a release build refuses it.
- `--exit-after-frames <N>`: closes the window by itself, for automation and the debugger.

Exit codes: `0` success, `1` failure, `2` usage error.

## What PolyWright writes

PolyWright writes nothing to a project until you agree in the consent banner (or `/keep` in chat). After that:

```text
.polywright/
  project.toml        the product, its stack and the project's preferences (commit it)
  workspace.toml      the panels' order (commit it)
  panels/             one file per panel, <id>.json, and a panel's own data in <id>/ (commit it)
  decisions.jsonl     the decision ledger (commit it)
  .gitignore          ignores the four below
  local/panels/       panels you keep on this Mac only
  conversations/      transcripts, which may hold sensitive text
  tasks/              one record per task
  worktrees/          the tasks' git worktrees, removed after Apply or Discard
```

Panels can also show files from the rest of the project, such as `docs/architecture.md`, and redraw when they change. A task that changes one of them shows its version on the panel as a preview until you apply or discard it. Settings > Workspace chooses whether new panels are committed or kept on this Mac, and each panel's ⋯ menu moves it.

Tasks also create `polywright/<task>` branches. PolyWright's own commits on those branches skip your hooks and signing, so no prompt can stall a task. Apply's merge uses your normal git configuration.

Per-user settings (autonomy default, run without asking, credential source, model, and which of PolyWright's agents it installed in Leviath) live in your OS config directory, under `dev.polywright.app/settings.toml`.

Crash reports go in a `crashes/` folder beside the log file (`~/Library/Logs/PolyWright/crashes/` on macOS), and bug reports you create go to your Downloads folder. Nothing is ever uploaded for you.

## Reporting a problem

Choose **Help > Report a Bug…**, or **Report a Bug** in About. The **Report a problem** dialog asks what happened and lists exactly what can go in the report, with sizes:

| Item | Starts | |
|---|---|---|
| System info: version, build, OS, architecture, display scale | on | |
| PolyWright logs, the last 3 days | on | |
| Crash reports | on | the newest few, when there are any |
| PolyWright settings | on | keys are never stored there |
| This project's configuration (`.polywright/project.toml`, `workspace.toml`) | off | |
| Task runner diagnostics (`lev rage --about setup`) | off | |
| Recent tasks' runs (`lev rage --run <id> --no-blobs`) | off | each holds the agent's work and messages |
| Conversations with the Project Agent | **always off** | each needs a confirmation before it goes in |

**Create report** saves `polywright-report-<time>.zip` to your Downloads folder (or PolyWright's data folder if there is none), with a `README.md` saying what is inside and what was left out. Then:
- **Open GitHub issue** opens a prefilled issue in your browser and shows the zip, ready to drag in;
- **Show in Finder** (Explorer, Files) shows the zip;
- **Copy summary** copies the issue's text.

The repository is private for now, so only collaborators can open its issues.

**Filing from PolyWright.** When your task runner has a GitHub MCP server set up, a project window's dialog files the issue for you instead: **File on GitHub** makes the report, then shows the exact title and body that will be filed, and nothing is sent until you choose **File on GitHub** again. If PolyWright can't file it, the dialog says why and falls back to the browser. A report drafted by the Project Agent (Help > Report a Bug with the Project Agent…) opens in the same dialog; if it proposes your conversation, a warning says so, with a one-click **Exclude conversation**.

Every text file in a report is redacted first: API keys and tokens (`sk-…`, `AKIA…`, `ghp_…`, `xoxb-…`, `AIza…`, `Bearer …`, JWTs, the sidecar's token), the value of any `*_KEY`, `*_TOKEN`, `*_SECRET` or password setting, and long random strings next to words like *key* or *token* become `[redacted]`. Your home folder is written as `~`, and other accounts' names in paths are removed too. Nothing is read from your system's password storage.

**After a crash**, the next launch asks whether to report it: **Create crash report** opens the dialog with the crash chosen and conversations left out, **Not now** asks again next time, and **Don't ask for this crash** stops asking. A panic writes its report at once, with the message, the thread, a backtrace and the log's last 200 lines; a window that ends without a clean exit (killed, aborted) is noticed on the next launch and recorded as "PolyWright closed unexpectedly".

To try crash capture in a development build: `POLYWRIGHT_TEST_CRASH=1 cargo run -p polywright -- --sandbox` panics as the window opens, and the next sandbox launch offers the report.

## Running from source

```bash
cargo run -p polywright                      # uses your installed settings, key and Leviath
cargo run -p polywright -- --sandbox         # an isolated sandbox, like a second clean install
cargo run -p polywright -- sandbox reset     # start the sandbox over
cargo xtask install                          # install from source, as the installer would
```

The sandbox keeps its own settings, key, projects folder and Leviath daemon, ignores API keys in your environment, never touches your installed copy or Leviath, and says "Sandbox" in the window. It keeps its state between runs until you reset it. `POLYWRIGHT_SANDBOX=1` works like `--sandbox`. Release builds accept both too, but don't list them in `--help`.

### Environment

| Variable | Effect |
|---|---|
| `POLYWRIGHT_SANDBOX=1` | Run in the sandbox, like `--sandbox`. |
| `POLYWRIGHT_LEV=/abs/path/to/lev` | Run this `lev` and no other. It wins over everything; a relative path is ignored. Without it, PolyWright runs the running daemon's own `lev`, then the one your login shell finds, then `lev` on `PATH`; the sandbox runs its own daemon's `lev` first (never the real install's), then `lev` on `PATH`, then the login shell's. |
| `OPENROUTER_API_KEY` | An OpenRouter key, read as Leviath reads it (ignored in the sandbox). |

### Installing from source

`cargo xtask install` builds a release and installs it exactly where the installer would. It replaces an installer-made copy, and prints what went where:
- **macOS:** `/Applications/PolyWright.app`, or `~/Applications` if `/Applications` isn't writable. It also links `polywright` into `/usr/local/bin` if that is writable, otherwise into `~/.local/bin`, and says so if that folder isn't on your PATH.
- **Windows:** `%LOCALAPPDATA%\Programs\PolyWright`, a Start Menu shortcut, and the folder on your user PATH, as the `.msi` does.
- **Linux:** `~/.local/bin/polywright`, its desktop entry and its icons under `~/.local/share`.

`cargo xtask install --dest <dir>` installs under `<dir>` instead, treating it as both `/` and your home folder, and changes no PATH. Tests and smoke runs use it. `cargo xtask package` builds this machine's installer into `target/package/`.

The app icon is rendered from the logo mark that the app itself draws. `cargo xtask icons` regenerates `packaging/icons/` through the gallery (the `.icns` only on a Mac). The icons are committed, so packaging needs no GPU.

## Debugging

```bash
cargo xtask debug -- open samples/todo-web          # interactive rust-lldb session
cargo xtask debug --batch -- info samples/todo-web  # run, print every thread's backtrace on a panic, quit
POLYWRIGHT_LOG=debug cargo run -p polywright        # more log lines (or --log debug)
```

- **`--batch`** is for scripts and agents. The program's stdout comes out untouched; lldb's transcript and the program's stderr go to stderr. A failing program makes the command fail.
- **`cargo xtask debug`** runs the program with `--foreground`, so the window stays in the process lldb started.
- **The debug window** opens with **F12**, **⌥⌘I** (Ctrl+Alt+I elsewhere) or View > Show Debug Window (on a Mac with media keys, F12 needs `fn`). It shows frame timings and hitches, egui's inspector, and a button for each sound. It is in development builds only: a release build has none of it, nor its rows in Settings > Advanced.

## Testing

```bash
cargo test --workspace --all-features     # every test
cargo xtask coverage                      # the 100% gate on every gated package
cargo xtask structure                     # file-length cap, lint inheritance, UI dependency ban
cargo xtask hooks                         # (re)install the pre-commit hook
```

The gate requires 100% of lines, functions and regions for every gated package, on Linux, macOS and Windows. UI tests run headless through `egui_kittest`.

Two live tests are opt-in and spend real tokens or start a real Leviath:
- `POLYWRIGHT_LIVE_LEVIATH=1 POLYWRIGHT_LIVE_PROVIDER=openrouter cargo test -p polywright-llm --test live_leviath -- --ignored` (`codex` and `meta` work too), with a throwaway `LEVIATH_HOME` under `/tmp/pwl.*`;
- `cargo test -p polywright-leviath -- --ignored`, which refuses to run unless `LEVIATH_HOME` points at a throwaway directory.

[CONTRIBUTING.md](CONTRIBUTING.md) has the full policy.

## Crates

| Crate | What it holds |
|---|---|
| `polywright-core` | The domain: projects, conversations, tasks, decisions and preferences, settings, the `.polywright/` store, git, and the UI-to-worker protocol |
| `polywright-backend` | The interfaces agents run behind (`Backend`, `Reasoner`, `CredentialProvider`, the agent catalog), plus scripted fakes |
| `polywright-project-agent` | The Project Agent: the turn loop, the decision policy, local tools, tasks, and the Project Creator |
| `polywright-agents` | The built-in agents' instructions, tools and Leviath graphs |
| `polywright-llm` | The Project Agent's reasoner, running on Leviath's provider implementations in-process, and the credential store |
| `polywright-leviath` | The `lev serve` sidecar and its GraphQL client |
| `polywright-context` | The model store: kinds, items, typed mutations, the mutation log, change notifications, binding queries, working copies and transforms |
| `polywright-landing` | Landing a task's changes into the project, and their history |
| `panel-spec`, `panel-egui`, `panel-web` | Panels: the declarative spec (views, bindings, controller packs, the catalog, validation, presets, YAML), its egui renderer, and its web surfaces (the `polywright://` protocol, the content policy, the `window.pw` bridge and the bundled libraries) |
| `pipeui-graph`, `pipeui-surface`, `pipeui-sys`, `media-frames` | The graph model with its Mermaid reader and layered layout, live app views' protocol and GPU profiles, and video frames |
| `polywright-ui` | The egui shell |
| `polywright-audio` | Sound cues synthesized in code |
| `polywright` | The CLI and the binary; `main.rs` wires in the real implementations |
| `polywright-testkit`, `xtask` | Test helpers, and `cargo xtask` automation (both ungated) |

Every package except the last row is gated at 100%. The `polywright` package excludes its `main.rs`.

## Linux

To build, install the ALSA headers and `pkg-config`:

```bash
sudo apt-get install libasound2-dev pkg-config   # Debian and Ubuntu
```

To run, PolyWright needs:
- libxkbcommon;
- a Wayland compositor or X11 (libX11, libXcursor, libXrandr, libXi);
- Vulkan or OpenGL drivers (Mesa on most systems);
- libasound2 (ALSA) for sound;
- a Secret Service (GNOME Keyring or KWallet) for keys, or `OPENROUTER_API_KEY`.

Web views and 3D models in panels aren't available on Linux yet: they show as a placeholder card naming the page or file.

## License

[MIT](LICENSE)
