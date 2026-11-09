# Contributing to PolyWright

This page covers how a change lands, the rules the tooling enforces, and how a release is cut.

## How a change lands

- **Start with an issue** for anything non-trivial. Agreeing on the approach first saves writing code that can't be merged.
- **Every change is a pull request against `main`.** `CI success` is the one required check: it passes only when every other CI job passed (or, for the label guards, was skipped). There is no merge queue while the repository is private on a personal account.
- **History is rebase-only**, with no merge commits. Keep your branch rebased on `main`; force-pushing your own PR branch is fine.
- **Commit messages follow [Conventional Commits](https://www.conventionalcommits.org)**: `feat:`, `fix:`, `docs:`, `ci:`, `refactor:`, `test:`, `chore:`, `deps:`, with a scope where it helps (`feat(audio): ...`).
- **Licensing**: by submitting a contribution you agree it is licensed under the repository's [MIT license](LICENSE). There is no CLA.
- **Conduct**: we follow the [Contributor Covenant](CODE_OF_CONDUCT.md).
- **Security issues** are reported privately, never in an issue. See [SECURITY.md](SECURITY.md).

### Labels

| Label | Meaning |
|---|---|
| `allow-main-rs-change` | A maintainer approves changing a `main.rs`, the only code excluded from coverage |
| `allow-version-bump` | A maintainer approves a version bump, which ships a release when it merges |
| `dependencies`, `ci` | Applied by Dependabot |
| `bug`, `enhancement` | Applied by the issue templates |

The two guard jobs read a PR's labels live, and a label event deliberately starts no CI run. After applying a guard label, rerun the failed job in the suite it failed in:

```bash
gh run rerun <run-id> --failed
```

## Building

```bash
git clone https://github.com/GEMISIS/poly-wright.git
cd poly-wright
cargo build
cargo test --workspace --all-features
```

On Linux, install `libasound2-dev` and `pkg-config` first (see the [README](README.md#linux)).

## The pre-commit hook

The hook installs itself the first time `xtask`'s tests build: `cargo test` pulls in its dev-dependency [`cargo-husky`](https://github.com/rhysd/cargo-husky), which copies `.cargo-husky/hooks/pre-commit` into `.git/hooks/`. Before every commit it runs:

- `cargo fmt --all -- --check`;
- `cargo clippy --all-targets --all-features -- -D warnings`;
- `cargo doc` with `RUSTDOCFLAGS="-D warnings"`;
- `ast-grep scan`, if `ast-grep` is installed (CI always runs it);
- `cargo xtask structure` and `cargo xtask version --check`.

It does not run the tests or the coverage gate, which are too slow for a commit hook. Run `cargo test --workspace --all-features` before you push; CI runs both.

cargo-husky can miss: it looks for `.git` from the build directory, so it finds nothing with a `CARGO_TARGET_DIR` outside the repository or in a git worktree. `cargo xtask hooks` installs (or reinstalls, after the script changes) the hook wherever `git rev-parse --git-path hooks` says, and `cargo xtask hooks --check` reports whether the installed copy is current; `cargo xtask structure` warns when it is missing or stale.

Install ast-grep with `brew install ast-grep`, `cargo install ast-grep --locked`, or `npm install -g @ast-grep/cli`.

## Testing policy: 100%, through seams

`polywright-core`, `polywright-audio`, `polywright-ui` and `polywright` are each gated at a hard **100% of lines, functions and regions**, on Linux, macOS and Windows. `xtask` and `polywright-testkit` are ungated. There is no opt-out, and code can't be hidden from measurement: it has to be shaped so it can be tested.

- **The only excluded code is every `main.rs`**, the composition roots that wire the real window, audio device, filesystem and terminal into the tested libraries. They stay thin, and changing one needs the `allow-main-rs-change` label.
- **Hard-to-test I/O sits behind a seam**: a trait, a `&dyn Fn`, or a function pointer, with the real implementation passed in from `main.rs`. Never behind `#[cfg(not(test))]`.
- **Prefer `&dyn` to generics in production code.** Each instantiation of a generic is measured separately, and one no test reaches fails the gate.
- **Inline `#[cfg(test)] mod tests` is measured**, so its helpers need exercising too. Files named `tests.rs` or `*_tests.rs`, and `tests/` directories, are not; use one when the scaffolding itself is the problem.
- **Shared fixtures and anything time-dependent** (polling, `wait_until`) live in `polywright-testkit`, which is ungated.

Traps that have already cost a run:

- `assert!(matches!(x, P))` leaves the macro's false arm uncovered. Compare whole values with `assert_eq!`.
- A `panic!` arm in a test (`let P = x else { panic!() }`, `_ => panic!()`) is an uncovered region. Compare whole values instead.
- Every closure is its own function and must run in some test: `map_err`, `unwrap_or_else`, and egui's `|ui| { .. }` bodies, popups, tooltips and collapsing sections.
- Both sides of `&&` and `||`, and every `?` error path, need a test.
- `tracing` macros evaluate their fields only when a subscriber is installed. In a test that reaches a log line, hold `let _t = polywright_testkit::tracing_guard();`.
- `tracing` fields must be plain names or field accesses, never computed in the macro. The `log` feature (on for every target, because eframe's calloop turns it on for Linux) adds a second branch to each macro that recomputes `ms = x * 1000.0` or `root = %path.display()`, and no test with a subscriber reaches it. Compute the value first: `let ms = x * 1000.0; tracing::info!(ms, "...");`.
- `if cfg!(..) { .. } else { .. }` leaves a dead branch. Choose a `const` with `#[cfg]` attributes, or take `std::env::consts::OS` as a parameter.
- `egui_kittest` panics on a glyph the font lacks (keep UI text ASCII), checks accessibility (label every input), and `run()` must settle (bound the repaints).

### Running coverage locally

Install [`cargo-llvm-cov`](https://github.com/taiki-e/cargo-llvm-cov) once, then:

```bash
cargo xtask coverage                              # every gated package
cargo xtask coverage --package polywright-audio   # one package, as one CI leg runs it
cargo llvm-cov report --package polywright-audio --text | grep -n -B2 -A2 '\^0'   # where the missed regions are
```

The HTML report lands in the gitignored `coverage/` folder. Measurement is per package, not `--workspace`: `-C instrument-coverage` records every function in every binary that links it, and a whole-workspace merge lets a never-run copy shadow the covered one.

### Suppressing a lint

You cannot. Clippy's `allow_attributes` is denied, and ast-grep's rules fail the build on:

- `#[allow(..)]` and `#[expect(..)]`;
- `#[cfg(not(test))]`, `coverage(off)`, and coverage-exclusion comments or attributes, in code and in the workflows.

The workspace lints also forbid `unsafe` outright and deny `clippy::string_slice`: `&s[a..b]` panics when an index lands inside a multi-byte character, so use `split_once`, `char_indices`, `strip_prefix` or `get(..)`.

When a suppression looks unavoidable, it is worth an hour before it is worth an attribute. If it genuinely is unavoidable, change the rule in `.sgrules/` in the same PR and say why.

### How long a file may be

`cargo xtask structure` holds every source file to **1,200 lines of production code**, not counting `#[cfg(test)]` items. The cap is a ratchet and only ever goes down. If a file wants to be longer, split it by concern, on what the code is about rather than where the line count lands. The same command checks that every crate inherits the workspace lints, and that `polywright-ui` depends on none of `tokio`, `reqwest` or `rodio`.

## The responsiveness and visibility contract

PolyWright has to feel fast, and you always have to be able to see what it is doing. These rules are enforced by tooling, not left to review.

1. **The UI thread never blocks.** The ast-grep rule `no-blocking-in-ui` bans `std::fs`, `std::process`, `std::net`, `thread::sleep`, blocking `recv`, `join`, `block_on`, and `Mutex`/`RwLock` `lock` or `wait` in `polywright-ui`. All I/O is a `Command` sent to the worker; its result comes back as an `Event`, applied with `try_recv`.
2. **Every input is acknowledged in the same frame.** The control shows its hover, press and focus states. Asynchronous work shows its pending state immediately. Nothing is modal-blocking, and long work is cancellable. Controls make no sound. The only cue is an optional chime, off by default, when work finishes while the window is unfocused.
3. **Every interactive control comes from `polywright_ui::widgets`.** The rule `ui-controls-via-widgets` bans raw `ui.button`, `Button::new`, `ui.checkbox`, `selectable_label` and `toggle_value` outside `widgets/`.
4. **Running work is always visible.** The toolbar counts the agents at work, sub-agents included. The status bar summarizes everything in flight, and its popover lists each item's label, kind, elapsed time, state and, where possible, a cancel button. Everything feeds it through the one `Activity` model in `polywright-core`. Finished items linger briefly with their outcome.
5. **Measured, not assumed.** `FrameStats` records each frame's CPU time; the debug window shows p50, p95, max and the count of hitches (frames over 16.7 ms). A frame over 50 ms logs a warning, and the time to the first frame is logged.
6. **Audio never stalls the UI.** The audio device opens, and the cues are rendered, on a background thread. Cues are pre-rendered `Arc<[f32]>` buffers, so playing one never synthesizes or copies samples (rodio's mixer boxes one small source per cue, which is the only allocation).
7. **Debug builds stay smooth.** Dependencies build at `opt-level = 2` with line tables; workspace crates keep full debug info for `rust-lldb`.
8. **Repainting is reactive.** A frame is drawn only for input, a worker event (`ctx.request_repaint()`), or a running animation.

## Agents, tools and the decision policy

- **Interfaces belong to PolyWright.** `polywright-backend` owns `Backend`, `Reasoner` and `CredentialProvider`. Leviath is their first implementation: `polywright-leviath` runs specialists through `lev serve`, and `polywright-llm` runs the Project Agent on Leviath's provider implementations in-process. Nothing outside those two crates talks to either service, and nothing in `polywright-ui` talks to any service at all: the UI sends a `Command` and draws `Event`s.
- **The one-way floor never moves down.**
  - `DecisionCategory::always_one_way` and `polywright_project_agent::policy` decide what must reach the user.
  - A change that lets a one-way door proceed without the user needs a decision from the maintainer and a test.
  - Anything a specialist asks the backend for comes back as a one-way `TaskNeedsInput`.
- **A tool is a pair.** Each Project Agent tool has a serde argument type in `polywright_backend::tools` and a JSON Schema in `polywright-agents`, and a test keeps the two in step. Change both together.
- **Specialist graphs are checked by Leviath itself.** Re-validate a changed graph with `lev validate` in a throwaway Leviath home (`LEVIATH_HOME=$(mktemp -d /tmp/pw.XXXX)`). Never point tests or experiments at your real Leviath home: starting `lev serve` there can replace your daemon.
- **Live tests are opt-in.** They are `#[ignore]`d and spend real tokens; the coverage gate never relies on them. The Project Agent's live test is `POLYWRIGHT_LIVE_LEVIATH=1 POLYWRIGHT_LIVE_PROVIDER=openrouter|codex|meta cargo test -p polywright-llm --test live_leviath -- --ignored`, with `LEVIATH_HOME` set to a throwaway directory under `/tmp/pwl.*`. Never point it at your real Leviath home. To run PolyWright against a `lev` you just built rather than the installed one, set `POLYWRIGHT_LEV` to its absolute path (for example `POLYWRIGHT_LEV=$PWD/../leviath/target/release/lev cargo run -p polywright -- --sandbox`); it wins over the running daemon's `lev`, the login shell's and `PATH`.
- **Agent graphs are drawn from the real data.** `cargo xtask agents [--out FILE]` writes every built-in agent's Mermaid flowchart and stage table (each stage's models in priority order) to `target/agent-graphs.md`; VS Code and the web renderers show it, and nothing is committed.
- **Model order is measured, then approved.** `cargo xtask bakeoff` runs a live per-role bake-off on OpenRouter (`tools/bakeoff`, a crate outside the workspace, so it never touches the app or the coverage gate). It reads `OPENROUTER_API_KEY` and writes `report.md`, `report.json` and `roles.proposed.toml` under `target/bakeoff/<date>/` (`--out` changes that); it never edits `crates/`. Useful flags: `--roles`, `--models`, `--runs`, `--keep`, `--max-failure-rate`, `--from-report FILE` (re-score a report without network calls) and `--dry-run` (the task matrix and a cost estimate, offline). **Cost guard:** `--max-spend` (USD, default 5) stops the run once the spend reaches it. The repository owner approves any change to a role's order in `roles.toml`; a bake-off only proposes one.

## Dependencies

Declare a dependency once, in the root `[workspace.dependencies]`, and reference it from a crate as `{ workspace = true }`. A version written inline in a member manifest is invisible to anyone reading the root. `cargo deny` checks advisories, licenses and sources on every PR, and `Cargo.lock` is committed so there is a graph to audit.

## Cutting a release

A release is triggered by a version bump, not by a schedule. Merging a bump to `main` puts a build in front of users, so it is a deliberate commit of its own. Every crate and the binary share one version:

```bash
cargo xtask version 0.2.0
```

That writes `[workspace.package] version` and `Cargo.lock`, and renames `## Unreleased` in `CHANGELOG.md` to a dated `## 0.2.0 - <date>` heading. Write the changelog entries for what you are shipping, then open the PR with the `allow-version-bump` label.

From there:

1. **Alpha.** Merging the bump runs `alpha.yml`. It calls the whole CI workflow as its gate, then builds the five targets with hardened linker flags: Linux x64 and arm64, macOS arm64 and x64, and Windows x64. Each target ships two files:
   - its archive, the bare binary for the command line;
   - its installer, made by `cargo xtask package --no-build` from that same binary: a `.dmg` per macOS architecture, the per-user `.msi` (with the WiX 3 the Windows image ships), and an AppImage per Linux architecture (with `appimagetool` and its runtime, pinned in the workflow by version and SHA-256).

   It then republishes the rolling `alpha` release with all ten, `SHA256SUMS` and `COMMIT_SHA`. The release step counts them against `EXPECTED_ARCHIVES` and `EXPECTED_INSTALLERS`. `cargo xtask version --check` keeps both counts, and each installer's name, in step with the build matrix and the packager. A nightly run at 09:00 UTC is a backstop for a missed push; with no bump it skips in seconds. `gh workflow run alpha.yml -f force=true` republishes an unchanged version.
2. **Beta.** Every Monday at 16:00 UTC (with a 20:00 backstop), `beta.yml` republishes alpha's exact archives and installers as `beta`, after checking them with `sha256sum -c`.
3. **Prod.** Every Thursday at 16:00 UTC (with a 20:00 backstop), `prod.yml` checks beta's archives and publishes a permanent `vX.Y.Z` release plus the rolling `latest`. **While the repository is private**, the `production` environment cannot require a reviewer, so a scheduled run only reports what it would deploy; deploy by running it yourself with `gh workflow run prod.yml`. Once the repository is public, give `production` a required reviewer and the schedule deploys after approval.
4. **Revert.** `gh workflow run revert.yml -f reason="..."` points `latest` back at the previous versioned release, or at `-f version=vX.Y.Z`. It verifies the target's checksums before changing anything, stages the new `latest` before swapping, and restores the old one if a step fails. It also tags the reverted-away commit `reverted-vX.Y.Z` (with the reason) and attaches a `REVERTED` file to the new `latest`, so a later prod run refuses to redeploy that build. Redeploying it on purpose takes `gh workflow run prod.yml -f force_redeploy_reverted=true`, which removes the marker once it publishes; to lift a marker by hand, run `gh api -X DELETE repos/GEMISIS/poly-wright/git/refs/tags/reverted-vX.Y.Z`. Revert needs the `RELEASE_TOKEN` secret below and stops before changing anything without it.

**The installers are unsigned.** The `.app` is sealed with an ad hoc signature, which isn't an identity. It only makes macOS treat a downloaded copy as "unidentified" (right-click > Open) rather than "damaged". README's Install section has the first-launch steps. Signing and notarization can come later without changing the layout.

**To try an installer locally,** run `cargo xtask package` on the OS it is for. On Linux, set `APPIMAGETOOL` and `APPIMAGE_RUNTIME` to the pinned downloads. Use `cargo xtask install --dest "$(mktemp -d)"` to see what an install does without touching your real one. After changing the logo mark in `icons.rs`, run `cargo xtask icons` on a Mac and commit `packaging/icons/`.

Beta and prod tag an older commit than `main`'s tip. When that commit's workflow files differ from `main`'s, `GITHUB_TOKEN` may not create the tag, so add a `RELEASE_TOKEN` secret: a fine-grained token with Contents and Workflows read and write on this repository. Provenance attestations are made only once the repository is public, since private repositories on personal accounts can't use them.

## CI cost on a private repository

A private repository spends Actions minutes, and macOS minutes are billed at 10 times the Linux rate and Windows at twice. Each push to a PR runs 45 CI jobs plus CodeQL. The twelve macOS jobs (test, clippy and ten coverage legs) cost the most, then the twelve Windows jobs.

What keeps the bill down:

- a new push to a PR cancels the run it supersedes, and a label change starts no run at all;
- every job has a timeout, so a hang costs minutes rather than hours;
- the release workflows skip in seconds when there is nothing new to ship;
- you can push a batch of commits at once, and open the PR only when it is ready, since opening one runs the full suite.

Making the repository public removes the cost on standard runners and unlocks CodeQL uploads, provenance attestations, environment reviewers and branch rulesets.
